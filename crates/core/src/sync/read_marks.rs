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
        match mark_retrying(&ctx, &channel, &undo.cursor, None).await {
            Ok(()) => store_convs(&ctx, &[channel]),
            Err(e) => {
                ctx.model.lock().unwrap().restore_unread(&channel, undo);
                ctx.write_failed(e, Some("Could not mark as unread."));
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
                Some((e.channel.clone(), e.ts.clone(), e.before.2.clone()))
            });
            if next.is_none() {
                m.reads.draining = false;
            }
            next
        };
        let Some((channel, ts, old)) = next else {
            return;
        };
        let r = mark_retrying(&ctx, &channel, &ts, None).await;
        // A Mark unread that came meanwhile wins: its cursor goes to Slack again.
        let held = ctx.model.lock().unwrap().reads.held.get(&channel).cloned();
        if r.is_ok()
            && let Some(held) = held
        {
            let _ = mark_retrying(&ctx, &channel, &held, None).await;
        }
        let state = if r.is_ok() {
            MarkState::Sent
        } else {
            MarkState::Failed
        };
        let Some(entry) = set_state(&ctx, &channel, state) else {
            // An undo took it out and put it back here already; Slack goes back too.
            if r.is_ok()
                && let Some(old) = old
            {
                let _ = mark_retrying(&ctx, &channel, &old, None).await;
            }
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
    let (MarkAllUndo { remark, restored }, batch) = {
        let mut m = ctx.model.lock().unwrap();
        let Some(undo) = m.undo_mark_all(UNDO_TOAST_FOR) else {
            return;
        };
        if m.toast.current.as_ref().and_then(|t| t.undo.as_ref()) == Some(&Command::UndoMarkAllRead)
        {
            m.toast.current = None;
        }
        m.views.touch();
        (undo, m.reads.batch)
    };
    store_convs(ctx, &restored);
    if remark.is_empty() {
        return;
    }
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let mut failed = false;
        for (i, (channel, ts)) in remark.into_iter().enumerate() {
            if i > 0 {
                tokio::time::sleep(MARK_ALL_SPACING).await;
            }
            // A newer mark all read wins over marking back.
            if ctx.model.lock().unwrap().reads.batch != batch {
                return;
            }
            match mark_retrying(&ctx, &channel, &ts, Some(batch)).await {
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

/// `conversations.mark`, tried again after a rate limit's `Retry-After`. With `batch`, a retry
/// is dropped (`Ok`) once a newer mark all read moved the batch on.
async fn mark_retrying<S: SlackSource>(
    ctx: &Ctx<S>,
    channel: &str,
    ts: &str,
    batch: Option<u64>,
) -> slack_api::Result<()> {
    let mut tries = 1;
    loop {
        match ctx.source.mark(channel, ts).await {
            Err(slack_api::Error::RateLimited { retry_after }) if tries < MARK_TRIES => {
                tries += 1;
                tokio::time::sleep(retry_after.min(MAX_RETRY_WAIT)).await;
                if batch.is_some_and(|b| ctx.model.lock().unwrap().reads.batch != b) {
                    return Ok(());
                }
            }
            r => return r,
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
