//! What the DMs and Activity lists draw: the user's choices, and the one place that turns a
//! list, a query and the held rows into the rows in sight.

use super::{ActivityFilter, DmRow};
use crate::activity::{ActivityKind, ActivityList};
use crate::autocomplete::score;
use std::collections::HashSet;

use super::{UnreadFilter, UnreadSort};

/// A change of a side list's or the Unreads view's filters, sent with [`crate::Command::SetSideChoice`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SideChoice {
    /// DMs: only the unread ones.
    DmsUnreads(bool),
    /// Activity: only the unread items, on every tab.
    ActivityUnreads(bool),
    /// Activity's All tab: whether it shows `kind`. The last one shown stays.
    ActivityKind { kind: ActivityKind, on: bool },
    /// Activity's All tab: only what VIPs wrote or did.
    ActivityVipOnly(bool),
    /// Unreads: the order of the groups.
    UnreadSort(UnreadSort),
    /// Unreads: which conversations it takes.
    UnreadFilter(UnreadFilter),
}

/// The choices of this workspace.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct SideChoices {
    pub dms_unreads: bool,
    pub activity_unreads: bool,
    pub kinds: ActivityKinds,
    pub vip_only: bool,
    pub unread_sort: UnreadSort,
    pub unread_filter: UnreadFilter,
}

impl SideChoices {
    pub fn set(&mut self, c: SideChoice) {
        match c {
            SideChoice::DmsUnreads(on) => self.dms_unreads = on,
            SideChoice::ActivityUnreads(on) => self.activity_unreads = on,
            SideChoice::ActivityKind { kind, on } => self.kinds.set(kind, on),
            SideChoice::ActivityVipOnly(on) => self.vip_only = on,
            SideChoice::UnreadSort(sort) => self.unread_sort = sort,
            SideChoice::UnreadFilter(filter) => self.unread_filter = filter,
        }
    }

    /// Whether Activity's `filter` tab leaves out an item.
    pub fn hides(
        &self,
        filter: ActivityFilter,
        kind: ActivityKind,
        unread: bool,
        by_vip: bool,
    ) -> bool {
        (self.activity_unreads && !unread)
            || !self.kinds.shown_in(filter, kind)
            || (vips_only(filter, self.vip_only) && !by_vip)
    }
}

/// Like the kinds, the VIP check is in the All tab's menu and counts there only.
fn vips_only(filter: ActivityFilter, vip_only: bool) -> bool {
    vip_only && filter == ActivityFilter::All
}

/// The kinds Activity's All tab shows: at least one, all by default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActivityKinds([bool; 3]);

impl Default for ActivityKinds {
    fn default() -> Self {
        Self([true; 3])
    }
}

impl ActivityKinds {
    pub fn has(&self, kind: ActivityKind) -> bool {
        self.0[kind as usize]
    }

    /// `kind` is the only one shown: it cannot be turned off.
    pub fn is_last(&self, kind: ActivityKind) -> bool {
        self.has(kind) && self.0.iter().filter(|on| **on).count() == 1
    }

    fn set(&mut self, kind: ActivityKind, on: bool) {
        if on || !self.is_last(kind) {
            self.0[kind as usize] = on;
        }
    }

    /// The other tabs are one kind each and ignore the choice.
    fn shown_in(&self, filter: ActivityFilter, kind: ActivityKind) -> bool {
        filter != ActivityFilter::All || self.has(kind)
    }

    /// As kept in the cache: "mentions,reactions".
    pub(crate) fn pref(&self) -> String {
        let kinds = ActivityKind::ALL.into_iter().filter(|k| self.has(*k));
        kinds.map(ActivityKind::pref).collect::<Vec<_>>().join(",")
    }

    /// `None` for anything [`Self::pref`] does not write.
    pub(crate) fn from_pref(value: &str) -> Option<Self> {
        let mut kinds = Self([false; 3]);
        for name in value.split(',') {
            let kind = ActivityKind::ALL.into_iter().find(|k| k.pref() == name)?;
            kinds.0[kind as usize] = true;
        }
        Some(kinds)
    }
}

