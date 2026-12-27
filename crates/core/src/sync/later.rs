//! Saved for later (D7): the saved set after the first sync, the Later view's bodies, the
//! writes (optimistic, put back with a toast on failure) and the rereads.

use super::Command;
use super::reminders;
use super::reread::{List, Outcome, trigger};
use super::serve::{Ctx, SyncError, user_message};
use super::users::{authors, fetch_users, records};
use super::views::{after, jump_to};
use crate::saved::{Entry, Placed, Saved, new_entry, now_secs};
use crate::source::SlackSource;
use crate::views::{LaterTab, ViewKind, ViewStatus};
use slack_api::{SavedFilter, SavedUpdate};
use slack_store::MessageRecord;
use std::sync::Arc;
use std::time::Duration;

/// Every tab, in the order a reread asks for them.
const TABS: [LaterTab; 3] = [
    LaterTab::InProgress,
    LaterTab::Completed,
    LaterTab::Archived,
];

/// What a read of `tab` asks `saved.list` for, and the most pages it reads (50 items each).
fn asks(tab: LaterTab) -> (SavedFilter, usize) {
    match tab {
        LaterTab::InProgress => (SavedFilter::Saved, 10),
        LaterTab::Completed => (SavedFilter::Completed, 2),
        LaterTab::Archived => (SavedFilter::Archived, 2),
    }
}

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
                || m.views.shown.is_some_and(ViewKind::is_drafts)
                || m.profile.is_some()
                || m.full_profile.open.is_some()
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
        m.views.side == Some(ViewKind::Later(LaterTab::InProgress))
    };
    begin(ctx, LaterTab::InProgress, !shown);
}

/// Later opened on `tab`: loads its list again; loaded items stay shown meanwhile.
pub(super) fn start<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, tab: LaterTab) {
    {
        let mut m = ctx.model.lock().unwrap();
        m.views.saved.started |= tab == LaterTab::InProgress;
        let load = m.views.saved.tab_mut(tab);
        if matches!(load.state, ViewStatus::Error(_)) {
            load.state = ViewStatus::Loading;
        }
    }
    begin(ctx, tab, false);
    fill_bodies(ctx);
}

/// Starts a load of `tab`. `quiet`: a failure changes nothing.
fn begin<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, tab: LaterTab, quiet: bool) {
    let seq = {
        let mut m = ctx.model.lock().unwrap();
        let load = m.views.saved.tab_mut(tab);
        load.seq += 1;
        load.seq
    };
    tokio::spawn(load(ctx.clone(), tab, seq, quiet));
}

/// The items Slack has for a tab, and whether there are more than were read.
type Items = (Vec<Entry>, bool);

/// The pages of `tab`, at most as many as [`asks`] says.
async fn fetch<S: SlackSource>(ctx: &Ctx<S>, tab: LaterTab) -> slack_api::Result<Items> {
    let (filter, pages) = asks(tab);
    let mut items = Vec::new();
    let mut cursor: Option<String> = None;
    for _ in 0..pages {
        let page = ctx.source.saved_list(filter, cursor.as_deref()).await?;
        items.extend(page.items.into_iter().filter_map(Entry::from_api));
        cursor = page.next_cursor;
        if cursor.is_none() {
            break;
        }
    }
    // Only the two new tabs say so.
    let more = cursor.is_some() && tab != LaterTab::InProgress;
    Ok((items, more))
}

/// Takes Slack's list of `tab`. A read of it still running is dropped.
fn apply(saved: &mut Saved, tab: LaterTab, (items, more): Items) {
    saved.set_all(tab, items, more);
    if tab == LaterTab::InProgress {
        saved.read_at = Some(tokio::time::Instant::now());
    }
    let load = saved.tab_mut(tab);
    load.seq += 1;
    load.arrived = true;
    load.loaded = true;
    load.state = ViewStatus::Ready;
}

