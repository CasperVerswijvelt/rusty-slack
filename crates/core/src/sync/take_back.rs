//! [`Command::TakeBack`]: deletes the message just sent and gives its text back. The text goes
//! back only once the message is gone, and is on disk from before the delete until it is known
//! what became of the message.

use super::recording::LOST_WAITS;
use super::serve::Ctx;
use super::writes::{hide, send_delete};
use super::{Command, ScheduledCommand, SnippetCommand, THREAD_PAGE};
use crate::drafts::composer_key;
use crate::model::Model;
use crate::outbox;
use crate::source::SlackSource;
use crate::take_back::{Answer, LAST_WAITS, Over, Sent};
use crate::view::ts_num;
use std::sync::Arc;

pub(crate) fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// What `cmd` ends: another send from a composer, an edit or a delete of the message, and
/// leaving the conversation (the rest of that is in [`shown_only`]).
pub(super) fn before<S>(ctx: &Ctx<S>, cmd: &Command) {
    let mut m = ctx.model.lock().unwrap();
    let front = m.in_front(&m.open);
    if let Command::ConversationSeen(None) = cmd {
        // Another window in front is not leaving it: that says `WindowFocus` first. Nor is this
        // window leaving what another one still shows.
        if front {
            keep_shown(&mut m, 1);
        }
        return;
    }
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
        | Command::Delete { channel, ts } => {
            let row = t.end_message(channel, ts);
            m.outbox_gone.extend(row);
        }
        _ => {}
    }
}

/// Before each publish: a conversation or thread no longer shown was left.
pub(super) fn shown_only(m: &mut Model) {
    keep_shown(m, 0);
}

/// Ends the offers whose message box no window after the first `skip` shows.
fn keep_shown(m: &mut Model, skip: usize) {
    let mut t = std::mem::take(&mut m.take_back);
    t.keep_shown(|channel, thread| m.box_shown(channel, thread, skip));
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
        m.take_back.taking(sent, row);
        hide(&mut m, &channel, &ts)
    };
    crate::media::lose_clip_message(ctx, &channel, &ts);
    ctx.publish();
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let answer = send_delete(&ctx, &channel, &ts, hidden).await;
        let over = {
            let mut m = ctx.model.lock().unwrap();
            let connected = m.connected;
            (m.take_back).answered(&channel, &ts, answer, connected, now_ms())
        };
        // Put back by the failure, though Slack said it is deleted.
        if answer != Answer::Deleted && matches!(over, Some(Over::Back(..))) {
            ctx.model.lock().unwrap().remove(&channel, &ts);
        }
        settle(&ctx, over);
        ctx.publish();
        check(&ctx, Some(&channel));
        if answer == Answer::Lost {
            check_last(ctx).await;
        }
    });
}

/// One more look before the limit, and the end after it.
async fn check_last<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>) {
    for wait in LAST_WAITS {
        tokio::time::sleep(wait).await;
        check(&ctx, None);
    }
}

/// Ends a take back: its composer gets the text of a message that is gone, after what was typed
/// since and on disk first. True when it did.
fn settle<S>(ctx: &Ctx<S>, over: Option<Over>) -> bool {
    match over {
        Some(Over::Back(sent, row)) => {
            outbox::give_back(ctx, &sent.key(), sent.out, Some(row));
            ctx.model.lock().unwrap().take_back.count += 1;
            true
        }
        Some(Over::Drop(row)) => {
            ctx.model.lock().unwrap().outbox_gone.push(row);
            false
        }
        None => false,
    }
}

/// Slack says message `ts` was deleted; whether that brought a text back.
pub(crate) fn deleted<S>(ctx: &Ctx<S>, channel: &str, ts: &str) -> bool {
    let over = (ctx.model.lock().unwrap().take_back).deleted(channel, ts, now_ms());
    settle(ctx, over)
}

/// The connection is back: a deletion may have been missed.
pub(crate) fn connected<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    ctx.model.lock().unwrap().take_back.connected(now_ms());
    check(ctx, None);
    tokio::spawn(check_last(ctx.clone()));
}

/// Asks Slack whether the messages of `channel` (`None`: any) whose delete got no answer are
/// still there. After an answer that was lost, and whenever Slack is likely to answer again.
pub(crate) fn check<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, channel: Option<&str>) {
    let sent = (ctx.model.lock().unwrap().take_back).unsettled(channel, now_ms());
    for sent in sent {
        tokio::spawn(look(ctx.clone(), sent));
    }
}

/// Gone is certain at once; still there only at the last look, as the delete may still run.
async fn look<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, sent: Sent) {
    let Some(ts) = &sent.ts else { return };
    let mut there = None;
    for wait in LOST_WAITS {
        tokio::time::sleep(wait).await;
        there = is_there(&ctx, &sent, ts).await;
        if there == Some(false) {
            break;
        }
    }
    let over = {
        let mut m = ctx.model.lock().unwrap();
        (m.take_back).looked(&sent.channel, ts, there, now_ms())
    };
    settle(&ctx, over);
    if there == Some(false) {
        ctx.model.lock().unwrap().remove(&sent.channel, ts);
        let deleted = (ctx.store.lock().unwrap()).delete_message(&sent.channel, ts);
        if let Err(e) = deleted {
            ctx.fail(e.into());
        }
    }
    ctx.publish();
}

/// `None` when Slack does not say.
async fn is_there<S: SlackSource>(ctx: &Ctx<S>, sent: &Sent, ts: &str) -> Option<bool> {
    let Some(root) = &sent.thread else {
        let page = (ctx.source).history_range(&sent.channel, None, Some(ts), true, 1);
        return Some(page.await.ok()?.messages.iter().any(|m| m.ts == ts));
    };
    // The newest replies, and the root with every page.
    let page = ctx.source.replies(&sent.channel, root, THREAD_PAGE, None);
    let page = page.await.ok()?;
    let there = page.messages.iter().any(|m| m.ts == ts);
    let mut replies = page.messages.iter().filter(|m| m.ts != *root);
    let covered = !page.has_more || replies.any(|m| ts_num(&m.ts) < ts_num(ts));
    (there || covered).then_some(there)
}
