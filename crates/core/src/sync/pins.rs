//! Pins (D13): `pins.list` with a channel's open and when the popover opens, pin and unpin
//! written at once and put back with a toast when Slack refuses, and live `pin_*` events.

use super::Command;
use super::ctx::try_again;
use super::serve::{Ctx, SyncError};
use super::users::{authors, fetch_users, records};
use crate::pins::{PinItem, set_pinned};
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
    let missing = ctx.known_users(ids)?;
    let fetched = fetch_users(&ctx.source, missing).await?;
    ctx.add_users(fetched)?;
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

/// [`Command::TogglePin`]: the row and the list change at once.
fn toggle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, channel: String, ts: String) {
    let (pin, before, place) = {
        let mut m = ctx.model.lock().unwrap();
        let Some(mut rec) = m.find(&channel, &ts).cloned() else {
            return;
        };
        let pin = !rec.pinned_to.contains(&channel);
        set_pinned(&mut rec, &channel, pin);
        m.update(&channel, &ts, |r| set_pinned(r, &channel, pin));
        let before = if pin {
            let before = m.pins.get(&channel, &ts).cloned();
            let item = PinItem {
                ts: ts.clone(),
                created_by: m.self_id.clone(),
                created: now_secs(),
                rec: Some(rec),
            };
            m.pins.put(&channel, item);
            before
        } else {
            m.pins.remove(&channel, &ts)
        };
        (pin, before, place(&m.convs, &channel))
    };
    let toast = if pin {
        format!("Pinned to {place}")
    } else {
        format!("Unpinned from {place}")
    };
    ctx.toast(toast, None);
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let r = if pin {
            ctx.source.pins_add(&channel, &ts).await
        } else {
            ctx.source.pins_remove(&channel, &ts).await
        };
        match r {
            Ok(()) => {
                let rec = ctx.model.lock().unwrap().find_cached(&channel, &ts);
                ctx.store_message(rec);
            }
            Err(e) => {
                {
                    let mut m = ctx.model.lock().unwrap();
                    // A later change or event since is left alone.
                    let still = m
                        .find(&channel, &ts)
                        .is_some_and(|r| r.pinned_to.contains(&channel) == pin);
                    if still {
                        m.update(&channel, &ts, |r| set_pinned(r, &channel, !pin));
                        m.pins.remove(&channel, &ts);
                        if let Some(item) = before {
                            m.pins.put(&channel, item);
                        }
                    }
                }
                let text = if pin {
                    "Couldn't pin the message."
                } else {
                    "Couldn't unpin the message."
                };
                let text = try_again(&e, text);
                ctx.write_failed(e, Some(&text));
            }
        }
    });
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
    let was = m
        .find(&channel, &ts)
        .map(|r| r.pinned_to.contains(&channel));
    if was == Some(false) {
        m.update(&channel, &ts, |r| set_pinned(r, &channel, true));
    }
    let existing = m.pins.get(&channel, &ts).cloned();
    let known = existing
        .as_ref()
        .is_some_and(|e| by.is_none() || e.created_by == by);
    if !known {
        let item = PinItem {
            ts: ts.clone(),
            created_by: by.or(existing.as_ref().and_then(|e| e.created_by.clone())),
            created: existing.as_ref().map_or_else(now_secs, |e| e.created),
            rec: m.find(&channel, &ts).cloned(),
        };
        m.pins.put(&channel, item);
    }
    let rec = (was == Some(false))
        .then(|| m.find_cached(&channel, &ts))
        .flatten();
    drop(m);
    store(ctx, rec)?;
    Ok(!known || was == Some(false))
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
    if let Some(ts) = &ts {
        changed |= m.pins.remove(&channel, ts).is_some();
        let was = m
            .find(&channel, ts)
            .is_some_and(|r| r.pinned_to.contains(&channel));
        if was {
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
    Ok(changed)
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
