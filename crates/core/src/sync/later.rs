//! Saved for later (D7): the saved set after the first sync, the Later view's bodies, the
//! writes (optimistic, put back with a toast on failure) and the rereads.

use super::Command;
use super::reread::{List, Outcome, trigger};
use super::serve::{Ctx, SyncError, user_message};
use super::users::{authors, fetch_users, records};
use super::views::{after, jump_to};
use crate::saved::{Entry, new_entry, now_secs};
use crate::source::SlackSource;
use crate::views::{ViewKind, ViewStatus};
use slack_api::SavedUpdate;
use std::sync::Arc;
use std::time::Duration;

/// Most `saved.list` pages a load reads (50 items each).
const SAVED_PAGES: usize = 10;

/// How long until the next full minute at `now` (unix seconds).
fn until_next_minute(now: i64) -> Duration {
    Duration::from_secs(60 - now.rem_euclid(60) as u64)
}

/// At every full minute, while a side list or a profile shows, or when Do Not Disturb starts
/// or ends, a temporary mute ends or a day begins: publishes again, so due and time labels and
/// the DND badge move on (the list's build key holds the minute). Runs until the core is
/// dropped.
pub(super) async fn minute_ticks<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>) {
    let mut last = now_secs();
    let mut day = None;
    loop {
        tokio::time::sleep(until_next_minute(now_secs())).await;
        let now = now_secs();
        let shown = {
            let m = ctx.model.lock().unwrap();
            let dnd = crate::notify_prefs::dnd_active(&m, now, ctx.tz());
            // A temporary mute that ended since the last tick changes the bell.
            let unmuted = m
                .notify
                .channels
                .values()
                .filter_map(|c| c.temp_mute_until)
                .any(|t| t > last && t <= now);
            // "Until Friday" becomes "Until 15:30" on Friday.
            let today = m.status_key(ctx.tz()).1;
            let new_day = day.replace(today).is_some_and(|d| d != today);
            new_day
                || m.views.side.is_some()
                || m.profile.is_some()
                || dnd != m.dnd_badge_shown
                || unmuted
        };
        last = now;
        if shown {
            ctx.publish();
        }
    }
}

/// The Later commands; others are not sent here.
pub(super) fn handle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, cmd: Command) {
    match cmd {
        Command::SaveMessage { channel, ts } => save(ctx, channel, ts),
        Command::UnsaveMessage { channel, ts } => unsave(ctx, channel, ts),
        Command::SetDue { channel, ts, due } => set_due(ctx, channel, ts, due),
        Command::CompleteSaved { channel, ts } => complete(ctx, channel, ts, true),
        Command::UncompleteSaved { channel, ts } => complete(ctx, channel, ts, false),
        Command::OpenSavedItem { channel, ts } => open_item(ctx, channel, ts),
        _ => {}
    }
}

/// Once per run, after a sync: the saved set, so rows show Saved. Quiet unless Later shows.
pub(super) fn after_sync<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    let shown = {
        let mut m = ctx.model.lock().unwrap();
        if std::mem::replace(&mut m.views.saved.started, true) {
            return;
        }
        m.views.side == Some(ViewKind::Later)
    };
    begin(ctx, !shown);
}

/// The Later view opened: loads the list again; loaded items stay shown meanwhile.
pub(super) fn start<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    {
        let mut m = ctx.model.lock().unwrap();
        let s = &mut m.views.saved;
        s.started = true;
        if matches!(s.state, ViewStatus::Error(_)) {
            s.state = ViewStatus::Loading;
        }
    }
    begin(ctx, false);
    fill_bodies(ctx);
}

/// Starts a list load. `quiet`: a failure changes nothing.
fn begin<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, quiet: bool) {
    let seq = {
        let mut m = ctx.model.lock().unwrap();
        m.views.saved.seq += 1;
        m.views.saved.seq
    };
    tokio::spawn(load(ctx.clone(), seq, quiet));
}

