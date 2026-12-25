//! [`Command::OpenLinked`]: a channel mention or a message link clicked in the app.

use super::Command;
use super::serve::{Ctx, SyncError, open_recorded};
use super::views::jump_to;
use crate::model::{Linking, Model};
use crate::search_state::mpdm_handles;
use crate::source::SlackSource;
use slack_api::ConversationInfo;
use slack_store::{ConversationKind, ConversationRecord};
use std::sync::Arc;

/// The toast for a conversation Slack does not show you: private, deleted or never there.
const CANNOT_OPEN: &str = "Couldn't open this channel. It may be private or deleted.";
/// The toast when Slack could not be asked.
const TRY_AGAIN: &str = "Couldn't open this channel. Try again.";

/// Whether `cmd` goes somewhere: a link still being looked up is then dropped.
pub(super) fn navigates(cmd: &Command) -> bool {
    matches!(
        cmd,
        Command::OpenLinked { .. }
            | Command::OpenChannel(_)
            | Command::Back
            | Command::Forward
            | Command::OpenView(_)
            | Command::OpenThread { .. }
            | Command::OpenThreadFromView { .. }
            | Command::OpenActivityItem { .. }
            | Command::OpenSavedItem { .. }
            | Command::JumpToMessage { .. }
            | Command::JumpToDate { .. }
            | Command::Search { .. }
            | Command::SearchTab { .. }
            | Command::RefineSearch { .. }
            | Command::CloseSearch
            | Command::OpenDm { .. }
            | Command::OpenDmAndSend { .. }
            | Command::OpenDmAndSendDoc { .. }
            | Command::Join { .. }
            | Command::CreateChannel { .. }
            | Command::CloseBrowser
    )
}

pub(super) fn open<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: String,
    ts: Option<String>,
    thread_ts: Option<String>,
) {
    if ctx.has_conversation(&channel) {
        return show(ctx, channel, ts, thread_ts);
    }
    // Not in the sidebar: ask what it is, and whether you may see it.
    let since = {
        let mut m = ctx.model.lock().unwrap();
        let asked = m.nav_seq;
        // Asked again while the lookup runs: its one answer opens what was asked last.
        let running = m.linking.replace(Linking {
            channel: channel.clone(),
            ts,
            thread_ts,
            asked,
        });
        if running.is_some_and(|l| l.channel == channel) {
            return;
        }
        m.changes.now()
    };
    let task = ctx.clone();
    ctx.spawn_pending(async move {
        let info = match task.source.conversation_info(&channel).await {
            Ok(info) => info,
            Err(e) => {
                give_up(&mut task.model.lock().unwrap(), &channel);
                let text = match e {
                    slack_api::Error::Slack { .. } => CANNOT_OPEN,
                    _ => TRY_AGAIN,
                };
                return task.write_failed(e, Some(text));
            }
        };
        let user = match &info.user {
            Some(user) => load_user(&task, user).await,
            None => Ok(()),
        };
        let link = {
            let mut m = task.model.lock().unwrap();
            if let Err(e) = user {
                give_up(&mut m, &channel);
                drop(m);
                return task.fail(e);
            }
            // You went elsewhere meanwhile: stay there.
            let link = m.linking.take_if(|l| l.channel == channel);
            let Some(link) = link.filter(|l| l.asked == m.nav_seq) else {
                return;
            };
            super::details::apply_info(&mut m, &channel, &info, since);
            let private = m.private_since(&channel, since).unwrap_or(info.is_private);
            let mut record = record(&channel, info);
            record.is_private = private;
            m.previewed.insert(channel.clone());
            m.entering = Some(record);
            link
        };
        show(&task, channel, link.ts, link.thread_ts);
    });
}

fn show<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: String,
    ts: Option<String>,
    thread_ts: Option<String>,
) {
    match ts {
        Some(ts) => {
            ctx.model.lock().unwrap().channels.query = None;
            jump_to(ctx, channel, ts, thread_ts)
        }
        None => {
            // The browser goes with the view that shows the channel, not before it.
            if open_recorded(ctx, channel) {
                ctx.model.lock().unwrap().channels.query = None;
            }
        }
    }
}

/// The lookup of `channel` failed: unless you went elsewhere, history is back on what shows.
fn give_up(m: &mut Model, channel: &str) {
    let link = m.linking.take_if(|l| l.channel == channel);
    if link.is_some_and(|l| l.asked == m.nav_seq) {
        m.history.settle(false);
    }
}

async fn load_user<S: SlackSource + 'static>(ctx: &Ctx<S>, user: &str) -> Result<(), SyncError> {
    let missing = ctx.known_users([user.to_string()].into())?;
    let fetched = super::users::fetch_users(&ctx.source, missing).await?;
    ctx.add_users(fetched)
}

/// The record of a conversation the sidebar lacks, from `conversations.info`.
pub(super) fn record(channel: &str, info: ConversationInfo) -> ConversationRecord {
    let kind = if info.is_im {
        ConversationKind::Im
    } else if info.is_mpim {
        ConversationKind::Mpim
    } else {
        ConversationKind::Channel
    };
    ConversationRecord {
        id: channel.into(),
        name: match kind {
            ConversationKind::Mpim => mpdm_handles(&info.name),
            _ => info.name,
        },
        kind,
        is_private: info.is_private,
        unread: false,
        mentions: 0,
        latest_ts: None,
        dm_peer: info.user,
        mpim_members: Vec::new(),
        last_read: None,
    }
}