/// Another client may have changed the lists: Slack's replace the loaded ones, all at once, so
/// an item that moved is in one tab. A tab that fails keeps the list we have, quietly.
pub(super) async fn reread<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) -> Outcome {
    let started = ctx.rereads.saved.start();
    let tabs: Vec<(LaterTab, u64)> = {
        let m = ctx.model.lock().unwrap();
        let saved = &m.views.saved;
        TABS.into_iter()
            .filter(|t| *t == LaterTab::InProgress || saved.tab(*t).arrived)
            .map(|t| (t, saved.tab(t).seq))
            .collect()
    };
    let mut lists = Vec::new();
    for (tab, _) in &tabs {
        if let Ok(items) = fetch(ctx, *tab).await {
            lists.push((*tab, items));
        }
    }
    if lists.is_empty() {
        return Outcome::Failed;
    }
    {
        let mut m = ctx.model.lock().unwrap();
        let s = &mut m.views.saved;
        let newer = tabs.iter().any(|(t, seq)| s.tab(*t).seq != *seq);
        if newer || !ctx.rereads.saved.unchanged(started) {
            return Outcome::Crossed;
        }
        for (tab, items) in lists {
            apply(s, tab, items);
        }
        m.views.touch();
    }
    reminders::changed(ctx);
    fill_bodies(ctx);
    ctx.publish();
    Outcome::Applied
}

/// Loads `tab`, once our writes in flight reached Slack. An answer that crossed a later one
/// is stale: dropped, and asked again, at once while no list was taken yet, else by a reread.
async fn load<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, tab: LaterTab, seq: u64, quiet: bool) {
    ctx.rereads.saved.writes_settled().await;
    let started = ctx.rereads.saved.start();
    let r = fetch(&ctx, tab).await.map_err(SyncError::from);
    let (err, again) = {
        let mut m = ctx.model.lock().unwrap();
        let s = &mut m.views.saved;
        if s.tab(tab).seq != seq {
            return;
        }
        let mut again = false;
        let err = match r {
            Ok(_) if !ctx.rereads.saved.unchanged(started) => {
                again = s.tab(tab).state != ViewStatus::Ready;
                if !again {
                    trigger(&ctx, List::Saved);
                }
                None
            }
            Ok(items) => {
                apply(s, tab, items);
                None
            }
            Err(_) if quiet => None,
            Err(e) => {
                s.tab_mut(tab).state = ViewStatus::Error(user_message(&e));
                Some(e)
            }
        };
        // A stale answer that asks again is not the end of the load.
        s.tab_mut(tab).loaded |= !again;
        m.views.touch();
        (err, again)
    };
    if again {
        begin(&ctx, tab, quiet);
    }
    reminders::changed(&ctx);
    fill_bodies(&ctx);
    after(&ctx, err);
}

/// While Later shows: keeps the bodies of its tab's items, copied from loaded messages (so they stay
/// when another conversation opens), else from the cache, else fetched with `messages.list`.
/// A failure leaves the items without.
fn fill_bodies<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    let missing: Vec<(String, String)> = {
        let mut m = ctx.model.lock().unwrap();
        let Some(ViewKind::Later(tab)) = m.views.side else {
            return;
        };
        let keys: Vec<(String, String)> = m
            .views
            .saved
            .listed(tab)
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

/// Loads the authors of `recs` not known yet.
pub(super) async fn know_authors<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    recs: &[MessageRecord],
) -> Result<(), SyncError> {
    let missing = ctx.known_users(authors(recs))?;
    let fetched = fetch_users(&ctx.source, missing).await?;
    ctx.add_users(fetched)
}

/// The messages `ids` from Slack, with their authors known. One that is gone is left out.
pub(super) async fn fetch_records<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    ids: &[(String, Vec<String>)],
) -> Result<Vec<MessageRecord>, SyncError> {
    let found = ctx.source.messages_list(ids).await?;
    let recs: Vec<_> = found
        .into_iter()
        .flat_map(|(channel, msgs)| records(&channel, msgs))
        .collect();
    know_authors(ctx, &recs).await?;
    Ok(recs)
}

