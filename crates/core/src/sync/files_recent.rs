//! The fetch of "Recently viewed": a step of records at a time, from the lists already loaded,
//! else `files.info`, a few at once. The client waits out rate limits.

use super::files::resolve;
use super::serve::{Ctx, SyncError, user_message};
use super::take_back::now_ms;
use super::views::after;
use crate::files::Entry;
use crate::files_recent::FilesTab;
use crate::source::SlackSource;
use crate::views::ViewStatus;
use std::collections::HashSet;
use std::sync::Arc;
use tokio::task::JoinSet;

/// `files.info` calls under way at once.
const AT_ONCE: usize = 3;

/// Records that file `id` was looked at. A picture of a link or a block has no file id.
pub(crate) fn looked<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, id: &str) {
    if id.starts_with('F') && id.bytes().all(|b| b.is_ascii_alphanumeric()) {
        let _ = ctx.store.lock().unwrap().touch_file_view(id, now_ms());
    }
}

/// The list the Files view opens on.
pub(super) fn first_tab<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) -> FilesTab {
    let views = ctx.store.lock().unwrap().file_views();
    match views.is_ok_and(|v| !v.is_empty()) {
        true => FilesTab::Recent,
        false => FilesTab::All,
    }
}

/// [`crate::FilesCommand::Tab`].
pub(super) fn show<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, tab: FilesTab) {
    {
        let mut m = ctx.model.lock().unwrap();
        if m.views.files.recent.tab == tab {
            return;
        }
        m.views.files.recent.tab = tab;
        m.views.touch();
    }
    super::files::start(ctx);
    ctx.publish();
}

/// Reads the list anew and loads its first step.
pub(super) fn open<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    let ids = ctx.store.lock().unwrap().file_views().unwrap_or_default();
    let seq = {
        let mut m = ctx.model.lock().unwrap();
        let seq = m.views.files.recent.open(ids);
        m.views.touch();
        seq
    };
    tokio::spawn(load(ctx.clone(), seq));
}

/// The next step; also a failed one again.
pub(super) fn more<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    let seq = {
        let mut m = ctx.model.lock().unwrap();
        let r = &mut m.views.files.recent;
        if r.busy || !r.has_more() {
            return;
        }
        r.busy = true;
        r.more_error = None;
        r.seq
    };
    ctx.publish();
    tokio::spawn(load(ctx.clone(), seq));
}

/// What `files.info` said.
enum Answer {
    Found(Box<Entry>),
    /// Deleted: forgotten.
    Gone,
    /// Not for you: left out, and asked again another time.
    Refused,
    /// Not answered: the step stops here.
    Failed(SyncError),
}

fn answer(r: slack_api::Result<slack_api::FileEntry>) -> Answer {
    match r {
        Ok(f) if f.file.mode.as_deref() == Some("tombstone") => Answer::Gone,
        Ok(f) => Answer::Found(Box::new(Entry::from(f))),
        Err(slack_api::Error::Slack { code }) => match code.as_str() {
            "file_not_found" | "file_deleted" => Answer::Gone,
            "internal_error"
            | "fatal_error"
            | "service_unavailable"
            | "request_timeout"
            | "ratelimited" => Answer::Failed(slack_api::Error::Slack { code }.into()),
            _ => Answer::Refused,
        },
        Err(e) => Answer::Failed(e.into()),
    }
}

/// Steps until a row shows, the list ends or a call fails.
async fn load<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, seq: u64) {
    loop {
        let (batch, missing) = {
            let mut m = ctx.model.lock().unwrap();
            if m.views.files.recent.seq != seq {
                return;
            }
            let batch = m.views.files.recent.next_batch();
            let mut missing = Vec::new();
            for id in &batch {
                match m.listed_file(id).cloned() {
                    Some(e) => m.views.files.recent.keep(e),
                    None => missing.push(id.clone()),
                }
            }
            (batch, missing)
        };
        let (mut found, mut gone, mut out) = (Vec::new(), Vec::new(), HashSet::new());
        let mut failed: Vec<(String, SyncError)> = Vec::new();
        for chunk in missing.chunks(AT_ONCE) {
            let mut calls = JoinSet::new();
            for id in chunk {
                let (ctx, id) = (ctx.clone(), id.clone());
                calls.spawn(async move {
                    let got = ctx.source.files_info(&id).await;
                    (id, answer(got))
                });
            }
            while let Some(Ok((id, got))) = calls.join_next().await {
                match got {
                    Answer::Found(e) => found.push(*e),
                    Answer::Gone => gone.push(id),
                    Answer::Refused => {
                        out.insert(id);
                    }
                    Answer::Failed(e) => failed.push((id, e)),
                }
            }
            if !failed.is_empty() {
                break;
            }
        }
        // Without them a row has no sharer's name; it still shows.
        let people = found.iter().filter_map(|e| e.user.clone()).collect();
        let unnamed = resolve(&ctx, people).await.err();
        // The first in the list's order.
        failed.sort_by_key(|(id, _)| batch.iter().position(|b| b == id));
        let stop = failed.into_iter().next();
        let (again, err) = {
            let mut m = ctx.model.lock().unwrap();
            if m.views.files.recent.seq != seq {
                return;
            }
            if !gone.is_empty() {
                let store = ctx.store.lock().unwrap();
                for id in &gone {
                    let _ = store.delete_file_view(id);
                }
                out.extend(gone);
            }
            let r = &mut m.views.files.recent;
            found.into_iter().for_each(|e| r.keep(e));
            r.cover(&batch, stop.as_ref().map(|(id, _)| id.as_str()));
            r.drop_ids(&out);
            let none = r.rows().next().is_none();
            let again = stop.is_none() && none && r.has_more();
            if !again {
                r.busy = false;
                r.answered += 1;
                r.state = ViewStatus::Ready;
                if let Some((_, e)) = &stop {
                    match none {
                        true => r.state = ViewStatus::Error(user_message(e)),
                        false => r.more_error = Some(user_message(e)),
                    }
                }
            }
            m.views.touch();
            (again, stop.map(|(_, e)| e).or(unnamed))
        };
        after(&ctx, err);
        if !again {
            return;
        }
    }
}
