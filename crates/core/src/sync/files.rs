//! The Files view's fetch (D17), filters, jumps and downloads. Nothing here is cached.

use super::channels::load_known;
use super::gifs::SEARCH_DELAY;
use super::serve::{Ctx, SyncError, user_message};
use super::views::{after, jump_to};
use super::{FilesCommand, file_delete, file_edit, files_recent};
use crate::conversation_window::window_parts;
use crate::files::{Busy, Entry, FILES_PAGE};
use crate::files_filter::{FilesFilter, FilesPeople};
use crate::files_recent::FilesTab;
use crate::model::Model;
use crate::source::SlackSource;
use crate::views::ViewStatus;
use slack_api::{FileShare, FilesQuery, SearchSort};
use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;
use std::time::Duration;

/// A step of a text search asks further pages until it has this many of the chosen type,
const MATCHES: usize = 20;
/// or has asked this many.
const PAGES: u32 = 5;
const NO_MESSAGE: &str = "Couldn't find the message";

/// Loads the shown list: page 1 of all files, loaded ones staying shown meanwhile, or the
/// recently viewed ones as they are now.
pub(super) fn start<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    let tab = ctx.model.lock().unwrap().views.files.recent.tab;
    if tab == FilesTab::Recent {
        return files_recent::open(ctx);
    }
    let seq = begin(&mut ctx.model.lock().unwrap(), Busy::First);
    tokio::spawn(load(ctx.clone(), seq, 1, Duration::ZERO));
}

/// Starts over: an answer still on its way is dropped.
fn begin(m: &mut Model, busy: Busy) -> u64 {
    let f = &mut m.views.files;
    f.seq += 1;
    f.busy = busy;
    f.more_error = None;
    // Rows of another filter would pass for this one's.
    if f.shown != f.filter {
        f.entries.clear();
        f.next = None;
    }
    f.state = match f.entries.is_empty() {
        true => ViewStatus::Loading,
        false => ViewStatus::Ready,
    };
    let seq = f.seq;
    m.views.touch();
    seq
}

fn filter<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, next: FilesFilter, now: bool) {
    let started = {
        let mut m = ctx.model.lock().unwrap();
        let f = &mut m.views.files;
        let old = std::mem::replace(&mut f.filter, next);
        let new = &f.filter;
        let same_choices = old.kind == new.kind && old.person == new.person;
        let same = same_choices && old.text.trim() == new.text.trim();
        let failed = matches!(f.state, ViewStatus::Error(_));
        if same && !failed && !(now && f.busy == Busy::Waiting) {
            None
        } else {
            let rest = !now && !same && same_choices && !new.text.trim().is_empty();
            let (busy, wait) = match rest {
                true => (Busy::Waiting, SEARCH_DELAY),
                false => (Busy::First, Duration::ZERO),
            };
            Some((begin(&mut m, busy), wait))
        }
    };
    ctx.publish();
    if let Some((seq, wait)) = started {
        tokio::spawn(load(ctx.clone(), seq, 1, wait));
    }
}

fn load_more<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    let tab = ctx.model.lock().unwrap().views.files.recent.tab;
    if tab == FilesTab::Recent {
        return files_recent::more(ctx);
    }
    let (seq, page) = {
        let mut m = ctx.model.lock().unwrap();
        let f = &mut m.views.files;
        let Some(page) = f.next.filter(|_| f.busy == Busy::Idle) else {
            return;
        };
        f.busy = Busy::More;
        f.more_error = None;
        (f.seq, page)
    };
    ctx.publish();
    tokio::spawn(load(ctx.clone(), seq, page, Duration::ZERO));
}

/// What a step brought.
#[derive(Default)]
struct Step {
    found: Vec<Entry>,
    /// The page to ask next: the failed one after an error.
    next: Option<u32>,
    failed: Option<SyncError>,
}

