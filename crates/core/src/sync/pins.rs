//! Pins (D13): `pins.list` with a channel's open and when the popover opens, pin and unpin
//! written at once and put back with a toast when Slack refuses, and live `pin_*` events.

use super::Command;
use super::in_turn::{Change, change, or_already};
use super::serve::{Ctx, SyncError};
use super::users::{authors, records};
use crate::in_turn::{InTurn, PinOf};
use crate::model::Model;
use crate::pins::{Pin, PinItem, set_pinned};
use crate::saved::now_secs;
use crate::source::SlackSource;
use slack_store::ConversationKind;
use std::sync::Arc;

/// How often a list answer that crossed a change is asked for again.
const ATTEMPTS: usize = 3;

pub(super) fn handle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, cmd: Command) {
    match cmd {
        Command::TogglePin { channel, ts } => toggle(ctx, channel, ts),
        Command::LoadPins { channel } => {
            if !ctx.has_conversation(&channel) {
                return;
            }
            ctx.model.lock().unwrap().pins.show(&channel);
            ctx.publish();
            tokio::spawn(load(ctx.clone(), channel, false));
        }
        _ => {}
    }
}

/// A channel opened: its pins load once per run.
pub(super) fn on_open<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, channel: &str) {
    if ctx.model.lock().unwrap().pins.request(channel) {
        ctx.spawn_pending(load(ctx.clone(), channel.to_string(), true));
    }
}

async fn fetch<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: &str,
) -> Result<Vec<PinItem>, SyncError> {
    let pinned = ctx.source.pins_list(channel).await?;
    let items: Vec<PinItem> = pinned
        .into_iter()
        .filter_map(|p| {
            let rec = records(channel, vec![p.message]).pop()?;
            Some(PinItem {
                ts: rec.ts.clone(),
                created_by: p.created_by,
                created: p.created.unwrap_or(0),
                rec: Some(rec),
            })
        })
        .collect();
    let recs: Vec<_> = items.iter().filter_map(|i| i.rec.clone()).collect();
    let mut ids = authors(&recs);
    ids.extend(items.iter().filter_map(|i| i.created_by.clone()));
    ctx.know_users(ids).await?;
    Ok(items)
}

/// Loads the list. `on_open`: a failure lets the next open ask again.
async fn load<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, channel: String, on_open: bool) {
    for _ in 0..ATTEMPTS {
        let changes = ctx.model.lock().unwrap().pins.changes(&channel);
        let r = fetch(&ctx, &channel).await;
        let mut m = ctx.model.lock().unwrap();
        match r {
            Ok(items) => {
                if !m.pins.finish(&channel, changes, items) {
                    continue;
                }
            }
            Err(e) => {
                m.pins.fail(&channel);
                if on_open {
                    m.pins.unrequest(&channel);
                }
                drop(m);
                return match e {
                    SyncError::Api(slack_api::Error::InvalidAuth) => ctx.fail(e),
                    _ => ctx.publish(),
                };
            }
        }
        drop(m);
        return ctx.publish();
    }
    // Every answer crossed a change: failed, not Loading for good.
    {
        let mut m = ctx.model.lock().unwrap();
        m.pins.fail(&channel);
        if on_open {
            m.pins.unrequest(&channel);
        }
    }
    ctx.publish();
}

/// `#name` for a channel, else "this conversation".
fn place(convs: &[slack_store::ConversationRecord], channel: &str) -> String {
    match convs.iter().find(|c| c.id == channel) {
        Some(c) if c.kind == ConversationKind::Channel => format!("#{}", c.name),
        _ => "this conversation".into(),
    }
}

impl<S: SlackSource + 'static> Change<S> for PinOf {
    type Value = Pin;

    fn turns(m: &mut Model) -> &mut InTurn<Self, Pin> {
        &mut m.turns.pins
    }

    fn now(&self, m: &Model) -> Option<Pin> {
        let row = m.find(&self.channel, &self.ts)?;
        Some(Pin {
            pinned: row.pinned_to.contains(&self.channel),
            item: m.pins.get(&self.channel, &self.ts).cloned(),
        })
    }

    fn show(&self, _: &Ctx<S>, m: &mut Model, v: &Pin) {
        let PinOf { channel, ts } = self;
        m.update(channel, ts, |r| set_pinned(r, channel, v.pinned));
        match &v.item {
            Some(item) if v.pinned => m.pins.put(channel, item.clone()),
            _ => drop(m.pins.remove(channel, ts)),
        }
    }

    async fn send(&self, ctx: &Arc<Ctx<S>>, _: &Pin, to: &Pin) -> slack_api::Result<()> {
        let PinOf { channel, ts } = self;
        match to.pinned {
            true => or_already(ctx.source.pins_add(channel, ts).await, &["already_pinned"]),
            false => {
                let r = ctx.source.pins_remove(channel, ts).await;
                or_already(r, &["not_pinned", "no_pin"])
            }
        }
    }

    async fn read(&self, ctx: &Arc<Ctx<S>>, _: &Pin, _: &Pin) -> Option<Pin> {
        let list = async { fetch(ctx, &self.channel).await.ok() };
        let shared = &ctx.rereads.pins_read;
        let list = shared.read(self.channel.clone(), list).await?;
        let item = list.iter().find(|i| i.ts == self.ts).cloned();
        Some(Pin {
            pinned: item.is_some(),
            item,
        })
    }

    fn words(&self, _: &slack_api::Error, _: &Pin, to: &Pin) -> String {
        match to.pinned {
            true => "Couldn't pin the message. Try again.",
            false => "Couldn't unpin the message. Try again.",
        }
        .into()
    }

    fn settled(&self, ctx: &Arc<Ctx<S>>, sure: bool) {
        ctx.store_row(&self.channel, &self.ts, sure);
    }
}