/// The DMs list, newest first. Rows a choice leaves out are flagged, never dropped.
#[derive(Debug, Clone, PartialEq)]
pub struct DmList {
    pub rows: Vec<DmRow>,
    /// The Unreads switch.
    pub unreads: bool,
}

/// Why a list draws no row. With several reasons it is the first of query, VIPs, Unreads,
/// kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SideEmpty {
    /// It has no rows at all.
    Nothing,
    Query,
    Unreads,
    /// Unreads, on the All tab with a kind unticked too.
    UnreadsOfKinds,
    Kinds,
    /// Only VIPs, on the All tab.
    Vips,
    /// Unreads and only VIPs.
    UnreadsOfVips,
}

/// The rows of a list to draw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Visible {
    /// Indices into the list's rows, in order.
    pub rows: Vec<usize>,
    /// Set exactly when `rows` is empty.
    pub empty: Option<SideEmpty>,
}

impl Visible {
    fn new(rows: Vec<usize>, why: impl FnOnce() -> SideEmpty) -> Self {
        let empty = rows.is_empty().then(why);
        Self { rows, empty }
    }
}

impl DmList {
    /// The rows that answer to `query` and are in sight, or out of sight but in `held` (ids).
    pub fn visible(&self, query: &str, held: &HashSet<String>) -> Visible {
        let rows = self.rows.iter().enumerate();
        let rows = rows
            .filter(|(_, r)| !r.out_of_sight || held.contains(&r.id))
            .filter(|(_, r)| name_matches(&r.names, query))
            .map(|(i, _)| i)
            .collect();
        Visible::new(rows, || match () {
            _ if self.rows.is_empty() => SideEmpty::Nothing,
            _ if !query.trim().is_empty() => SideEmpty::Query,
            _ => SideEmpty::Unreads,
        })
    }
}

impl ActivityList {
    /// The items in sight, and those in `held` (keys) that are only read since. An item of a
    /// kind that is not shown, or not by a VIP when only those are, is never held.
    pub fn visible(&self, held: &HashSet<String>) -> Visible {
        let items = self.items.iter().enumerate();
        let rows = items
            .filter(|(_, i)| {
                !i.out_of_sight
                    || (held.contains(&i.key)
                        && self.kinds.shown_in(self.filter, i.kind)
                        && (i.by_vip || !vips_only(self.filter, self.vip_only)))
            })
            .map(|(n, _)| n)
            .collect();
        Visible::new(rows, || match () {
            _ if self.items.is_empty() => SideEmpty::Nothing,
            _ if vips_only(self.filter, self.vip_only) => match self.unreads {
                true => SideEmpty::UnreadsOfVips,
                false => SideEmpty::Vips,
            },
            _ if self.unreads => {
                let mut kinds = ActivityKind::ALL.into_iter();
                match kinds.all(|k| self.kinds.shown_in(self.filter, k)) {
                    true => SideEmpty::Unreads,
                    false => SideEmpty::UnreadsOfKinds,
                }
            }
            _ => SideEmpty::Kinds,
        })
    }

    /// A choice leaves some loaded item out. Older pages are then the core's to load.
    pub fn filtered(&self) -> bool {
        self.items.iter().any(|i| i.out_of_sight)
    }

    /// The list ends with a row that sends [`crate::Command::LoadMoreActivity`].
    pub fn offers_older(&self) -> bool {
        self.has_more && !self.loading_more && self.filtered()
    }
}

/// Whether every word of `query` is in one of `names`, in any case. A blank query matches.
pub fn name_matches(names: &[String], query: &str) -> bool {
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let query = query.to_lowercase();
    let mut words = query.split_whitespace();
    words.all(|w| score(w, &names, true).is_some())
}