/// Every page of `saved.list` (at most [`SAVED_PAGES`]).
async fn fetch<S: SlackSource>(ctx: &Ctx<S>) -> slack_api::Result<Vec<Entry>> {
    let mut items = Vec::new();
    let mut cursor: Option<String> = None;
    for _ in 0..SAVED_PAGES {
        let page = ctx.source.saved_list(cursor.as_deref()).await?;
        items.extend(page.items.into_iter().filter_map(Entry::from_api));
        cursor = page.next_cursor;
        if cursor.is_none() {
            break;
        }
    }
    Ok(items)
}

/// Another client may have changed the list: Slack's replaces it. A failure keeps the one we
/// have, quietly.
pub(super) async fn reread<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) -> Outcome {
    let started = ctx.rereads.saved.start();
    let seq = ctx.model.lock().unwrap().views.saved.seq;
    let Ok(items) = fetch(ctx).await else {
        return Outcome::Failed;
    };
    {
        let mut m = ctx.model.lock().unwrap();
        let s = &mut m.views.saved;
        if s.seq != seq || !ctx.rereads.saved.claim(started) {
            return Outcome::Crossed;
        }
        // An older load still running is dropped.
        s.seq += 1;
        s.set_all(items);
        s.arrived = true;
        s.state = ViewStatus::Ready;
        s.loaded = true;
        m.views.touch();
    }
    fill_bodies(ctx);
    ctx.publish();
    Outcome::Applied
}

/// Loads the list, once our writes in flight reached Slack. An answer that crossed a later one
/// is stale: dropped, and asked again, at once while no list was taken yet, else by a reread.
async fn load<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, seq: u64, quiet: bool) {
    ctx.rereads.saved.writes_settled().await;
    let started = ctx.rereads.saved.start();
    let r = fetch(&ctx).await.map_err(SyncError::from);
    let (err, again) = {
        let mut m = ctx.model.lock().unwrap();
        let s = &mut m.views.saved;
        if s.seq != seq {
            return;
        }
        let mut again = false;
        let err = match r {
            Ok(_) if !ctx.rereads.saved.claim(started) => {
                again = s.state != ViewStatus::Ready;
                if !again {
                    trigger(&ctx, List::Saved);
                }
                None
            }
            Ok(items) => {
                s.set_all(items);
                s.arrived = true;
                s.state = ViewStatus::Ready;
                None
            }
            Err(_) if quiet => None,
            Err(e) => {
                s.state = ViewStatus::Error(user_message(&e));
                Some(e)
            }
        };
        // A stale answer that asks again is not the end of the load.
        s.loaded |= !again;
        m.views.touch();
        (err, again)
    };
    if again {
        begin(&ctx, quiet);
    }
    fill_bodies(&ctx);
    after(&ctx, err);
}

/// While Later shows: keeps the bodies of its items, copied from loaded messages (so they stay
/// when another conversation opens), else from the cache, else fetched with `messages.list`.
/// A failure leaves the items without.
fn fill_bodies<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    let missing: Vec<(String, String)> = {
        let mut m = ctx.model.lock().unwrap();
        if m.views.side != Some(ViewKind::Later) {
            return;
        }
        let keys: Vec<(String, String)> = m
            .views
            .saved
            .listed()
            .into_iter()
            .map(|e| (e.channel.clone(), e.ts.clone()))
            .filter(|k| !m.views.saved.bodies.contains_key(k))
            .collect();
        let mut missing = Vec::new();
        for (c, t) in keys {
            match m.find(&c, &t).cloned() {
                Some(rec) => drop(m.views.saved.bodies.insert((c, t), rec)),
                None if !m.views.saved.fetching.contains(&(c.clone(), t.clone())) => {
                    missing.push((c, t))
                }
                None => {}
            }
        }
        missing
    };
    if missing.is_empty() {
        return;
    }
    let cached: Vec<_> = {
        let store = ctx.store.lock().unwrap();
        missing
            .iter()
            .filter_map(|(c, t)| store.message(c, t).ok().flatten())
            .collect()
    };
    let mut ids: Vec<(String, Vec<String>)> = Vec::new();
    {
        let mut m = ctx.model.lock().unwrap();
        let s = &mut m.views.saved;
        for rec in cached {
            s.bodies.insert((rec.channel.clone(), rec.ts.clone()), rec);
        }
        for (c, t) in missing {
            if s.bodies.contains_key(&(c.clone(), t.clone())) {
                continue;
            }
            s.fetching.insert((c.clone(), t.clone()));
            match ids.iter_mut().find(|(id, _)| *id == c) {
                Some((_, list)) => list.push(t),
                None => ids.push((c, vec![t])),
            }
        }
        m.views.touch();
    }
    if ids.is_empty() {
        return ctx.publish();
    }
    tokio::spawn(fetch_bodies(ctx.clone(), ids));
}