async fn fetch_bodies<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, ids: Vec<(String, Vec<String>)>) {
    let r = fetch_records(&ctx, &ids).await;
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

/// Moves `channel`/`ts` to where `entry` belongs at once (keeping a loaded body for Later);
/// returns where it was and is.
fn put<S: SlackSource + 'static>(
    ctx: &Ctx<S>,
    channel: &str,
    ts: &str,
    entry: Option<Entry>,
) -> (Placed, Placed) {
    let mut m = ctx.model.lock().unwrap();
    if let Some(rec) = m.find(channel, ts).cloned() {
        m.views
            .saved
            .bodies
            .insert((rec.channel.clone(), rec.ts.clone()), rec);
    }
    let before = m.views.saved.place(channel, ts, entry);
    let after = m.views.saved.placed(channel, ts);
    // The write starts only after this lock.
    ctx.rereads.saved.changed();
    m.views.touch();
    drop(m);
    reminders::changed(ctx);
    (before, after)
}

/// Runs `call` for the write that moved the item from `before` to `after`; a failure shows
/// `text` and puts it back, unless a later write changed the item since.
fn send<S, F>(
    ctx: &Arc<Ctx<S>>,
    channel: String,
    ts: String,
    (before, after): (Placed, Placed),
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
            if m.views.saved.placed(&channel, &ts) == after {
                m.views.saved.restore(&channel, &ts, before);
                m.views.touch();
            }
        }
        reminders::changed(&ctx);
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
    let new = new_entry(&channel, &ts, now_secs(), None);
    let moved = put(ctx, &channel, &ts, Some(new));
    ctx.toast("Saved for later", None);
    let source = ctx.clone();
    let (c, t) = (channel.clone(), ts.clone());
    let call = async move { source.source.saved_add(&c, &t, None).await.map(drop) };
    let text = "Couldn't save the message. Try again.";
    send(ctx, channel, ts, moved, text, call);
}

/// [`Command::UnsaveMessage`], of any tab.
fn unsave<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, channel: String, ts: String) {
    if ctx.model.lock().unwrap().views.saved.placed(&channel, &ts) == Placed::default() {
        return;
    }
    let moved = put(ctx, &channel, &ts, None);
    ctx.publish();
    let source = ctx.clone();
    let (c, t) = (channel.clone(), ts.clone());
    let call = async move { source.source.saved_delete(&c, &t).await };
    let text = "Couldn't remove the saved item. Try again.";
    send(ctx, channel, ts, moved, text, call);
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
    let text = "Couldn't set the reminder. Try again.";
    match prev {
        Some(e) if e.due == due => {}
        Some(mut e) => {
            e.due = due;
            let moved = put(ctx, &channel, &ts, Some(e));
            ctx.publish();
            let call = async move {
                source
                    .source
                    .saved_update(&c, &t, SavedUpdate::Due(due))
                    .await
            };
            send(ctx, channel, ts, moved, text, call);
        }
        None => {
            let new = new_entry(&channel, &ts, now_secs(), due);
            let moved = put(ctx, &channel, &ts, Some(new));
            ctx.publish();
            let call = async move { source.source.saved_add(&c, &t, due).await.map(drop) };
            send(ctx, channel, ts, moved, text, call);
        }
    }
}

/// [`Command::CompleteSaved`] (`done`) and [`Command::UncompleteSaved`].
fn complete<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, channel: String, ts: String, done: bool) {
    let prev = {
        let m = ctx.model.lock().unwrap();
        let saved = &m.views.saved;
        match done {
            true => saved.entry(&channel, &ts),
            false => saved.completed_entry(&channel, &ts),
        }
        .cloned()
    };
    let Some(mut e) = prev.filter(|e| e.completed.is_some() != done) else {
        return;
    };
    e.completed = done.then(now_secs);
    let moved = put(ctx, &channel, &ts, Some(e));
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
        true => (
            SavedUpdate::Complete,
            "Couldn't complete the item. Try again.",
        ),
        false => (
            SavedUpdate::Uncomplete,
            "Couldn't reopen the item. Try again.",
        ),
    };
    let call = async move { source.source.saved_update(&c, &t, update).await };
    send(ctx, channel, ts, moved, text, call);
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
