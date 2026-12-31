//! Mark unread (D12), mark all read with its undo (D11), and back and forward (D15).

use super::Command;
use super::serve::Ctx;
use crate::read_state::Next;
use crate::read_state::Wish;
use crate::source::SlackSource;
use crate::views::{UnreadFilter, UnreadScope};
use std::sync::Arc;
use std::time::Duration;

/// The least time between two `conversations.mark` calls, as for mark all read (D11).
pub(crate) const MARK_ALL_SPACING: Duration = Duration::from_millis(1200);
/// Calls one mark makes at most when Slack keeps rate limiting it.
const MARK_TRIES: usize = 3;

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
    marked(ctx, UnreadFilter::All.marked_toast(), n, start);
}

/// [`Command::MarkShownRead`]: as mark all read, for what the Unreads view takes.
pub(super) fn mark_shown_read<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, scope: UnreadScope) {
    let (n, start) = {
        let mut m = ctx.model.lock().unwrap();
        m.views.touch();
        m.mark_filtered(&scope)
    };
    marked(ctx, scope.marked_toast(), n, start);
}

fn marked<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, toast: &str, n: usize, start: bool) {
    if n == 0 {
        return;
    }
    ctx.toast(toast, Some(Command::UndoMarkAllRead));
    send_wishes(ctx, start);
}

/// [`Command::UndoMarkAllRead`]: puts the read state back at once, then sends the old
/// cursors.
pub(super) fn undo_mark_all_read<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    let undo = {
        let mut m = ctx.model.lock().unwrap();
        // The undo lasts as long as the toast that offers it.
        let offered = m.toast.current.as_ref().and_then(|t| t.undo.as_ref());
        if offered != Some(&Command::UndoMarkAllRead) {
            return;
        }
        m.toast.current = None;
        m.views.touch();
        m.undo_mark_all()
    };
    let Some((restored, start)) = undo else {
        return ctx.publish();
    };
    store_convs(ctx, &restored);
    send_wishes(ctx, start);
}

/// Starts the drain when a wish asked for it.
pub(crate) fn send_wishes<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, start: bool) {
    if start {
        tokio::spawn(drain(ctx.clone()));
    }
}

/// Waits up to `wait` until no single mark is on its way to Slack.
pub(super) async fn sent<S: SlackSource>(ctx: &Ctx<S>, wait: Duration) {
    let settled = ctx.model.lock().unwrap().reads.settled.clone();
    let all = async {
        while ctx.model.lock().unwrap().reads.sending() {
            settled.notified().await;
        }
    };
    let _ = tokio::time::timeout(wait, all).await;
}

/// Slack is there again: the marks it did not get go out. Call after its positions are applied.
pub(crate) fn resend<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    let start = ctx.model.lock().unwrap().resend_wishes();
    send_wishes(ctx, start);
}

/// Whether the call did not reach Slack, or its answer was lost.
fn unreached(e: &slack_api::Error) -> bool {
    use slack_api::Error;
    matches!(e, Error::Http(_) | Error::Proxy(_)) || e.may_have_run()
}

/// Sends the queued wishes until none is left or Slack cannot be reached: single ones at once, batch ones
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
                if !send_wish(&ctx, &channel).await {
                    return;
                }
            }
        }
    }
}

/// `conversations.mark` with the wish `channel` has at each call ([`Model::send_wish`]): tried
/// again after a rate limit's `Retry-After`, and sent again when the wish changed during a
/// call. A wish Slack took is dropped; one it refused too, with a toast, and the next server
/// value shows. False when Slack could not be reached: this wish and the others are kept.
///
/// [`Model::send_wish`]: crate::model::Model::send_wish
async fn send_wish<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, channel: &str) -> bool {
    let mut tries = 1;
    loop {
        let Some(wish) = ctx.model.lock().unwrap().send_wish(channel) else {
            return true;
        };
        let r = ctx.source.mark(channel, &wish.0).await;
        let current = ctx.model.lock().unwrap().send_wish(channel).as_ref() == Some(&wish);
        match r {
            Ok(()) if current => {
                ctx.model.lock().unwrap().reads.settle(channel);
                store_convs(ctx, &[channel.to_string()]);
                return true;
            }
            Err(e) if current && unreached(&e) => {
                ctx.model.lock().unwrap().keep_wishes();
                return false;
            }
            // The full wait, never shorter: an early call can extend the limit. A changed wish
            // starts its tries again, still after the wait.
            Err(slack_api::Error::RateLimited { retry_after })
                if tries < MARK_TRIES || !current =>
            {
                tries = if current { tries + 1 } else { 1 };
                tokio::time::sleep(retry_after).await;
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
                let text = if matches!(wish.1, Wish::Unread | Wish::Undo) {
                    "Couldn't mark as unread. Try again."
                } else {
                    "Couldn't mark as read. Try again."
                };
                ctx.write_failed(e, Some(text));
                return true;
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