/// Asks from page `from` for `filter`: `files.list`, or with search text `search.files`,
/// which knows no type, so its results are matched here and further pages asked.
async fn step<S: SlackSource + 'static>(
    ctx: &Ctx<S>,
    filter: &FilesFilter,
    query: Option<String>,
    from: u32,
    mut seen: HashSet<String>,
) -> Step {
    let mut out = Step::default();
    let mut page = from;
    loop {
        let answer = match &query {
            None => {
                let asked = FilesQuery {
                    user: filter.person.clone(),
                    types: filter.kind.map(|k| k.types()),
                    page,
                    count: FILES_PAGE,
                    ..FilesQuery::default()
                };
                let r = ctx.source.files_list(&asked).await;
                r.map(|p| (p.files, page < p.pages))
            }
            Some(q) => {
                let r = ctx.source.search_files_sorted(q, page, SearchSort::Newest);
                r.await.map(|mut p| {
                    p.files.retain(|e| filter.kind.is_none_or(|k| k.matches(e)));
                    (p.files, p.has_more)
                })
            }
        };
        match answer {
            Ok((files, more)) => {
                let new = files.into_iter().filter(|e| seen.insert(e.file.id.clone()));
                out.found.extend(new.map(Entry::from));
                out.next = more.then_some(page + 1);
            }
            Err(e) => {
                out.next = Some(page);
                out.failed = Some(e.into());
                return out;
            }
        }
        let done = query.is_none() || out.found.len() >= MATCHES || page + 1 - from >= PAGES;
        match out.next {
            Some(n) if !done => page = n,
            _ => return out,
        }
    }
}

/// Loads those of `people` who are not known yet.
pub(super) async fn resolve<S: SlackSource + 'static>(
    ctx: &Ctx<S>,
    people: BTreeSet<String>,
) -> Result<(), SyncError> {
    ctx.know_users(people).await
}

/// The step from page `from` of load `seq`, after `wait`.
async fn load<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, seq: u64, from: u32, wait: Duration) {
    if !wait.is_zero() {
        tokio::time::sleep(wait).await;
    }
    let (filter, query, seen, more) = {
        let mut m = ctx.model.lock().unwrap();
        if m.views.files.seq != seq {
            return;
        }
        if m.views.files.busy == Busy::Waiting {
            m.views.files.busy = Busy::First;
        }
        let filter = m.views.files.filter.clone();
        let text = filter.text.trim();
        let query = (!text.is_empty()).then(|| {
            let mut q = crate::search_state::api_query(&m, text);
            if let Some(id) = &filter.person {
                q.push_str(&format!(" from:<@{id}>"));
            }
            q
        });
        // Page 1 is more too, after a deleted file.
        let f = &m.views.files;
        let more = f.busy == Busy::More;
        let shown = f.entries.iter().filter(|_| more);
        let seen = shown.map(|e| e.file.id.clone()).collect();
        (filter, query, seen, more)
    };
    let mut got = step(&ctx, &filter, query, from, seen).await;
    let people = got.found.iter().filter_map(|e| e.user.clone()).collect();
    if let Err(e) = resolve(&ctx, people).await {
        got = Step {
            next: Some(from),
            failed: Some(e),
            ..Step::default()
        };
    }
    let err = {
        let mut m = ctx.model.lock().unwrap();
        let f = &mut m.views.files;
        if f.seq != seq {
            return;
        }
        f.busy = Busy::Idle;
        f.answered += 1;
        let message = got.failed.as_ref().map(user_message);
        match message {
            Some(e) if !more && got.found.is_empty() => f.state = ViewStatus::Error(e),
            message => {
                if !more {
                    f.entries.clear();
                }
                // Else a file was deleted meanwhile: the page before is asked again.
                if !more || f.next == Some(from) {
                    f.next = got.next;
                }
                f.entries.append(&mut got.found);
                // Slack states no order.
                let newest = |e: &Entry| std::cmp::Reverse(e.created);
                f.entries.sort_by_key(newest);
                f.shown = filter;
                f.more_error = message;
                f.state = ViewStatus::Ready;
            }
        }
        m.views.touch();
        got.failed
    };
    after(&ctx, err);
}