async fn fetch_bodies<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, ids: Vec<(String, Vec<String>)>) {
    let r = async {
        let found = ctx.source.messages_list(&ids).await?;
        let recs: Vec<_> = found
            .into_iter()
            .flat_map(|(channel, msgs)| records(&channel, msgs))
            .collect();
        let missing = ctx.known_users(authors(&recs))?;
        let fetched = fetch_users(&ctx.source, missing).await?;
        ctx.add_users(fetched)?;
        Ok::<_, SyncError>(recs)
    }
    .await;
    let err = {
        let mut m = ctx.model.lock().unwrap();
        let s = &mut m.views.saved;
        for (c, list) in &ids {
            for t in list {
                s.fetching.remove(&(c.clone(), t.clone()));
            }
        }
        let err = match r {
            Ok(recs) => {
                for rec in recs {
                    s.bodies.insert((rec.channel.clone(), rec.ts.clone()), rec);
                }
                None
            }
            Err(e) => Some(e),
        };
        m.views.touch();
        err
    };
    after(&ctx, err);
}

/// Sets `channel`/`ts` to `entry` at once (keeping a loaded body for Later); returns the
/// entry before.
fn put<S: SlackSource + 'static>(
    ctx: &Ctx<S>,
    channel: &str,
    ts: &str,
    entry: Option<Entry>,
) -> Option<Entry> {
    let mut m = ctx.model.lock().unwrap();
    if let Some(rec) = m.find(channel, ts).cloned() {
        m.views
            .saved
            .bodies
            .insert((rec.channel.clone(), rec.ts.clone()), rec);
    }
    let before = m.views.saved.set(channel, ts, entry);
    // The write starts only after this lock.
    ctx.rereads.saved.changed();
    m.views.touch();
    before
}

/// Runs `call` for the write that set the item to `after`; a failure shows `text` and puts
/// `before` back, unless a later write changed the item since.
fn send<S, F>(
    ctx: &Arc<Ctx<S>>,
    channel: String,
    ts: String,
    (before, after): (Option<Entry>, Option<Entry>),
    text: &'static str,
    call: F,
) where
    S: SlackSource + 'static,
    F: Future<Output = slack_api::Result<()>> + Send + 'static,
{
    let ctx = ctx.clone();
    let write = ctx.rereads.saved.write();
    tokio::spawn(async move {
        let _write = write;
        let Err(e) = call.await else { return };
        {
            let mut m = ctx.model.lock().unwrap();
            if m.views.saved.entry(&channel, &ts) == after.as_ref() {
                m.views.saved.set(&channel, &ts, before);
                m.views.touch();
            }
        }
        ctx.write_failed(e, Some(text));
        fill_bodies(&ctx);
    });
}

/// [`Command::SaveMessage`]; a completed item opens again.
fn save<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, channel: String, ts: String) {
    let prev = ctx
        .model
        .lock()
        .unwrap()
        .views
        .saved
        .entry(&channel, &ts)
        .cloned();
    match prev {
        Some(e) if e.completed.is_none() => return,
        Some(_) => return complete(ctx, channel, ts, false),
        None => {}
    }
    let after = Some(new_entry(&channel, &ts, now_secs(), None));
    put(ctx, &channel, &ts, after.clone());
    ctx.toast("Saved for later", None);
    let source = ctx.clone();
    let (c, t) = (channel.clone(), ts.clone());
    let call = async move { source.source.saved_add(&c, &t, None).await.map(drop) };
    let text = "Could not save the message.";
    send(ctx, channel, ts, (None, after), text, call);
}

