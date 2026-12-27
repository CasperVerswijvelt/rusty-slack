//! Bookmarks (D14): the channel's list with its open (once per run) and on bookmark events, and
//! your changes to it. A change shows at once and goes back alone, with a toast that names the
//! reason, when Slack refuses it. The changes of one channel are sent one at a time, in order.
//!
//! Only http and https links are accepted, a blank title is the link's host, a folder needs a
//! name. [`crate::ViewState::bookmark_add`] answers each add, add folder and edit: an error for
//! the form, else the form closes. A move is ignored while the source takes no order.

use super::BookmarkCommand;
use super::serve::{Ctx, SyncError};
use crate::bookmarks::{
    BookmarkAdd, Bookmarks, Call, Change, Job, check_edit, check_link, check_title,
};
use crate::source::SlackSource;
use slack_api::Bookmark;
use std::sync::Arc;
use std::time::Duration;

/// How long bookmark events gather before one refetch of the channel's list.
const EVENT_WAIT: Duration = Duration::from_millis(500);

pub(super) fn handle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, cmd: BookmarkCommand) {
    match cmd {
        BookmarkCommand::Add {
            channel,
            folder,
            title,
            link,
            emoji,
        } => form(ctx, channel, |lists, _| {
            let (link, title) = check_link(&link, title.as_deref())?;
            Ok(Some(lists.draft(title, Some(link), emoji, folder)))
        }),
        BookmarkCommand::AddFolder {
            channel,
            title,
            emoji,
        } => form(ctx, channel, |lists, _| {
            Ok(Some(lists.draft(check_title(&title)?, None, emoji, None)))
        }),
        BookmarkCommand::Edit {
            channel,
            id,
            change,
        } => form(ctx, channel, |lists, channel| {
            let now = lists.find(channel, &id).ok_or(GONE)?;
            let was = now.title.clone();
            Ok(check_edit(now, &change)?.map(|patch| Change::Edit { id, patch, was }))
        }),
        BookmarkCommand::Remove { channel, id } => {
            let mut m = ctx.model.lock().unwrap();
            if m.bookmarks.find(&channel, &id).is_none() {
                return;
            }
            let start = m.bookmarks.push(&channel, Change::Remove { id });
            drop(m);
            pushed(ctx, channel, start);
        }
        BookmarkCommand::Move {
            channel,
            id,
            anchor,
            side,
        } => {
            let mut m = ctx.model.lock().unwrap();
            if !ctx.source.bookmark_order_editable()
                || !m.bookmarks.moves(&channel, &id, &anchor, side)
            {
                return;
            }
            let start = m
                .bookmarks
                .push(&channel, Change::Move { id, anchor, side });
            drop(m);
            pushed(ctx, channel, start);
        }
    }
}

/// A channel opened: its bookmarks load once per run.
pub(super) fn on_open<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, channel: &str) {
    if ctx.model.lock().unwrap().bookmarks.request(channel) {
        ctx.spawn_pending(load(ctx.clone(), channel.to_string(), true));
    }
}

/// A `bookmark_*` event: a channel whose list is known loads it again, once per burst,
/// [`EVENT_WAIT`] after the burst's first event.
pub(crate) fn on_event<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, channel: String) {
    if !ctx.model.lock().unwrap().bookmarks.want_refetch(&channel) {
        return;
    }
    let ctx = ctx.clone();
    tokio::spawn(async move {
        tokio::time::sleep(EVENT_WAIT).await;
        ctx.model.lock().unwrap().bookmarks.refetch_due(&channel);
        load(ctx, channel, false).await;
    });
}

async fn load<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, channel: String, on_open: bool) {
    let read = ctx.model.lock().unwrap().bookmarks.begin_read();
    match ctx.source.bookmarks_list(&channel).await {
        Ok(list) => {
            ctx.model
                .lock()
                .unwrap()
                .bookmarks
                .set(&channel, read, list);
            ctx.publish();
        }
        Err(e) => {
            if on_open {
                ctx.model.lock().unwrap().bookmarks.unrequest(&channel);
            }
            match e {
                slack_api::Error::InvalidAuth => ctx.fail(SyncError::Api(e)),
                _ => ctx.publish(),
            }
        }
    }
}

