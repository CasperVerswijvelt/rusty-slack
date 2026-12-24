//! Your status (D8): written at once and put back with a toast when Slack refuses it, then the
//! notification pause that goes with it and your recent statuses; and the one timer that hides
//! statuses as they end (D10).

use super::dnd::{self, PAUSE_REFUSED, RESUME_REFUSED};
use super::serve::Ctx;
use crate::emoji_names::{send_name, text_names};
use crate::saved::now_secs;
use crate::source::SlackSource;
use crate::status::{ClearAfter, expiration_in, wire};
use crate::status_dialog::{PauseStep, remember};
use slack_store::UserRecord;
use std::sync::Arc;
use std::time::Duration;
use tokio::task::JoinHandle;

const PASSED: &str = "Could not set the status. Its end has passed.";
const TOO_FAR: &str = "Could not set the status. Its end is more than a year away.";
const YEAR: i64 = 365 * 24 * 60 * 60;

/// Sets the status, empty to clear it, and with `pause` holds notifications until its end. The
/// handle answers whether Slack took the status; `None` when nothing was sent.
pub(super) fn set<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    text: &str,
    emoji: &str,
    clear: ClearAfter,
    pause: bool,
) -> Option<JoinHandle<bool>> {
    let custom = ctx.model.lock().unwrap().emoji.clone();
    let (text, emoji) = wire(
        &text_names(text, &custom),
        &send_name(emoji.trim().trim_matches(':'), &custom),
    );
    let clearing = text.is_empty() && emoji.is_empty();
    let prev = {
        let m = ctx.model.lock().unwrap();
        let me = m.self_id.as_deref()?;
        m.users.get(me).cloned()
    };
    let at = now_secs();
    // Editing a status may keep its end, however far.
    let kept_end = matches!(clear, ClearAfter::At(end)
        if prev.as_ref().is_some_and(|p| p.status_expiration == Some(end)));
    if let ClearAfter::At(end) = clear
        && !clearing
    {
        let wrong = match end {
            _ if end <= at => Some(PASSED),
            _ if end > at + YEAR && !kept_end => Some(TOO_FAR),
            _ => None,
        };
        if let Some(text) = wrong {
            ctx.toast(text, None);
            return None;
        }
    }
    let expiration = match (&prev, clearing) {
        (_, true) => 0,
        (Some(p), _) => expiration_in(clear, p.tz.as_deref(), p.tz_offset, ctx.tz, at),
        (None, _) => expiration_in(clear, None, None, ctx.tz, at),
    };
    let generation = {
        let mut m = ctx.model.lock().unwrap();
        m.status_kept.generation += 1;
        m.status_kept.generation
    };
    let next = prev.as_ref().map(|p| UserRecord {
        status_text: Some(text.clone()),
        status_emoji: Some(emoji.clone()),
        status_expiration: Some(expiration),
        ..p.clone()
    });
    if let Some(n) = &next {
        put(ctx, n.clone());
    }
    let failed = if clearing {
        "Could not clear the status."
    } else {
        "Could not set the status."
    };
    let ctx = ctx.clone();
    Some(tokio::spawn(async move {
        let Err(e) = ctx
            .source
            .users_profile_set_status(&text, &emoji, expiration)
            .await
        else {
            if !clearing {
                add_recent(&ctx, &text, &emoji, clear, kept_end);
            }
            let end = (pause && expiration > 0).then_some(expiration);
            tokio::spawn(settle_pause(ctx, generation, end));
            return true;
        };
        // Put back unless a live event changed the user since.
        if let (Some(prev), Some(next)) = (prev, next) {
            let unchanged = ctx.model.lock().unwrap().users.get(&next.id) == Some(&next);
            if unchanged {
                put(&ctx, prev);
            }
        }
        ctx.write_failed(e, Some(failed));
        false
    }))
}

fn add_recent<S: Send + Sync + 'static>(
    ctx: &Arc<Ctx<S>>,
    text: &str,
    emoji: &str,
    clear: ClearAfter,
    kept_end: bool,
) {
    let recents = {
        let mut m = ctx.model.lock().unwrap();
        remember(&mut m.status_kept.recents, emoji, text, clear, kept_end);
        m.status_kept.recents.clone()
    };
    let _ = ctx.store.lock().unwrap().replace_status_recents(&recents);
    ctx.publish();
}

/// Starts, moves or ends your status's pause for the save or clear `generation`, which wants
/// one until `end`. A later save or clear does that instead, after the call of this one.
async fn settle_pause<S: SlackSource + 'static>(
    ctx: Arc<Ctx<S>>,
    generation: u64,
    end: Option<i64>,
) {
    let turn = ctx.model.lock().unwrap().status_kept.turn.clone();
    let _turn = turn.lock().await;
    let step = || {
        let m = ctx.model.lock().unwrap();
        let latest = m.status_kept.generation == generation;
        let step = m.pause_step(end, now_secs()).filter(|_| latest);
        (step, m.dnd.known)
    };
    let mut next = step();
    if next == (Some(PauseStep::Start), false) {
        // A pause that lasts longer must not be cut short.
        dnd::refresh(ctx.clone()).await;
        next = step();
    }
    let (r, refused) = match (next.0, end) {
        (Some(PauseStep::Start), Some(end)) => {
            (dnd::snooze_for_status(&ctx, end).await, PAUSE_REFUSED)
        }
        (Some(PauseStep::End), _) => (dnd::end_snooze(&ctx).await, RESUME_REFUSED),
        _ => return,
    };
    if let Err(e) = r {
        ctx.write_failed(e, Some(refused));
    }
}

fn put<S>(ctx: &Arc<Ctx<S>>, user: UserRecord) {
    match ctx.add_users(vec![user]) {
        Ok(()) => ctx.publish(),
        Err(e) => ctx.fail(e),
    }
}

/// Runs until the core is dropped: at the soonest end of any status, builds rows and the
/// sidebar again without it (one timer; a change of users sets it anew).
pub(super) async fn watch_expiry<S: Send + Sync + 'static>(ctx: Arc<Ctx<S>>) {
    loop {
        let now = now_secs();
        let next = ctx.model.lock().unwrap().users.next_expiry(now);
        let Some(end) = next else {
            ctx.status_wake.notified().await;
            continue;
        };
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs((end - now) as u64)) => {
                ctx.model.lock().unwrap().users.expired += 1;
                ctx.publish();
            }
            _ = ctx.status_wake.notified() => {}
        }
    }
}
