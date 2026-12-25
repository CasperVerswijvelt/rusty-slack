//! [`Command::TakeBack`]: deletes the message just sent and gives its text back. The text goes
//! back only once the message is gone, and is on disk from before the delete.

use super::serve::Ctx;
use super::writes::{hide, send_delete};
use super::{Command, ScheduledCommand, SnippetCommand};
use crate::drafts::composer_key;
use crate::outbox;
use crate::source::SlackSource;
use crate::take_back::{Answer, Sent};
use std::sync::Arc;

pub(super) fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// What `cmd` ends: another send from a composer, an edit or a delete of the message, and
/// leaving the conversation (the rest of that is in [`shown_only`]).
pub(super) fn before<S>(ctx: &Ctx<S>, cmd: &Command) {
    let mut m = ctx.model.lock().unwrap();
    let away = !m.unfocused;
    let t = &mut m.take_back;
    match cmd {
        Command::Send {
            channel: c,
            thread_ts: thread,
            ..
        }
        | Command::SendDoc {
            conversation: c,
            thread,
            ..
        }
        | Command::RunSlash {
            conversation: c,
            thread,
            ..
        }
        | Command::Scheduled(
            ScheduledCommand::Schedule {
                channel: c,
                thread_ts: thread,
                ..
            }
            | ScheduledCommand::ScheduleDoc {
                conversation: c,
                thread,
                ..
            },
        ) => t.end(&composer_key(c, thread.as_deref())),
        Command::SendRecording { key, .. } | Command::Snippet(SnippetCommand::Send { key, .. }) => {
            t.end(key)
        }
        Command::RetrySend { .. } => t.end_all(),
        Command::Edit { channel, ts, .. }
        | Command::EditDoc {
            conversation: channel,
            ts,
            ..
        }
        | Command::Delete { channel, ts } => t.end_message(channel, ts),
        // Another window in front is not leaving it: that says `WindowFocus(false)` first.
        Command::ConversationSeen(None) if away => t.end_all(),
        _ => {}
    }
}

/// Before each publish: a conversation or thread no longer shown was left.
pub(super) fn shown_only(m: &mut crate::model::Model) {
    let mut t = std::mem::take(&mut m.take_back);
    t.keep_shown(|channel, thread| match thread {
        None => m.shown_conversation() == Some(channel),
        Some(root) => m.thread.as_ref().is_some_and(|t| t.is(channel, root)),
    });
    m.take_back = t;
}

pub(super) fn press<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, key: &str) {
    let sent = ctx.model.lock().unwrap().take_back.press(key, now_ms());
    if let Some(sent) = sent {
        take(ctx, sent);
    }
}

/// Deletes `sent`, a posted message, and gives its text back.
pub(super) fn take<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, sent: Sent) {
    let Some(ts) = sent.ts.clone() else { return };
    let row = match outbox::keep_text(ctx, &sent) {
        Ok(row) => row,
        // Nothing would hold the text over a quit: the message stays.
        Err(e) => return ctx.fail(e.into()),
    };
    let channel = sent.channel.clone();
    let hidden = {
        let mut m = ctx.model.lock().unwrap();
        m.take_back.taking(sent);
        hide(&mut m, &channel, &ts)
    };
    ctx.publish();
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let answer = send_delete(&ctx, &channel, &ts, hidden).await;
        let back = {
            let mut m = ctx.model.lock().unwrap();
            let back = m.take_back.answered(&channel, &ts, answer);
            if back.is_none() {
                m.outbox_gone.push(row);
            } else if answer != Answer::Deleted {
                // Put back by the failure, though Slack said it is deleted.
                m.remove(&channel, &ts);
            }
            back
        };
        if let Some(sent) = back {
            give_back(&ctx, sent, Some(row));
        }
        ctx.publish();
    });
}

/// The message is gone: its composer gets the text, after what was typed since.
fn give_back<S>(ctx: &Ctx<S>, sent: Sent, row: Option<i64>) {
    outbox::give_back(ctx, &sent.key(), sent.out, row);
    ctx.model.lock().unwrap().take_back.count += 1;
}

/// Slack says message `ts` was deleted; whether that brought a text back.
pub(crate) fn deleted<S>(ctx: &Ctx<S>, channel: &str, ts: &str) -> bool {
    let back = ctx.model.lock().unwrap().take_back.deleted(channel, ts);
    let back = back.map(|sent| give_back(ctx, sent, None));
    back.is_some()
}