/// Answers the form with what `check` finds wrong, or queues the change it returns.
fn form<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: String,
    check: impl FnOnce(&mut Bookmarks, &str) -> Result<Option<Change>, String>,
) {
    let start = {
        let mut m = ctx.model.lock().unwrap();
        let checked = check(&mut m.bookmarks, &channel);
        let seq = m.bookmark_add.as_ref().map_or(0, |a| a.seq) + 1;
        let error = checked.as_ref().err().cloned();
        m.bookmark_add = Some(BookmarkAdd { seq, error });
        match checked {
            Ok(Some(change)) => m.bookmarks.push(&channel, change),
            _ => false,
        }
    };
    pushed(ctx, channel, start);
}

/// Publishes a queued change and, with `start`, sends the channel's queue.
fn pushed<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, channel: String, start: bool) {
    ctx.publish();
    if start {
        tokio::spawn(send_all(ctx.clone(), channel));
    }
}

/// Sends the channel's changes in turn, then reads its list again, together with the refetch of
/// Slack's own events: it has the ranks and icons Slack gave, and the truth after a refusal.
async fn send_all<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, channel: String) {
    loop {
        let Some(job) = ctx.model.lock().unwrap().bookmarks.next(&channel) else {
            break;
        };
        match send(&ctx, &channel, &job.call).await {
            Ok(real) => {
                let mut m = ctx.model.lock().unwrap();
                m.bookmarks.taken(&channel, &job, real);
                drop(m);
                ctx.publish();
            }
            Err(e) => {
                ctx.model.lock().unwrap().bookmarks.refused(&channel, &job);
                let words = refusal(&job, &e);
                ctx.write_failed(e, Some(&words));
            }
        }
    }
    ctx.publish();
    on_event(&ctx, channel);
}

/// The new bookmark of an add, when Slack returns it.
async fn send<S: SlackSource>(
    ctx: &Ctx<S>,
    channel: &str,
    call: &Call,
) -> slack_api::Result<Option<Bookmark>> {
    let source = &ctx.source;
    match call {
        Call::Add(b) => {
            let (emoji, parent) = (b.emoji.as_deref(), b.parent_id.as_deref());
            match &b.link {
                Some(link) => {
                    let added = source.bookmarks_add(channel, &b.title, link, emoji, parent);
                    added.await
                }
                None => source.bookmark_folder_add(channel, &b.title, emoji).await,
            }
        }
        Call::Edit(id, change) => source.bookmark_edit(channel, id, change).await,
        Call::Remove(id) => source.bookmark_remove(channel, id).await.map(|()| None),
        Call::Order(ids) => source.bookmark_reorder(channel, ids).await.map(|()| None),
    }
}

const GONE: &str = "This bookmark is no longer in the channel.";

/// What did not happen, and why when Slack's code says so.
fn refusal(job: &Job, e: &slack_api::Error) -> String {
    let verb = match &job.call {
        Call::Add(_) => "add",
        Call::Edit(..) => "change",
        Call::Remove(_) => "remove",
        Call::Order(_) => "move",
    };
    let what = if job.folder { "folder" } else { "bookmark" };
    let why = match e {
        slack_api::Error::Slack { code } => {
            let over = [
                ("enterprise_is_restricted", "Your account can't do this."),
                ("user_is_restricted", "Your account can't do this."),
                ("channel_not_found", "This channel is no longer available."),
                ("not_found", "It is no longer in the channel."),
                (
                    "too_many_tabs",
                    "A channel can have at most 15 tabs, and each folder is one.",
                ),
                (
                    "too_many_bookmarks",
                    "A channel can have at most 100 bookmarks.",
                ),
                ("invalid_link", "Slack doesn't accept this link."),
                ("invalid_emoji", "Slack doesn't know this emoji."),
                ("parent_with_link", "A folder can't have a link."),
                ("invalid_parent_type", "This folder can't hold links."),
                ("parent_bookmark_disabled", "This folder can't hold links."),
                (
                    "folder_not_empty",
                    "It holds more than links. Empty it in Slack first.",
                ),
            ];
            let allowed = "change this channel's bookmarks";
            format!(" {}", crate::refusal::of(code, allowed, &over))
        }
        slack_api::Error::RateLimited { .. } => " Slack is busy. Try again in a moment.".into(),
        slack_api::Error::Http(_) | slack_api::Error::Proxy(_) => {
            " Check your connection and try again.".into()
        }
        _ => " Try again.".to_string(),
    };
    format!("Couldn't {verb} the {what}.{why}")
}
