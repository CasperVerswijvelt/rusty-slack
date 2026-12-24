//! Bookmarks (D14): the channel's list with its open (once per run) and on bookmark events,
//! and adding a link: shown at once, put back with a toast when Slack refuses it.
//!
//! [`BookmarkCommand::Add`]: shown at once, then added on Slack; a refusal removes it with a
//! toast. Only http and https links are accepted, a blank `title` is the link's host.
//! [`ViewState::bookmark_add`] answers each call: an error for the form, else the form
//! closes.

use super::BookmarkCommand;
use super::serve::{Ctx, SyncError};
use crate::bookmarks::{BookmarkAdd, check_link};
use crate::source::SlackSource;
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
        } => add(ctx, channel, folder, link, title, emoji),
        // Nothing sends these yet: T2 of docs/plans/channel-admin.md.
        BookmarkCommand::AddFolder { .. }
        | BookmarkCommand::Edit { .. }
        | BookmarkCommand::Remove { .. }
        | BookmarkCommand::Move { .. } => {}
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
    match ctx.source.bookmarks_list(&channel).await {
        Ok(list) => {
            ctx.model.lock().unwrap().bookmarks.set(&channel, list);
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

/// [`BookmarkCommand::Add`]. The form's result is in [`crate::ViewState::bookmark_add`].
fn add<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: String,
    folder: Option<String>,
    link: String,
    title: Option<String>,
    emoji: Option<String>,
) {
    let checked = check_link(&link, title.as_deref());
    let local = {
        let mut m = ctx.model.lock().unwrap();
        let seq = m.bookmark_add.as_ref().map_or(0, |a| a.seq) + 1;
        let error = checked.as_ref().err().cloned();
        m.bookmark_add = Some(BookmarkAdd { seq, error });
        checked.as_ref().ok().map(|(link, title)| {
            m.bookmarks
                .add_local(&channel, title, link, emoji.clone(), folder.clone())
        })
    };
    let (Ok((link, title)), Some(local)) = (checked, local) else {
        return ctx.publish();
    };
    ctx.publish();
    let ctx = ctx.clone();
    tokio::spawn(async move {
        match ctx
            .source
            .bookmarks_add(&channel, &title, &link, emoji.as_deref(), folder.as_deref())
            .await
        {
            Ok(real) => {
                ctx.model
                    .lock()
                    .unwrap()
                    .bookmarks
                    .confirm(&channel, &local, real);
                ctx.publish();
            }
            Err(e) => {
                ctx.model
                    .lock()
                    .unwrap()
                    .bookmarks
                    .drop_local(&channel, &local);
                ctx.write_failed(e, Some("Could not add the bookmark."));
            }
        }
    });
}
