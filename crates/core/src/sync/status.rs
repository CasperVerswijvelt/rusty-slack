//! Your status (D8): written at once and put back with a toast when Slack refuses it, then the
//! notification pause that goes with it and your recent statuses; and the one timer that hides
//! statuses as they end (D10).

use super::dnd::{self, PAUSE_REFUSED, RESUME_REFUSED};
use super::serve::Ctx;
use crate::emoji_names::{send_name, text_names};
use crate::model::Model;
use crate::refused_forms::{FormKey, FormText};
use crate::saved::now_secs;
use crate::schedule::check_status_end;
use crate::source::SlackSource;
use crate::status::{ClearAfter, expiration_in, typed_status, wire};
use crate::status_dialog::{PauseStep, remember};
use slack_store::UserRecord;
use std::sync::Arc;
use std::time::Duration;
use tokio::task::JoinHandle;

const REFUSED: &str = "Couldn't set the status.";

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
    let kept = {
        let mut m = ctx.model.lock().unwrap();
        let attempt = m.refused_forms.sending(&FormKey::Status);
        let typed = (!clearing).then(|| {
            let tz = m.self_tz(ctx.tz());
            let (emojis, clock) = (m.emoji.clone(), m.display.clock);
            typed_status(&text, &emoji, clear, pause, at, tz, clock, |n| {
                emojis.resolve(n)
            })
        });
        (attempt, typed)
    };
    // Editing a status may keep its end, however far.
    let kept_end = matches!(clear, ClearAfter::At(end)
        if prev.as_ref().is_some_and(|p| p.status_expiration == Some(end)));
    if let ClearAfter::At(end) = clear
        && !clearing
        && let Err(why) = check_status_end(end, at, kept_end)
    {
        keep(&mut ctx.model.lock().unwrap(), kept);
        ctx.toast(format!("{REFUSED} {why}"), None);
        return None;
    }
    let expiration = match (&prev, clearing) {
        (_, true) => 0,
        (Some(p), _) => expiration_in(clear, p.tz.as_deref(), p.tz_offset, ctx.tz, at),
        (None, _) => expiration_in(clear, None, None, ctx.tz, at),
    };
    let id = ctx.model.lock().unwrap().status_kept.writes.begin();
    let next = prev.as_ref().map(|p| UserRecord {
        status_text: Some(text.clone()),
        status_emoji: Some(emoji.clone()),
        status_expiration: Some(expiration),
        ..p.clone()
    });
    if let Some(n) = &next {
        put(ctx, n.clone());
    }
    if let (Some(prev), Some(next)) = (prev, next) {
        let mut m = ctx.model.lock().unwrap();
        m.status_kept.undo.push((id, prev, next));
    }
    let failed = if clearing {
        "Couldn't clear the status. Try again."
    } else {
        "Couldn't set the status. Try again."
    };
    let ctx = ctx.clone();
    Some(tokio::spawn(async move {
        let r = ctx
            .source
            .users_profile_set_status(&text, &emoji, expiration)
            .await;
        let end = if pause { expiration } else { 0 };
        let wants = r.is_ok().then_some(end);
        let mut m = ctx.model.lock().unwrap();
        m.status_kept.writes.done(id, wants);
        let undo = m.status_kept.answered(id, r.is_err());
        drop(m);
        tokio::spawn(settle_pause(ctx.clone()));
        let Err(e) = r else {
            if !clearing {
                add_recent(&ctx, &text, &emoji, clear, kept_end);
            }
            return true;
        };
        // Put back unless a live event changed the user since.
        if let Some((prev, next)) = undo {
            let unchanged = ctx.model.lock().unwrap().users.get(&next.id) == Some(&next);
            if unchanged {
                put(&ctx, prev);
            }
        }
        keep(&mut ctx.model.lock().unwrap(), kept);
        ctx.write_failed(e, Some(failed));
        false
    }))
}

/// Keeps what the status dialog held, for its next opening.
fn keep(m: &mut Model, (attempt, typed): (u64, Option<FormText>)) {
    if let Some(typed) = typed {
        m.refused_forms.refused(&FormKey::Status, attempt, typed);
    }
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

/// Starts, moves or ends your status's pause as the newest save or clear Slack took asks, once
/// none newer is on its way.
async fn settle_pause<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>) {
    let turn = ctx.model.lock().unwrap().status_kept.turn.clone();
    let _turn = turn.lock().await;
    let ask = {
        let m = ctx.model.lock().unwrap();
        let Some(end) = m.status_kept.writes.due() else {
            return;
        };
        !m.dnd.known && (end > 0 || m.status_kept.pause.is_some())
    };
    if ask {
        dnd::refresh(ctx.clone()).await;
    }
    let (step, end, known) = {
        let mut m = ctx.model.lock().unwrap();
        // A newer save or a pause by hand may have come in between.
        let Some(end) = m.status_kept.writes.take_due() else {
            return;
        };
        (m.pause_step(end, now_secs()), end, m.dnd.known)
    };
    let refused = match step {
        Some(PauseStep::Start) => PAUSE_REFUSED,
        Some(PauseStep::End) => RESUME_REFUSED,
        None => return,
    };
    // Unread, it may be a longer pause from another device: that is never cut short.
    if !known {
        return ctx.toast(refused, None);
    }
    let r = match step {
        Some(PauseStep::Start) => dnd::snooze_for_status(&ctx, end).await,
        _ => dnd::end_snooze_for_status(&ctx).await,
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
/// sidebar again without it, and publishes as the pause of the open DM's person starts or ends
/// (one timer; a change of either sets it anew).
pub(super) async fn watch_expiry<S: Send + Sync + 'static>(ctx: Arc<Ctx<S>>) {
    loop {
        let now = now_secs();
        let (status, pause) = {
            let m = ctx.model.lock().unwrap();
            let pauses = m
                .conversations()
                .filter_map(|c| c.dm_pause.next_change(now));
            (m.users.next_expiry(now), pauses.min())
        };
        let Some(end) = status.into_iter().chain(pause).min() else {
            ctx.status_wake.notified().await;
            continue;
        };
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs((end - now) as u64)) => {
                // The computer may have slept past both.
                if status.is_some_and(|s| s <= end.max(now_secs())) {
                    ctx.model.lock().unwrap().users.expired += 1;
                }
                ctx.publish();
            }
            _ = ctx.status_wake.notified() => {}
        }
    }
}
