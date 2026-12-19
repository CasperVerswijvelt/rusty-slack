//! Mark unread (D12), mark all read with its undo (D11), and back and forward (D15).

use super::Command;
use super::serve::Ctx;
use super::toast::UNDO_TOAST_FOR;
use crate::nav::NavTarget;
use crate::read_state::{MarkAllEntry, MarkAllUndo, MarkState};
use crate::source::SlackSource;
use std::sync::Arc;
use std::time::Duration;

/// The wait between two `conversations.mark` calls of a mark all read (D11).
pub(crate) const MARK_ALL_SPACING: Duration = Duration::from_millis(1200);
/// Calls one mark makes at most when Slack keeps rate limiting it.
const MARK_TRIES: usize = 3;
/// The longest `Retry-After` a mark waits, as `Client::call` caps it.
const MAX_RETRY_WAIT: Duration = Duration::from_secs(60);

/// [`Command::MarkUnread`]: shows it at once, puts it back with a toast if Slack refuses.
pub(super) fn mark_unread<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: String,
    ts: String,
) {
    let Some(undo) = ctx.model.lock().unwrap().mark_unread(&channel, &ts) else {
        return;
    };
    ctx.publish();
    let ctx = ctx.clone();
    tokio::spawn(async move {
        match send_mark(&ctx, &channel).await {
            Ok(()) => store_convs(&ctx, &[channel]),
            Err(e) => {
                // A later cursor failed: not the unread one.
                let unread = ctx.model.lock().unwrap().restore_unread(&channel, undo);
                ctx.write_failed(e, unread.then_some("Could not mark as unread."));
            }
        }
    });
}

/// [`Command::MarkAllRead`]: marks every unread conversation at once, then sends the marks
/// one by one, [`MARK_ALL_SPACING`] apart.
pub(super) fn mark_all_read<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    let drain = {
        let mut m = ctx.model.lock().unwrap();
        if m.mark_all(UNDO_TOAST_FOR) == 0 {
            return;
        }
        m.views.touch();
        !std::mem::replace(&mut m.reads.draining, true)
    };
    ctx.toast("Marked all as read", Some(Command::UndoMarkAllRead));
    if drain {
        tokio::spawn(drain_marks(ctx.clone()));
    }
}

/// Sends the queued marks in order until none is left.
async fn drain_marks<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>) {
    let mut first = true;
    loop {
        if !first {
            tokio::time::sleep(MARK_ALL_SPACING).await;
        }
        first = false;
        let next = {
            let mut m = ctx.model.lock().unwrap();
            let next = m.reads.all.as_mut().and_then(|all| {
                let e = all
                    .entries
                    .iter_mut()
                    .find(|e| e.state == MarkState::Queued)?;
                e.state = MarkState::InFlight;
                Some(e.channel.clone())
            });
            if next.is_none() {
                m.reads.draining = false;
            }
            next
        };
        let Some(channel) = next else {
            return;
        };
        let r = send_mark(&ctx, &channel).await;
        let state = if r.is_ok() {
            MarkState::Sent
        } else {
            MarkState::Failed
        };
        // An undo took it out: the send above took its cursor to Slack.
        let Some(entry) = set_state(&ctx, &channel, state) else {
            continue;
        };
        match r {
            Ok(()) => store_convs(&ctx, &[channel]),
            Err(slack_api::Error::InvalidAuth) => {
                return ctx.fail(slack_api::Error::InvalidAuth.into());
            }
            Err(_) => {
                {
                    let mut m = ctx.model.lock().unwrap();
                    m.restore_entry(&entry);
                    m.views.touch();
                }
                ctx.publish();
            }
        }
    }
}

/// The in-flight entry of `channel` takes `state`; `None` when an undo took it out.
fn set_state<S>(ctx: &Ctx<S>, channel: &str, state: MarkState) -> Option<MarkAllEntry> {
    let mut m = ctx.model.lock().unwrap();
    let all = m.reads.all.as_mut()?;
    let e = all
        .entries
        .iter_mut()
        .find(|e| e.channel == channel && e.state == MarkState::InFlight)?;
    e.state = state;
    Some(e.clone())
}

/// [`Command::UndoMarkAllRead`]: puts the read state back at once, then marks the sent ones
/// back on Slack, one by one.
pub(super) fn undo_mark_all_read<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    let MarkAllUndo { remark, restored } = {
        let mut m = ctx.model.lock().unwrap();
        let Some(undo) = m.undo_mark_all(UNDO_TOAST_FOR) else {
            return;
        };
        if m.toast.current.as_ref().and_then(|t| t.undo.as_ref()) == Some(&Command::UndoMarkAllRead)
        {
            m.toast.current = None;
        }
        m.views.touch();
        undo
    };
    store_convs(ctx, &restored);
    if remark.is_empty() {
        return;
    }
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let mut failed = false;
        for (i, channel) in remark.into_iter().enumerate() {
            if i > 0 {
                tokio::time::sleep(MARK_ALL_SPACING).await;
            }
            match send_mark(&ctx, &channel).await {
                Ok(()) => {}
                Err(slack_api::Error::InvalidAuth) => {
                    return ctx.fail(slack_api::Error::InvalidAuth.into());
                }
                Err(_) => failed = true,
            }
        }
        if failed {
            ctx.toast("Could not mark every conversation unread again.", None);
        }
    });
}

/// `conversations.mark` with the read cursor `channel` has at each call, so the latest action
/// wins: tried again after a rate limit's `Retry-After`, and sent again when the cursor moved
/// during a call. `Ok` when Slack took the last cursor sent, or there was none to send (no
/// cursor, or the one Slack holds as far as we know).
pub(super) async fn send_mark<S: SlackSource>(
    ctx: &Ctx<S>,
    channel: &str,
) -> slack_api::Result<()> {
    let mut tries = 1;
    loop {
        let Some(ts) = ctx.model.lock().unwrap().next_mark(channel) else {
            return Ok(());
        };
        match ctx.source.mark(channel, &ts).await {
            Ok(()) => {
                let mut m = ctx.model.lock().unwrap();
                m.reads.acked.insert(channel.to_string(), ts);
            }
            Err(slack_api::Error::RateLimited { retry_after }) if tries < MARK_TRIES => {
                tries += 1;
                tokio::time::sleep(retry_after.min(MAX_RETRY_WAIT)).await;
            }
            Err(e) => {
                ctx.model.lock().unwrap().forget_sent(channel, &ts);
                return Err(e);
            }
        }
    }
}

/// Writes the model's copy of `ids` to the cache, then publishes.
fn store_convs<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, ids: &[String]) {
    let convs: Vec<_> = {
        let m = ctx.model.lock().unwrap();
        m.convs
            .iter()
            .filter(|c| ids.contains(&c.id))
            .cloned()
            .collect()
    };
    let stored = ctx.store.lock().unwrap().put_conversations(&convs);
    match stored {
        Ok(()) => ctx.publish(),
        Err(e) => ctx.fail(e.into()),
    }
}

/// [`Command::Back`] (`forward` false) and [`Command::Forward`]: opens the entry without
/// recording it. The step is taken even when the conversation is gone. Gives the entry and the
/// side list shown with it.
pub(super) fn step<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    forward: bool,
) -> Option<(NavTarget, Option<crate::views::ViewKind>)> {
    let mut m = ctx.model.lock().unwrap();
    let target = if forward {
        m.history.forward()
    } else {
        m.history.back()
    }?;
    Some((target, m.history.current_side()))
}
