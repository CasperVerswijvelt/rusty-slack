//! Section events and the sort pref from the gateway, applied to model and cache. Our own
//! writes come back as events too: applying one again changes nothing.

use crate::source::SlackSource;
use crate::sync::{
    Ctx, SORT_PREF, SyncError, forget_section, insert_section, place, remove_section, section_gone,
    section_heard, section_name_heard, sections_seen, starred, store_sections,
};
use crate::view_sidebar::Sort;
use slack_api::{Event, SectionKind};
use slack_store::SectionRecord;

/// Applies a section event; `None` for any other event. Returns whether the view changed.
/// Without a section list (fallback mode) they wait for the next sync. One that changes the
/// stars makes a star read in flight stale. A conversation with a move of ours on its way
/// stays where that put it; a section with a rename or delete of ours keeps that.
pub(crate) fn on_section_event<S: SlackSource + 'static>(
    ctx: &Ctx<S>,
    e: &Event,
) -> Option<Result<bool, SyncError>> {
    if let Event::SectionDeleted { id } = e {
        forget_section(ctx, id);
    }
    let changed = {
        let m = &mut *ctx.model.lock().unwrap();
        let stars = m.layout.sections.as_deref().map(starred);
        let list = m.layout.sections.as_mut();
        let changed = match (e, list) {
            (
                Event::SectionUpserted { .. }
                | Event::SectionDeleted { .. }
                | Event::SectionChannelsUpserted { .. }
                | Event::SectionChannelsRemoved { .. },
                None,
            ) => false,
            (
                Event::SectionUpserted {
                    id,
                    name,
                    emoji,
                    kind,
                    next_id,
                    ..
                },
                Some(list),
            ) => {
                let (mut name, mut emoji) = (name.as_deref(), emoji.as_deref());
                if section_name_heard(&mut m.held_names, id, name, emoji) {
                    if !list.iter().any(|s| s.id == *id) {
                        return Some(Ok(false));
                    }
                    (name, emoji) = (None, None);
                }
                let made = kind.as_ref().is_none_or(|k| *k == SectionKind::Standard)
                    && m.section_writes.heard(list, id, name, emoji);
                upsert(list, id, [name, emoji], kind.as_ref(), next_id.as_deref()) || made
            }
            (Event::SectionDeleted { id }, Some(list)) => {
                section_gone(&mut m.held, id);
                m.held_names.remove(id);
                m.section_writes.deleted_elsewhere(id);
                remove_section(list, id)
            }
            (Event::SectionChannelsUpserted { section, channels }, Some(list)) => {
                if !list.iter().any(|s| s.id == *section) {
                    return Some(Ok(false));
                }
                // Every channel is placed, so no short-circuit.
                let moved: Vec<bool> = channels
                    .iter()
                    .map(|c| {
                        !section_heard(&mut m.held, c, section)
                            && place(list, c, section) != [section.clone()]
                    })
                    .collect();
                moved.contains(&true)
            }
            (Event::SectionChannelsRemoved { section, channels }, Some(list)) => {
                let Some(s) = list.iter_mut().find(|s| s.id == *section) else {
                    return Some(Ok(false));
                };
                let before = s.channel_ids.len();
                s.channel_ids
                    .retain(|c| !channels.contains(c) || m.held.contains_key(c));
                s.channel_ids.len() != before
            }
            _ => return None,
        };
        if changed && m.layout.sections.as_deref().map(starred) != stars {
            ctx.rereads.stars.changed();
        }
        changed
    };
    if !changed {
        return Some(Ok(false));
    }
    sections_seen(ctx);
    Some(store_sections(ctx).map(|()| true).map_err(SyncError::from))
}

/// A known section takes the fields the event carries. The event cannot tell an omitted
/// `next_channel_section_id` from the tail, so `next_id` is cleared only when the event
/// carries the type too (a whole section). A new section goes before the one it points to.
fn upsert(
    list: &mut Vec<SectionRecord>,
    id: &str,
    [name, emoji]: [Option<&str>; 2],
    kind: Option<&SectionKind>,
    next_id: Option<&str>,
) -> bool {
    if let Some(s) = list.iter_mut().find(|s| s.id == id) {
        let before = s.clone();
        if let Some(name) = name {
            s.name = name.to_owned();
        }
        if let Some(emoji) = emoji {
            s.emoji = emoji.to_owned();
        }
        if let Some(kind) = kind {
            s.kind = kind.as_str().to_owned();
        }
        if next_id.is_some() || kind.is_some() {
            s.next_id = next_id.map(str::to_owned);
        }
        return *s != before;
    }
    let rec = SectionRecord {
        id: id.to_owned(),
        name: name.unwrap_or_default().to_owned(),
        emoji: emoji.unwrap_or_default().to_owned(),
        kind: kind.map_or("standard", SectionKind::as_str).to_owned(),
        next_id: None,
        channel_ids: Vec::new(),
    };
    insert_section(list, rec, next_id);
    true
}

/// `channel_sort` from a `pref_change`: the sort follows (P2). `None` for another pref.
pub(crate) fn on_sort_pref<S>(
    ctx: &Ctx<S>,
    name: &str,
    value: &serde_json::Value,
) -> Option<Result<bool, SyncError>> {
    if name != SORT_PREF {
        return None;
    }
    let value = value.as_str()?;
    let sort = Sort::from_pref(value);
    let old = {
        let mut m = ctx.model.lock().unwrap();
        m.sort_gen += 1;
        std::mem::replace(&mut m.layout.sort, sort)
    };
    let stored = ctx.store.lock().unwrap().set_pref(SORT_PREF, value);
    Some(stored.map(|()| old != sort).map_err(SyncError::from))
}
