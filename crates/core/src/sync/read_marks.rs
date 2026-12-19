//! Mark unread (D12), mark all read with its undo (D11), and back and forward (D15).

use super::Command;
use super::serve::Ctx;
use super::toast::UNDO_TOAST_FOR;
use crate::nav::NavTarget;
use crate::read_state::Next;
use crate::read_state::Wish;
use crate::source::SlackSource;
use std::sync::Arc;
use std::time::Duration;

/// The least time between two `conversations.mark` calls, as for mark all read (D11).
pub(crate) const MARK_ALL_SPACING: Duration = Duration::from_millis(1200);
/// Calls one mark makes at most when Slack keeps rate limiting it.
const MARK_TRIES: usize = 3;
/// The longest `Retry-After` a mark waits, as `Client::call` caps it.
const MAX_RETRY_WAIT: Duration = Duration::from_secs(60);

/// [`Command::MarkUnread`]: shows it at once, then sends it.
pub(super) fn mark_unread<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: String,
    ts: String,
) {
    let start = ctx.model.lock().unwrap().mark_unread(&channel, &ts);
    ctx.publish();
    send_wishes(ctx, start);
}

/// [`Command::MarkAllRead`]: marks every unread conversation at once, then sends the marks
/// one by one, [`MARK_ALL_SPACING`] apart.
pub(super) fn mark_all_read<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    let (n, start) = {
        let mut m = ctx.model.lock().unwrap();
        m.views.touch();
        m.mark_all()
    };
    if n == 0 {
        return;
    }
    ctx.toast("Marked all as read", Some(Command::UndoMarkAllRead));
    send_wishes(ctx, start);
}

/// [`Command::UndoMarkAllRead`]: puts the read state back at once, then sends the old
/// cursors.
pub(super) fn undo_mark_all_read<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    let (restored, start) = {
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
    send_wishes(ctx, start);
}

/// Starts the drain when a wish asked for it.
pub(super) fn send_wishes<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, start: bool) {
    if start {
        tokio::spawn(drain(ctx.clone()));
    }
}

/// Sends the queued wishes until none is left: single ones at once, batch ones
/// [`MARK_ALL_SPACING`] apart.
async fn drain<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>) {
    let wake = ctx.model.lock().unwrap().reads.wake.clone();
    let mut last: Option<tokio::time::Instant> = None;
    loop {
        let due = last.map(|at| at + MARK_ALL_SPACING);
        let spaced = due.is_none_or(|d| d <= tokio::time::Instant::now());
        let next = ctx.model.lock().unwrap().next_wish(spaced);
        match next {
            Next::Done => return,
            Next::Wait => {
                let due = due.unwrap_or_else(tokio::time::Instant::now);
                let _ = tokio::time::timeout_at(due, wake.notified()).await;
            }
            Next::Send(channel, batch) => {
                if batch {
                    last = Some(tokio::time::Instant::now());
                }
                send_wish(&ctx, &channel).await;
            }
        }
    }
}

/// `conversations.mark` with the wish `channel` has at each call ([`Model::send_wish`]): tried
/// again after a rate limit's `Retry-After`, and sent again when the wish changed during a
/// call. A wish Slack took is dropped; one it refused too, with a toast, and the next server
/// value shows.
///
/// [`Model::send_wish`]: crate::model::Model::send_wish
async fn send_wish<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, channel: &str) {
    let mut tries = 1;
    loop {
        let Some(wish) = ctx.model.lock().unwrap().send_wish(channel) else {
            return;
        };
        let r = ctx.source.mark(channel, &wish.0).await;
        let current = ctx.model.lock().unwrap().send_wish(channel).as_ref() == Some(&wish);
        match r {
            Ok(()) if current => {
                ctx.model.lock().unwrap().reads.settle(channel);
                return store_convs(ctx, &[channel.to_string()]);
            }
            // A changed wish starts its tries again, still after the wait.
            Err(slack_api::Error::RateLimited { retry_after })
                if tries < MARK_TRIES || !current =>
            {
                tries = if current { tries + 1 } else { 1 };
                tokio::time::sleep(retry_after.min(MAX_RETRY_WAIT)).await;
            }
            Err(e) if current || matches!(e, slack_api::Error::InvalidAuth) => {
                {
                    let mut m = ctx.model.lock().unwrap();
                    if matches!(e, slack_api::Error::InvalidAuth) {
                        let all: Vec<String> = m.reads.wishes.keys().cloned().collect();
                        for c in all {
                            m.reads.settle(&c);
                        }
                    }
                    m.reads.settle(channel);
                }
                let text = if wish.1 != Wish::MarkAll && wish.2 {
                    "Could not mark as unread."
                } else {
                    "Could not mark as read."
                };
                return ctx.write_failed(e, Some(text));
            }
            // The wish changed during the call: send the new one.
            _ => tries = 1,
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
