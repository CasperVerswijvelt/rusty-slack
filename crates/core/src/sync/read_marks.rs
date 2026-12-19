//! Mark unread (D12), mark all read with its undo (D11), and back and forward (D15).

use super::Command;
use super::serve::Ctx;
use super::toast::UNDO_TOAST_FOR;
use crate::nav::NavTarget;
use crate::read_state::{MarkAllUndo, MarkState};
use crate::source::SlackSource;
use std::sync::Arc;
use std::time::Duration;

/// The wait between two `conversations.mark` calls of a mark all read (D11).
pub(crate) const MARK_ALL_SPACING: Duration = Duration::from_millis(1200);
/// Calls one mark makes at most when Slack keeps rate limiting it.
const MARK_TRIES: usize = 3;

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
        match mark_retrying(&ctx, &channel, &undo.cursor).await {
            Ok(()) => store_convs(&ctx, &[channel]),
            Err(e) => {
                ctx.model.lock().unwrap().restore_unread(&channel, undo);
                match e {
                    slack_api::Error::InvalidAuth => ctx.fail(e.into()),
                    _ => ctx.toast("Could not mark as unread.", None),
                }
            }
        }
    });
}

/// [`Command::MarkAllRead`]: marks every unread conversation at once, then sends the marks
/// one by one, [`MARK_ALL_SPACING`] apart.
pub(super) fn mark_all_read<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    let drain = {
        let mut m = ctx.model.lock().unwrap();
        if m.mark_all() == 0 {
            return;
        }
        m.views.touch();
        let start = !m.reads.draining;
        m.reads.draining = true;
        start.then_some(m.reads.batch)
    };
    ctx.toast("Marked all as read", Some(Command::UndoMarkAllRead));
    if let Some(batch) = drain {
        tokio::spawn(drain_marks(ctx.clone(), batch));
    }
}

/// Sends the queued marks of batch `batch` in order until none is left or it was undone.
async fn drain_marks<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, batch: u64) {
    let mut first = true;
    loop {
        if !first {
            tokio::time::sleep(MARK_ALL_SPACING).await;
        }
        first = false;
        let next = {
            let mut m = ctx.model.lock().unwrap();
            if m.reads.batch != batch {
                return;
            }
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
        let r = mark_retrying(&ctx, &channel, &ts).await;
        let undone = ctx.model.lock().unwrap().reads.batch != batch;
        if undone {
            // The undo put it back here already; Slack goes back too.
            if r.is_ok()
                && let Some(old) = old
            {
                let _ = mark_retrying(&ctx, &channel, &old).await;
            }
            return;
        }
        match r {
            Ok(()) => {
                set_state(&ctx, &channel, MarkState::Sent);
                store_convs(&ctx, &[channel]);
            }
            Err(slack_api::Error::InvalidAuth) => {
                return ctx.fail(slack_api::Error::InvalidAuth.into());
            }
            Err(_) => {
                {
                    let mut m = ctx.model.lock().unwrap();
                    let entry = m.reads.all.as_mut().and_then(|all| {
                        let e = all
                            .entries
                            .iter_mut()
                            .find(|e| e.channel == channel && e.state == MarkState::InFlight)?;
                        e.state = MarkState::Failed;
                        Some(e.clone())
                    });
                    if let Some(e) = entry {
                        m.restore_entry(&e);
                    }
                    m.views.touch();
                }
                ctx.publish();
            }
        }
    }
}

fn set_state<S>(ctx: &Ctx<S>, channel: &str, state: MarkState) {
    let mut m = ctx.model.lock().unwrap();
    if let Some(e) = m.reads.all.as_mut().and_then(|all| {
        all.entries
            .iter_mut()
            .find(|e| e.channel == channel && e.state == MarkState::InFlight)
    }) {
        e.state = state;
    }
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
        for (i, (channel, ts)) in remark.into_iter().enumerate() {
            if i > 0 {
                tokio::time::sleep(MARK_ALL_SPACING).await;
            }
            match mark_retrying(&ctx, &channel, &ts).await {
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

/// `conversations.mark`, tried again after a rate limit's `Retry-After`.
async fn mark_retrying<S: SlackSource>(
    ctx: &Ctx<S>,
    channel: &str,
    ts: &str,
) -> slack_api::Result<()> {
    let mut tries = 1;
    loop {
        match ctx.source.mark(channel, ts).await {
            Err(slack_api::Error::RateLimited { retry_after }) if tries < MARK_TRIES => {
                tries += 1;
                tokio::time::sleep(retry_after).await;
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