/// [`Command::UnsaveMessage`].
fn unsave<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, channel: String, ts: String) {
    if ctx
        .model
        .lock()
        .unwrap()
        .views
        .saved
        .entry(&channel, &ts)
        .is_none()
    {
        return;
    }
    let before = put(ctx, &channel, &ts, None);
    ctx.publish();
    let source = ctx.clone();
    let (c, t) = (channel.clone(), ts.clone());
    let call = async move { source.source.saved_delete(&c, &t).await };
    let text = "Could not remove the saved item.";
    send(ctx, channel, ts, (before, None), text, call);
}

/// [`Command::SetDue`]: an unsaved message is saved with it.
fn set_due<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: String,
    ts: String,
    due: Option<i64>,
) {
    let prev = ctx
        .model
        .lock()
        .unwrap()
        .views
        .saved
        .entry(&channel, &ts)
        .cloned();
    let source = ctx.clone();
    let (c, t) = (channel.clone(), ts.clone());
    let text = "Could not set the reminder.";
    match prev {
        Some(e) if e.due == due => {}
        Some(mut e) => {
            let before = Some(e.clone());
            e.due = due;
            let after = Some(e);
            put(ctx, &channel, &ts, after.clone());
            ctx.publish();
            let call = async move {
                source
                    .source
                    .saved_update(&c, &t, SavedUpdate::Due(due))
                    .await
            };
            send(ctx, channel, ts, (before, after), text, call);
        }
        None => {
            let after = Some(new_entry(&channel, &ts, now_secs(), due));
            put(ctx, &channel, &ts, after.clone());
            ctx.publish();
            let call = async move { source.source.saved_add(&c, &t, due).await.map(drop) };
            send(ctx, channel, ts, (None, after), text, call);
        }
    }
}

/// [`Command::CompleteSaved`] (`done`) and [`Command::UncompleteSaved`].
fn complete<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, channel: String, ts: String, done: bool) {
    let prev = ctx
        .model
        .lock()
        .unwrap()
        .views
        .saved
        .entry(&channel, &ts)
        .cloned();
    let Some(mut e) = prev.filter(|e| e.completed.is_some() != done) else {
        return;
    };
    let before = Some(e.clone());
    e.completed = done.then(now_secs);
    let after = Some(e);
    put(ctx, &channel, &ts, after.clone());
    let undo = Command::UncompleteSaved {
        channel: channel.clone(),
        ts: ts.clone(),
    };
    if done {
        ctx.toast("Marked as complete", Some(undo));
    } else {
        // The undo was used: its toast goes.
        let mut m = ctx.model.lock().unwrap();
        if m.toast.current.as_ref().and_then(|t| t.undo.as_ref()) == Some(&undo) {
            m.toast.current = None;
        }
        drop(m);
        ctx.publish();
    }
    fill_bodies(ctx);
    let source = ctx.clone();
    let (c, t) = (channel.clone(), ts.clone());
    let (update, text) = match done {
        true => (SavedUpdate::Complete, "Could not complete the item."),
        false => (SavedUpdate::Uncomplete, "Could not reopen the item."),
    };
    let call = async move { source.source.saved_update(&c, &t, update).await };
    send(ctx, channel, ts, (before, after), text, call);
}

/// [`Command::OpenSavedItem`]: jumps to the message, in its thread for a reply.
fn open_item<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, channel: String, ts: String) {
    let thread_ts = {
        let m = ctx.model.lock().unwrap();
        m.saved_body(&channel, &ts)
            .and_then(|r| r.thread_ts.clone())
    };
    jump_to(ctx, channel, ts, thread_ts);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_minute_tick_waits_for_the_next_full_minute() {
        assert_eq!(until_next_minute(120), Duration::from_secs(60));
        assert_eq!(until_next_minute(125), Duration::from_secs(55));
        assert_eq!(until_next_minute(179), Duration::from_secs(1));
    }
}
