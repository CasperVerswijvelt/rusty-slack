//! Do Not Disturb (T10b): `dnd.info` once per sync and connection, the pause and resume calls and the
//! schedule write (D9). Each change shows at once and is put back when Slack refuses.

use super::Command;
use super::serve::Ctx;
use crate::notify_prefs::{DndSchedule, snooze_minutes};
use crate::source::SlackSource;
use std::future::Future;
use std::sync::Arc;

pub(super) const PAUSE_REFUSED: &str = "Couldn't pause notifications. Try again.";
pub(super) const RESUME_REFUSED: &str = "Couldn't resume notifications. Try again.";
const SCHEDULE_REFUSED: &str = "Couldn't change your notification schedule. Try again.";

pub(super) fn handle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, cmd: Command) {
    match cmd {
        Command::Snooze { pause } => {
            let until = {
                let m = ctx.model.lock().unwrap();
                pause.resolve(
                    crate::saved::now_secs(),
                    m.self_tz(ctx.tz()),
                    m.dnd.schedule.as_ref(),
                )
            };
            let Some(until) = until else { return };
            let call = snooze(ctx, until);
            let ctx = ctx.clone();
            tokio::spawn(async move {
                if let Err(e) = call.await {
                    ctx.write_failed(e, Some(PAUSE_REFUSED));
                }
            });
        }
        Command::EndSnooze => {
            let call = end_snooze(ctx);
            let ctx = ctx.clone();
            tokio::spawn(async move {
                if let Err(e) = call.await {
                    ctx.write_failed(e, Some(RESUME_REFUSED));
                }
            });
        }
        Command::SetSchedule(schedule) => set_schedule(ctx, schedule),
        _ => {}
    }
}

/// Reads `dnd.info`; a failure keeps the state held.
pub(crate) async fn refresh<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>) {
    let changed = loop {
        let (generation, link, events) = {
            let m = ctx.model.lock().unwrap();
            (m.snooze_gen, m.link_gen, m.dnd_events)
        };
        let Ok(info) = ctx.source.dnd_info().await else {
            return;
        };
        let mut m = ctx.model.lock().unwrap();
        // The answer may be from before the connection broke: ask again.
        if m.link_gen != link {
            continue;
        }
        // An event since is newer and whole. Ask again only when a refused pause lost it.
        if m.dnd_events != events {
            if m.dnd.known {
                return;
            }
            continue;
        }
        let before = m.dnd.clone();
        m.dnd.take_info(&info);
        // A pause or resume since is newer than this answer.
        if m.snooze_gen != generation {
            restore_snooze(&mut m.dnd, &before);
            m.dnd.known = before.known;
        }
        break m.dnd != before;
    };
    if changed {
        ctx.publish();
    }
}

/// Pauses until `until` (unix seconds): shown at once, then `dnd.setSnooze` for the minutes
/// rounded up; its answer sets the end, a refusal puts the old state back. An answer that a
/// later pause or resume overtook changes nothing. The caller shows the error. The pause is
/// yours by hand: no longer your status's.
pub(super) fn snooze<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    until: i64,
) -> impl Future<Output = slack_api::Result<()>> + use<S> {
    ctx.model.lock().unwrap().status_kept.writes.overrule();
    pause(ctx, until, false)
}

/// [`snooze`] for your status, which owns the pause until something else changes it.
pub(super) fn snooze_for_status<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    until: i64,
) -> impl Future<Output = slack_api::Result<()>> + use<S> {
    pause(ctx, until, true)
}