/// [`FilesCommand::Jump`].
fn jump<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, id: String, channel: Option<String>) {
    let place = |m: &Model| {
        let tab = m.open.channel_files.tab;
        (
            m.open.selected.clone(),
            tab,
            m.views.shown,
            m.search.is_some(),
        )
    };
    let (share, seq, from) = {
        let mut m = ctx.model.lock().unwrap();
        m.views.files.jump_seq += 1;
        let share = (m.listed_file(&id)).and_then(|e| m.share_of(e, channel.as_deref()));
        (share, m.views.files.jump_seq, place(&m))
    };
    if let Some(s) = share {
        return go(ctx, s);
    }
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let answer = ctx.source.files_info(&id).await;
        let share = {
            let m = ctx.model.lock().unwrap();
            // Another jump, or the user went elsewhere meanwhile.
            if m.views.files.jump_seq != seq || place(&m) != from {
                return;
            }
            match answer {
                Ok(f) => Ok(m.share_of(&Entry::from(f), channel.as_deref())),
                Err(e @ slack_api::Error::InvalidAuth) => Err(e),
                Err(_) => Ok(None),
            }
        };
        match share {
            Ok(Some(s)) => go(&ctx, s),
            Ok(None) => ctx.toast(NO_MESSAGE, None),
            Err(e) => ctx.fail(e.into()),
        }
    });
}

/// Another conversation than the window's shows in the main one.
fn go<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, s: FileShare) {
    let here = ctx.model.window().is_none_or(|w| {
        let (channel, thread) = window_parts(w);
        channel == s.channel && thread.is_none_or(|t| s.thread_ts.as_deref() == Some(t))
    });
    let ctx = if here { ctx.clone() } else { ctx.main() };
    jump_to(&ctx, s.channel, s.ts, s.thread_ts)
}

/// [`FilesCommand::People`]: answered from the cache before the next command is read.
fn people<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, text: String) {
    load_known(ctx);
    {
        let mut m = ctx.model.lock().unwrap();
        let options = Arc::new(crate::search_filters::people_list(&m, &text));
        m.views.files.people = Some(FilesPeople { text, options });
    }
    ctx.publish();
}

pub(super) fn handle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, cmd: FilesCommand) {
    match cmd {
        FilesCommand::Download {
            channel,
            ts,
            file_id,
        } => crate::media::download(ctx, channel, ts, file_id),
        FilesCommand::DownloadAll { channel, ts } => crate::media::download_all(ctx, channel, ts),
        FilesCommand::OpenDownload { file_id, reveal } => {
            crate::media::open_download(ctx, file_id, reveal)
        }
        FilesCommand::OpenDownloadsFolder => crate::media::open_downloads_folder(ctx),
        FilesCommand::DownloadViewFile { id } => download(ctx, id),
        FilesCommand::Looked { id } => files_recent::looked(ctx, &id),
        FilesCommand::Tab(tab) => files_recent::show(ctx, tab),
        FilesCommand::Delete { id } => file_delete::start(ctx, id),
        FilesCommand::Filter(f) => filter(ctx, f, false),
        FilesCommand::FilterNow(f) => filter(ctx, f, true),
        FilesCommand::LoadMore => load_more(ctx),
        FilesCommand::Jump { id, channel } => jump(ctx, id, channel),
        FilesCommand::People { text } => people(ctx, text),
        FilesCommand::EditPending {
            local_id,
            title,
            description,
        } => file_edit::edit(ctx, local_id, &title, &description),
        FilesCommand::MovePending {
            local_id,
            anchor,
            side,
        } => file_edit::shift(ctx, local_id, anchor, side),
        FilesCommand::NewMessageShown => {
            ctx.model.lock().unwrap().uploads.pane_shown = true;
            ctx.published.notify_one();
        }
        FilesCommand::WindowOpened => {
            ctx.model.lock().unwrap().uploads.no_window = false;
            ctx.published.notify_one();
        }
    }
}

/// [`FilesCommand::DownloadViewFile`]: the file is on no loaded message, so its record comes
/// from the list that shows it.
fn download<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, id: String) {
    let file = {
        let m = ctx.model.lock().unwrap();
        m.listed_file(&id).map(|e| e.file.clone())
    };
    crate::media::download_file(ctx, id, file);
}