/// [`Command::TogglePin`]: the row and the list change at once.
fn toggle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, channel: String, ts: String) {
    let (item, place) = {
        let m = ctx.model.lock().unwrap();
        let Some(mut rec) = m.find(&channel, &ts).cloned() else {
            return;
        };
        set_pinned(&mut rec, &channel, true);
        let item = PinItem {
            ts: ts.clone(),
            created_by: m.self_id.clone(),
            created: now_secs(),
            rec: Some(rec),
        };
        (item, place(&m.convs, &channel))
    };
    let mut toast = String::new();
    change(ctx, PinOf { channel, ts }, |now| {
        let pinned = !now.pinned;
        toast = match pinned {
            true => format!("Pinned to {place}"),
            false => format!("Unpinned from {place}"),
        };
        let item = pinned.then_some(item);
        Some(Pin { pinned, item })
    });
    ctx.toast(toast, None);
}

/// A live `pin_added`. Our own echo changes nothing. Returns whether the view changed.
pub(crate) fn on_added<S>(
    ctx: &Ctx<S>,
    channel: String,
    ts: Option<String>,
    by: Option<String>,
) -> Result<bool, SyncError> {
    let Some(ts) = ts else { return Ok(false) };
    let mut m = ctx.model.lock().unwrap();
    let existing = m.pins.get(&channel, &ts).cloned();
    let known = existing
        .as_ref()
        .is_some_and(|e| by.is_none() || e.created_by == by);
    let item = PinItem {
        ts: ts.clone(),
        created_by: by.or(existing.as_ref().and_then(|e| e.created_by.clone())),
        created: existing.as_ref().map_or_else(now_secs, |e| e.created),
        rec: m.find(&channel, &ts).cloned(),
    };
    let pin = Pin {
        pinned: true,
        item: Some(item.clone()),
    };
    // A change of yours on its way shows until its answer.
    if m.turns.pins.heard(&pin_of(&channel, &ts), pin) {
        return Ok(false);
    }
    let was = m
        .find(&channel, &ts)
        .map(|r| r.pinned_to.contains(&channel));
    if was == Some(false) {
        m.update(&channel, &ts, |r| set_pinned(r, &channel, true));
    }
    if !known {
        m.pins.put(&channel, item);
    }
    let rec = (was == Some(false))
        .then(|| m.find_cached(&channel, &ts))
        .flatten();
    drop(m);
    store(ctx, rec)?;
    if was.is_none() {
        store_unloaded(ctx, &channel, &ts, true)?;
    }
    Ok(!known || was == Some(false))
}

fn pin_of(channel: &str, ts: &str) -> PinOf {
    PinOf {
        channel: channel.into(),
        ts: ts.into(),
    }
}

/// A live `pin_removed`; `has_pins` false empties the list.
pub(crate) fn on_removed<S>(
    ctx: &Ctx<S>,
    channel: String,
    ts: Option<String>,
    has_pins: Option<bool>,
) -> Result<bool, SyncError> {
    let mut m = ctx.model.lock().unwrap();
    let mut changed = false;
    let mut rec = None;
    let mut unloaded = None;
    let unpinned = Pin {
        pinned: false,
        item: None,
    };
    if let Some(ts) = &ts
        && !m.turns.pins.heard(&pin_of(&channel, ts), unpinned)
    {
        changed |= m.pins.remove(&channel, ts).is_some();
        let was = m.find(&channel, ts).map(|r| r.pinned_to.contains(&channel));
        if was.is_none() {
            unloaded = Some(ts);
        }
        if was == Some(true) {
            m.update(&channel, ts, |r| set_pinned(r, &channel, false));
            rec = m.find_cached(&channel, ts);
            changed = true;
        }
    }
    if has_pins == Some(false) {
        changed |= m.pins.clear(&channel);
    }
    drop(m);
    store(ctx, rec)?;
    if let Some(ts) = unloaded {
        store_unloaded(ctx, &channel, ts, false)?;
    }
    Ok(changed)
}

/// A cached message no view holds takes the pin too: its channel's next open draws the cache.
fn store_unloaded<S>(ctx: &Ctx<S>, channel: &str, ts: &str, pinned: bool) -> Result<(), SyncError> {
    let store = ctx.store.lock().unwrap();
    if let Some(mut rec) = store.message(channel, ts)? {
        set_pinned(&mut rec, channel, pinned);
        store.put_messages(channel, &[rec])?;
    }
    Ok(())
}

fn store<S>(ctx: &Ctx<S>, rec: Option<slack_store::MessageRecord>) -> Result<(), SyncError> {
    if let Some(rec) = rec {
        ctx.store
            .lock()
            .unwrap()
            .put_messages(&rec.channel, std::slice::from_ref(&rec))?;
    }
    Ok(())
}
