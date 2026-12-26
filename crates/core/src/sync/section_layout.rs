//! The section order and the sorts of single sections: kept on this computer, never sent to
//! Slack, which has no call for the order. Slack's list never changes an order made here.

use super::{Command, Ctx, PENDING, remove_section};
use crate::arrange::moved;
use crate::model::Model;
use crate::source::SlackSource;
use crate::view_sidebar::Sort;
use slack_store::Store;
use std::collections::BTreeMap;
use std::sync::Arc;

const ORDER: &str = "order";
const SORT: &str = "sort";

/// The kept arrangement. A section still pending is from a run that ended before Slack
/// answered: nothing settles it any more, so it goes.
pub(super) fn load(store: &Store, m: &mut Model) {
    if let Some(list) = m.layout.sections.as_mut() {
        let pending = list.iter().filter(|s| s.id.starts_with(PENDING));
        let pending: Vec<String> = pending.map(|s| s.id.clone()).collect();
        for id in pending {
            remove_section(list, &id);
        }
    }
    // Their numbers start over at each start: a new section must not take an old one's choices.
    m.layout.collapsed.retain(|id| {
        let pending = id.starts_with(PENDING);
        if pending {
            let _ = store.set_collapsed(id, false);
        }
        !pending
    });
    m.layout
        .section_show
        .retain(|id, _| !id.starts_with(PENDING));
    let kept = |name| store.sidebar_local(name).ok().flatten().unwrap_or_default();
    let mut order: Vec<String> = serde_json::from_str(&kept(ORDER)).unwrap_or_default();
    order.retain(|key| !key.starts_with(PENDING));
    m.layout.order = order;
    let sorts: BTreeMap<String, String> = serde_json::from_str(&kept(SORT)).unwrap_or_default();
    m.layout.section_sort = sorts
        .into_iter()
        .filter(|(key, _)| !key.starts_with(PENDING))
        .map(|(key, sort)| (key, Sort::from_pref(&sort)))
        .collect();
}

/// A store that cannot be written only loses the choice across a restart. Stored under the
/// model lock, so of two at once the newer order is the one kept.
pub(super) fn save<S>(ctx: &Ctx<S>) {
    let m = ctx.model.lock().unwrap();
    let all = m.layout.section_sort.iter();
    let sorts: BTreeMap<&String, &str> = all.map(|(k, s)| (k, s.pref())).collect();
    let order = serde_json::to_string(&m.layout.order);
    if let (Ok(order), Ok(sorts)) = (order, serde_json::to_string(&sorts)) {
        let store = ctx.store.lock().unwrap();
        let _ = store.set_sidebar_local(ORDER, &order);
        let _ = store.set_sidebar_local(SORT, &sorts);
    }
}

/// After a change of the section list: once there is a local order, a new section's place is
/// kept from now on, so it does not follow the neighbour it came in with.
pub(crate) fn seen<S>(ctx: &Ctx<S>) {
    {
        let mut m = ctx.model.lock().unwrap();
        if m.layout.order.is_empty() {
            return;
        }
        let order = m.layout.full_order();
        if order == m.layout.order {
            return;
        }
        m.layout.order = order;
    }
    save(ctx);
}

/// Pending section `from` got its id `to`: its place and sort go along, over those `to` got
/// when Slack's event came first.
pub(super) fn follow(m: &mut Model, from: &str, to: &str) {
    let order = &mut m.layout.order;
    if order.iter().any(|key| key == from) {
        order.retain(|key| key != to);
        for key in order.iter_mut().filter(|key| *key == from) {
            *key = to.to_owned();
        }
    }
    if let Some(sort) = m.layout.section_sort.remove(from) {
        m.layout.section_sort.insert(to.to_owned(), sort);
    }
}

/// Pending section `from` got its id `to`, or none when Slack refused it: its fold goes along, on
/// disk too.
pub(super) fn move_fold<S>(ctx: &Ctx<S>, from: &str, to: Option<&str>) {
    let mut m = ctx.model.lock().unwrap();
    if !m.layout.collapsed.remove(from) {
        return;
    }
    let store = ctx.store.lock().unwrap();
    // Local only: a failed write loses the state at the next start, no more.
    let _ = store.set_collapsed(from, false);
    if let Some(to) = to {
        m.layout.collapsed.insert(to.to_owned());
        let _ = store.set_collapsed(to, true);
    }
}

/// Section `id` is deleted for good. A built-in is known by its fixed name, so it stays.
pub(crate) fn forget<S>(ctx: &Ctx<S>, id: &str) {
    let changed = {
        let mut m = ctx.model.lock().unwrap();
        let before = m.layout.order.len();
        m.layout.order.retain(|key| key != id);
        let sorted = m.layout.section_sort.remove(id).is_some();
        sorted || m.layout.order.len() != before
    };
    if changed {
        save(ctx);
    }
}

/// [`Command::MoveSection`] and [`Command::SetSectionSort`].
pub(super) fn handle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, cmd: Command) {
    let changed = {
        let layout = &mut ctx.model.lock().unwrap().layout;
        match cmd {
            Command::MoveSection {
                section,
                anchor,
                side,
            } => {
                let (Some(item), Some(anchor)) = (layout.key_of(&section), layout.key_of(&anchor))
                else {
                    return;
                };
                let now = layout.full_order();
                let next = moved(&now, &item, &anchor, side);
                let changed = next != now;
                if changed {
                    layout.order = next;
                }
                changed
            }
            Command::SetSectionSort { section, sort } => {
                let Some(key) = layout.key_of(&section) else {
                    return;
                };
                let old = match sort {
                    Some(sort) => layout.section_sort.insert(key, sort),
                    None => layout.section_sort.remove(&key),
                };
                old != sort
            }
            _ => return,
        }
    };
    if changed {
        save(ctx);
        ctx.publish();
    }
}
