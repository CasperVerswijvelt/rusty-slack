//! The side lists' hold (DMs, Activity): a row that goes out of sight through its own state stays
//! drawn while the pointer is over the side column (header included), a menu opened from it is
//! open, or it has the keyboard cursor in Activity, and folds away once none is so. Another
//! list, tab, choice or workspace applies at once.

use super::super::{State, folds::row_fold, motion::Motion, row_hold, switcher};
use rune::{El, Tx};
use slack_core::{ViewData, ViewKind, ViewState, ViewStatus, Visible};
use std::collections::HashSet;

/// The surface key of a menu opened from a side list: it holds the rows while open.
pub(in crate::ui) const SIDE_MENU: &str = "side-menu";

/// The lists' names: the side column's element key, and in fold ids and keys.
pub(super) const DMS: &str = "side-dms";
pub(super) const ACTIVITY: &str = "side-activity";
pub(super) const LATER: &str = "side-later";
/// Every key the side column can have.
pub(super) const COLUMNS: [&str; 3] = [DMS, ACTIVITY, LATER];
/// The element keys of the lists' rows, without the header and tabs.
pub(super) const DM_ROWS: &str = "dm-rows";
pub(super) const ACTIVITY_ROWS: &str = "activity-rows";
pub(super) const LATER_ROWS: &str = "later-rows";
pub(super) const ROWS: [&str; 3] = [DM_ROWS, ACTIVITY_ROWS, LATER_ROWS];

#[derive(Default)]
pub(in crate::ui) struct SideHold {
    /// The pointer is over the side column.
    pointer: bool,
    /// The rows held in sight: DMs by conversation, Activity by item key.
    pub(super) held: HashSet<String>,
    /// The cursor was last moved by a key, not a click: its row is held.
    pub(super) by_keys: bool,
}

/// The key of a row's fold wrapper, which is also its virtual key.
pub(super) fn fold_key(list: &str, id: &str) -> String {
    format!("fold-row-{list}-{id}")
}

fn name(d: &ViewData) -> Option<&'static str> {
    match d.kind {
        ViewKind::Dms => Some(DMS),
        ViewKind::Activity(_) => Some(ACTIVITY),
        _ => None,
    }
}

/// The rows of `d` as the hold reads them: id and whether it is out of sight.
fn rows(d: &ViewData) -> Vec<(&str, bool)> {
    match d.activity() {
        Some(a) => (a.items.iter())
            .map(|i| (i.key.as_str(), i.out_of_sight))
            .collect(),
        None => (d.dms().iter())
            .map(|r| (r.id.as_str(), r.out_of_sight))
            .collect(),
    }
}

/// The Unreads switch of `d`'s list.
pub(super) fn unreads(d: &ViewData) -> Option<bool> {
    let dms = d.dm_list().map(|l| l.unreads);
    dms.or_else(|| d.activity().map(|l| l.unreads))
}

/// The same list and tab under the same choices.
fn same_list(a: &ViewData, b: &ViewData) -> bool {
    let dms = |d: &ViewData| d.dm_list().map(|l| l.unreads);
    let activity = |d: &ViewData| d.activity().map(|l| (l.unreads, l.kinds, l.vip_only));
    a.kind == b.kind && dms(a) == dms(b) && activity(a) == activity(b)
}

impl State {
    /// The pointer entered or left the side column.
    pub(super) fn side_pointer(&mut self, inside: bool, tx: &mut Tx) {
        self.side_hold.pointer = inside;
        self.release_side_hold(tx);
    }

    /// The rows held now.
    pub(in crate::ui) fn side_held(&self) -> HashSet<String> {
        self.side_hold.held.clone()
    }

    /// The pointer or a menu keeps the rows of `d`.
    fn side_keeps(&self, d: &ViewData) -> bool {
        self.side_hold.pointer
            || self.menu_is_keyed(SIDE_MENU)
            || (self.menu_target()).is_some_and(|t| rows(d).iter().any(|r| r.0 == t))
    }

