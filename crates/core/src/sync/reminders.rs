//! The timer behind the reminders of saved messages: when one falls due the badge counts it and
//! a notification goes out, once per item and time ([`crate::reminders`]).

use super::later;
use super::reread::Outcome;
use super::serve::Ctx;
use crate::saved::{Entry, now_secs};
use crate::source::SlackSource;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

/// Where the reminders told are kept between runs.
const PREF: &str = "reminders_told";
/// The longest sleep: timers stand still while the machine sleeps, the wall clock does not.
const LOOK_EVERY: i64 = 60;
/// A list read this recently knows what other clients did.
const FRESH: Duration = Duration::from_secs(10);
/// The most to wait for Slack before notifying with what is known.
const PATIENCE: Duration = Duration::from_secs(10);
/// How often to look whether Slack said what is paused, a second apart.
const PAUSE_LOOKS: usize = 5;

/// Waits for the next due time, over and over, until the session ends.
pub(super) async fn watch<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>) {
    let kept = ctx.store.lock().unwrap().pref(PREF).ok().flatten();
    ctx.model.lock().unwrap().reminders = crate::reminders::Told::load(kept.as_deref(), now_secs());
    let mut stop = ctx.stop.subscribe();
    loop {
        tokio::select! {
            biased;
            _ = stop.wait_for(|s| *s) => return,
            _ = look(&ctx) => {}
        }
        let wait = {
            let (m, now) = (ctx.model.lock().unwrap(), now_secs());
            let ahead = m.views.saved.reminders().map(|(d, _)| d - now);
            ahead.filter(|s| *s > 0).min().unwrap_or(LOOK_EVERY)
        };
        let wait = Duration::from_secs(wait.min(LOOK_EVERY) as u64);
        tokio::select! {
            biased;
            _ = stop.wait_for(|s| *s) => return,
            _ = ctx.reminders_wake.notified() => {}
            _ = tokio::time::sleep(wait) => {}
        }
    }
}

/// The saved items changed: takes back the notifications of those completed, removed or given
/// another time, and looks at the due times again.
pub(super) fn changed<S>(ctx: &Ctx<S>) {
    {
        let m = ctx.model.lock().unwrap();
        // Before Slack's list came, a missing item says nothing.
        if m.views.saved.known() {
            ctx.withdraw(|n| n.reminders(|c, t, due| m.views.saved.due_at(c, t, due)));
        }
    }
    ctx.reminders_wake.notify_one();
}

async fn look<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    let waiting = {
        let (mut m, now) = (ctx.model.lock().unwrap(), now_secs());
        let saved = &m.views.saved;
        let shown = ctx.shared.view.lock().unwrap().later_due;
        let moved = saved.due_count(now) != shown;
        let known = saved.known();
        let waiting = known && !m.reminders.waiting(saved, now).is_empty();
        if known && !waiting {
            m.reminders.pass(now);
        }
        drop(m);
        if moved {
            ctx.publish();
        }
        waiting
    };
    if waiting {
        ask_slack(ctx).await;
        let due = ctx
            .model
            .lock()
            .unwrap()
            .take_reminders(now_secs(), ctx.tz());
        // Before they go out: a crash in between must not tell them twice.
        save(ctx);
        if !due.is_empty() {
            tell(ctx, due).await;
        }
    }
    save(ctx);
}

fn save<S>(ctx: &Ctx<S>) {
    let told = ctx.model.lock().unwrap().reminders.take_unsaved();
    if let Some(told) = told {
        // A cache that cannot be written may tell one again after a restart.
        let _ = ctx.store.lock().unwrap().set_pref(PREF, &told);
    }
}

/// Another client may have completed or moved an item a moment ago, or while this machine slept,
/// or paused notifications: asks first.
async fn ask_slack<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    let read = async {
        ctx.rereads.saved.writes_settled().await;
        for _ in 0..3 {
            let at = ctx.model.lock().unwrap().views.saved.read_at;
            if at.is_some_and(|at| at.elapsed() < FRESH)
                || later::reread(ctx).await != Outcome::Crossed
            {
                return;
            }
        }
    };
    let _ = tokio::time::timeout(PATIENCE, read).await;
    for _ in 0..PAUSE_LOOKS {
        if ctx.model.lock().unwrap().dnd.known {
            return;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

/// One notification for each of `due`, those posted together with one sound as any others.
async fn tell<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, due: Vec<Entry>) {
    let mut bodies = HashMap::new();
    let mut missing: Vec<(String, Vec<String>)> = Vec::new();
    {
        let m = ctx.model.lock().unwrap();
        let store = ctx.store.lock().unwrap();
        for e in &due {
            let known = m.saved_body(&e.channel, &e.ts).cloned();
            match known.or_else(|| store.message(&e.channel, &e.ts).ok().flatten()) {
                Some(rec) => drop(bodies.insert((e.channel.clone(), e.ts.clone()), rec)),
                None => match missing.iter_mut().find(|(c, _)| *c == e.channel) {
                    Some((_, list)) => list.push(e.ts.clone()),
                    None => missing.push((e.channel.clone(), vec![e.ts.clone()])),
                },
            }
        }
    }
    let known: Vec<_> = bodies.values().cloned().collect();
    let ask = async {
        // Without the names the notification says "Someone".
        let _ = later::know_authors(ctx, &known).await;
        match missing.is_empty() {
            true => Ok(Vec::new()),
            false => later::fetch_records(ctx, &missing).await,
        }
    };
    let answer = tokio::time::timeout(PATIENCE, ask).await;
    let answered = matches!(answer, Ok(Ok(_)));
    for rec in answer.ok().and_then(Result::ok).unwrap_or_default() {
        bodies.insert((rec.channel.clone(), rec.ts.clone()), rec);
    }
    let notes: Vec<_> = {
        let m = ctx.model.lock().unwrap();
        let open = |e: &&Entry| {
            e.due
                .is_some_and(|d| m.views.saved.due_at(&e.channel, &e.ts, d))
        };
        due.iter()
            .filter(open)
            .map(|e| {
                let body = bodies.get(&(e.channel.clone(), e.ts.clone()));
                m.reminder_note(e, body, body.is_none() && answered)
            })
            .collect()
    };
    for n in notes {
        ctx.notify(n);
    }
}
