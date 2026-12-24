//! The section list: pure edits, shared by the commands (`section_writes`), the sync
//! (`sections`) and the section events (`realtime_sections`).

use crate::view_sidebar::{SectionKind, list_order};
use slack_store::SectionRecord;

/// Wire types of the sections commands treat specially.
pub(super) const STARS: &str = "stars";
pub(super) const CUSTOM: &str = "standard";
pub(super) const CHANNELS: &str = "channels";
/// Id prefix of a section being created, until Slack gives its id. Slack's ids start with `L`.
pub(crate) const PENDING: &str = "pending:";

/// Slack's own section of `kind`, `None` when the list lacks it: the sidebar then adds one.
pub(super) fn home(list: &[SectionRecord], kind: SectionKind) -> Option<String> {
    let is = |s: &&SectionRecord| SectionKind::from_wire(&s.kind) == kind;
    list.iter().find(is).map(|s| s.id.clone())
}

pub(super) fn builtin<'a>(list: &'a [SectionRecord], kind: &str) -> Option<&'a str> {
    list.iter().find(|s| s.kind == kind).map(|s| s.id.as_str())
}

/// The section that lists `channel` and shows it, as [`crate::view_sidebar::sidebar`] places
/// it: the first in Slack's order.
pub(super) fn shown_in(list: &[SectionRecord], channel: &str) -> Option<String> {
    let lists = |s: &&SectionRecord| s.channel_ids.iter().any(|c| c == channel);
    let all = list_order(list).into_iter();
    all.filter(lists).map(|s| s.id.clone()).next()
}

/// The conversations the `stars` section lists, sorted.
pub(crate) fn starred(list: &[SectionRecord]) -> Vec<String> {
    let stars = list.iter().find(|s| s.kind == STARS);
    let mut ids = stars.map(|s| s.channel_ids.clone()).unwrap_or_default();
    ids.sort();
    ids
}

/// The sections listing `channel`, in list position.
pub(super) fn listing(list: &[SectionRecord], channel: &str) -> Vec<String> {
    list.iter()
        .filter(|s| s.channel_ids.iter().any(|c| c == channel))
        .map(|s| s.id.clone())
        .collect()
}

/// Lists `channel` in section `to` only; returns the sections that listed it before.
pub(crate) fn place(list: &mut [SectionRecord], channel: &str, to: &str) -> Vec<String> {
    let before = listing(list, channel);
    restore(list, channel, &[to.to_owned()]);
    before
}

/// Lists `channel` in exactly the sections `ids`.
pub(super) fn restore(list: &mut [SectionRecord], channel: &str, ids: &[String]) {
    for s in list.iter_mut() {
        let wanted = ids.contains(&s.id);
        let has = s.channel_ids.iter().any(|c| c == channel);
        if has && !wanted {
            s.channel_ids.retain(|c| c != channel);
        } else if wanted && !has {
            s.channel_ids.push(channel.to_owned());
        }
    }
}

/// A removed section: where it was, so a failed delete can put it back.
pub(super) struct Removed {
    index: usize,
    pub rec: SectionRecord,
    /// The section that pointed to it.
    prev: Option<String>,
}

/// Takes section `id` out of the list; the one before it points past it. Its channels fall
/// back to the built-in sections.
pub(crate) fn remove_section(list: &mut Vec<SectionRecord>, id: &str) -> bool {
    take_section(list, id).is_some()
}

pub(super) fn take_section(list: &mut Vec<SectionRecord>, id: &str) -> Option<Removed> {
    let index = list.iter().position(|s| s.id == id)?;
    let rec = list.remove(index);
    let prev = list
        .iter_mut()
        .find(|s| s.next_id.as_deref() == Some(id))
        .map(|p| {
            p.next_id = rec.next_id.clone();
            p.id.clone()
        });
    Some(Removed { index, rec, prev })
}

pub(super) fn put_back(list: &mut Vec<SectionRecord>, r: Removed) {
    if let Some(p) = r
        .prev
        .and_then(|prev| list.iter_mut().find(|s| s.id == prev))
        .filter(|p| p.next_id == r.rec.next_id)
    {
        p.next_id = Some(r.rec.id.clone());
    }
    list.insert(r.index.min(list.len()), r.rec);
}

/// Adds `rec` (not in the list) before section `before`, or after the last section when
/// `before` is `None` or unknown.
pub(crate) fn insert_section(
    list: &mut Vec<SectionRecord>,
    mut rec: SectionRecord,
    before: Option<&str>,
) {
    let at = before.and_then(|b| list.iter().position(|s| s.id == b));
    match at {
        Some(i) => {
            let next = list[i].id.clone();
            if let Some(p) = list
                .iter_mut()
                .find(|s| s.next_id.as_deref() == Some(next.as_str()))
            {
                p.next_id = Some(rec.id.clone());
            }
            rec.next_id = Some(next);
            list.insert(i, rec);
        }
        None => {
            let tail = list_order(list).last().map(|s| s.id.clone());
            if let Some(t) = tail.and_then(|t| list.iter_mut().find(|s| s.id == t)) {
                t.next_id = Some(rec.id.clone());
            }
            rec.next_id = None;
            list.push(rec);
        }
    }
}

/// The pending section becomes section `id`. When Slack's event added `id` first, the
/// pending one goes and its channels move over.
pub(super) fn settle_pending(list: &mut Vec<SectionRecord>, pending: &str, id: &str) {
    if list.iter().any(|s| s.id == id) {
        let channels = take_section(list, pending)
            .map(|r| r.rec.channel_ids)
            .unwrap_or_default();
        for c in channels {
            place(list, &c, id);
        }
        return;
    }
    for s in list.iter_mut() {
        if s.id == pending {
            s.id = id.to_owned();
        }
        if s.next_id.as_deref() == Some(pending) {
            s.next_id = Some(id.to_owned());
        }
    }
}

/// A custom section the user can change: not built in, not waiting for its id.
pub(super) fn custom(list: &[SectionRecord], id: &str) -> bool {
    !id.starts_with(PENDING) && list.iter().any(|s| s.id == id && s.kind == CUSTOM)
}