    /// Before `next` replaces the view: which rows of its side list are held.
    pub(in crate::ui) fn side_hold_taken(&mut self, next: &ViewState) {
        if self.taking_hidden {
            return;
        }
        let before = self.view.clone();
        let (was, now) = (before.side.as_deref(), next.side.as_deref());
        if was.and_then(unreads) != now.and_then(unreads) {
            self.side_flip = None;
        }
        match (was, now) {
            (Some(was), Some(now)) if before.team_id == next.team_id && same_list(was, now) => {
                let ready = was.state == ViewStatus::Ready;
                let keeps = ready && self.side_keeps(now);
                let cursor = self.cursor_key().filter(|_| ready);
                let held: HashSet<String> = row_hold::held(
                    rows(was),
                    rows(now),
                    |id| self.side_hold.held.contains(id),
                    |id| keeps || cursor.as_deref() == Some(id),
                )
                .map(String::from)
                .collect();
                self.side_hold.held = held;
            }
            _ => {
                self.drop_side_holds();
                // Another list, or none: its column and query are new.
                if was.and_then(name) != now.and_then(name) {
                    self.leave_side_list(false);
                }
            }
        }
    }

    /// Lets every held row go at once, a fold on the move too.
    pub(in crate::ui) fn drop_side_holds(&mut self) {
        self.side_hold.held.clear();
        let of_side = [row_fold(DMS, ""), row_fold(ACTIVITY, "")];
        self.folding
            .retain(|id, _| !of_side.iter().any(|p| id.starts_with(p)));
    }

    /// The side list is closed or another: its query and cursor go. `same_column`: the same
    /// kind of list stays drawn (a workspace switch), so the pointer is still where it was.
    pub(in crate::ui) fn leave_side_list(&mut self, same_column: bool) {
        self.drop_side_holds();
        self.side_hold.by_keys = false;
        self.side_hold.pointer &= same_column;
        self.dm_query.clear();
        self.dm_query.focused = false;
        self.side_flip = None;
    }

    /// The name of the side list drawn.
    pub(in crate::ui) fn side_list_name(&self) -> Option<&'static str> {
        self.view.side.as_deref().and_then(name)
    }

    /// Folds the held rows away once nothing holds them; the cursor's row stays.
    pub(in crate::ui) fn release_side_hold(&mut self, tx: &mut Tx) {
        let view = self.view.clone();
        let Some(d) = view.side.as_deref() else {
            return;
        };
        let Some(list) = name(d) else {
            return;
        };
        if self.side_hold.held.is_empty() || self.side_keeps(d) {
            return;
        }
        let cursor = self.cursor_key();
        let gone: Vec<(&str, String)> = (self.side_hold.held)
            .extract_if(|id| cursor.as_ref() != Some(id))
            .map(|id| (list, id))
            .collect();
        self.fold_released(gone, tx);
    }

    /// A row of the side list that goes out of or comes into sight by its own state folds.
    /// `held` is the hold before this view.
    pub(in crate::ui) fn fold_side_rows(
        &mut self,
        before: &ViewState,
        held: &HashSet<String>,
        tx: &mut Tx,
    ) {
        let after = self.view.clone();
        let (Some(was), Some(now)) = (before.side.as_deref(), after.side.as_deref()) else {
            return;
        };
        let Some(list) = name(now) else {
            return;
        };
        let loading = [was, now].iter().any(|d| d.state != ViewStatus::Ready);
        if before.team_id != after.team_id || !same_list(was, now) || loading || Motion::reduced() {
            return;
        }
        let drawn: std::collections::HashMap<&str, bool> = (rows(was).into_iter())
            .map(|(id, out)| (id, !out || held.contains(id)))
            .collect();
        for (id, out) in rows(now) {
            let is = !out || self.side_hold.held.contains(id);
            if drawn.get(id).is_some_and(|&d| d != is) {
                self.fold_flips(&row_fold(list, id), tx);
            }
        }
    }

    /// The rows to build: those in sight, held, or still folding away, and why there are none.
    /// `visible` is the list's own rule, given the ids to keep.
    pub(super) fn side_drawn(
        &self,
        list: &str,
        visible: impl FnOnce(&HashSet<String>) -> Visible,
    ) -> Visible {
        let prefix = row_fold(list, "");
        let mut keep = self.side_hold.held.clone();
        keep.extend(
            (self.folding.keys())
                .filter_map(|f| f.strip_prefix(&prefix))
                .map(String::from),
        );
        visible(&keep)
    }

    /// `row` in the fold it opens and shuts by.
    pub(super) fn side_fold(&self, list: &str, id: &str, out_of_sight: bool, row: El) -> El {
        let drawn = !out_of_sight || self.side_hold.held.contains(id);
        let open = drawn != self.fold_waits(&row_fold(list, id));
        switcher::fold(fold_key(list, id), open, row)
    }
}