fn pause<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    until: i64,
    for_status: bool,
) -> impl Future<Output = slack_api::Result<()>> + use<S> {
    let now = crate::saved::now_secs();
    let (before, owner, generation) = {
        let mut m = ctx.model.lock().unwrap();
        m.snooze_gen += 1;
        let before = m.dnd.clone();
        m.dnd.snooze_until = Some(until);
        m.dnd.snooze_indefinite = false;
        let owner = std::mem::replace(&mut m.status_kept.pause, for_status.then_some(until));
        (before, owner, m.snooze_gen)
    };
    store_owner(ctx);
    ctx.publish();
    let ctx = ctx.clone();
    async move {
        let r = ctx.source.dnd_set_snooze(snooze_minutes(now, until)).await;
        {
            let mut m = ctx.model.lock().unwrap();
            match &r {
                _ if m.snooze_gen != generation => {}
                // An answer without the snooze keeps what is shown.
                Ok(info) if info.snooze_enabled => {
                    m.dnd.take_snooze(info);
                    m.dnd.known = true;
                    if for_status {
                        m.status_kept.pause = m.dnd.snooze_until;
                    }
                }
                Ok(_) => {}
                Err(_) => {
                    restore_snooze(&mut m.dnd, &before);
                    // A `dnd.info` answered meanwhile is lost with that.
                    m.dnd.known = false;
                    m.status_kept.pause = owner;
                }
            }
        }
        store_owner(&ctx);
        ctx.publish();
        r.map(drop)
    }
}

/// Resumes notifications: the snooze ends at once, `dnd.endSnooze` follows; a refusal puts
/// it back unless a later pause or resume overtook it. The caller shows the error.
pub(super) fn end_snooze<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
) -> impl Future<Output = slack_api::Result<()>> + use<S> {
    ctx.model.lock().unwrap().status_kept.writes.overrule();
    end_snooze_for_status(ctx)
}

/// [`end_snooze`] for your status, whose pause it is.
pub(super) fn end_snooze_for_status<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
) -> impl Future<Output = slack_api::Result<()>> + use<S> {
    let (before, owner, generation) = {
        let mut m = ctx.model.lock().unwrap();
        m.snooze_gen += 1;
        let before = m.dnd.clone();
        m.dnd.snooze_until = None;
        m.dnd.snooze_indefinite = false;
        (before, m.status_kept.pause.take(), m.snooze_gen)
    };
    store_owner(ctx);
    ctx.publish();
    let ctx = ctx.clone();
    async move {
        let r = ctx.source.dnd_end_snooze().await;
        if r.is_ok() {
            let mut m = ctx.model.lock().unwrap();
            if m.snooze_gen == generation {
                m.dnd.known = true;
            }
        } else {
            {
                let mut m = ctx.model.lock().unwrap();
                if m.snooze_gen == generation {
                    restore_snooze(&mut m.dnd, &before);
                    // A `dnd.info` answered meanwhile is lost with that.
                    m.dnd.known = false;
                    m.status_kept.pause = owner;
                }
            }
            store_owner(&ctx);
            ctx.publish();
        }
        r
    }
}

/// Keeps whether the pause is your status's for the next start; losing it only leaves a pause on.
fn store_owner<S>(ctx: &Ctx<S>) {
    let owner = ctx.model.lock().unwrap().status_kept.pause;
    let _ = ctx.store.lock().unwrap().put_status_pause(owner);
}

fn restore_snooze(d: &mut crate::notify_prefs::DndState, before: &crate::notify_prefs::DndState) {
    d.snooze_until = before.snooze_until;
    d.snooze_indefinite = before.snooze_indefinite;
}

/// Writes the schedule with `users.prefs.set` (the multi form): shown at once, put back with a
/// toast on a refusal; a success reads the prefs and `dnd.info` again (D9).
fn set_schedule<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, schedule: DndSchedule) {
    let prefs = schedule.to_prefs();
    let before = {
        let mut m = ctx.model.lock().unwrap();
        m.notify_gen += 1;
        m.dnd.schedule.replace(schedule)
    };
    ctx.publish();
    let ctx = ctx.clone();
    tokio::spawn(async move {
        match ctx.source.prefs_set_many(&prefs).await {
            Ok(()) => {
                super::notify::reread(ctx.clone()).await;
                refresh(ctx).await;
            }
            Err(e) => {
                {
                    let mut m = ctx.model.lock().unwrap();
                    m.notify_gen += 1;
                    m.dnd.schedule = before;
                }
                ctx.write_failed(e, Some(SCHEDULE_REFUSED));
            }
        }
    });
}
