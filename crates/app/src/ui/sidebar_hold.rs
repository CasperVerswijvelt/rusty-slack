//! The sidebar's hold (D7): a row that goes out of sight through its own state (read, muted, no
//! longer the open one) stays drawn while the pointer is over the sidebar list or a menu opened
//! from it is open, and folds away once neither is so. Changing a section's filter or collapse,
//! or hide muted, applies at once. A row whose conversation leaves the list (closed, left) stays
//! until it has folded away.

use super::{
    State, channel_browser::ADD_CHANNELS_KEY, folds::row_fold, motion::Motion, sidebar::MANAGE_MENU,
};
use rune::Tx;
use slack_core::{ChannelRow, Status, ViewState};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub(super) struct Hold {
    /// The pointer is over the sidebar list.
    pointer: bool,
    /// The rows held in sight: conversation to section.
    pub(super) rows: HashMap<String, String>,
    /// The rows that left the list and still fold away, the last to go last.
    pub(super) gone: Vec<Gone>,
}

/// A row as last drawn, and its place in its section then.
pub(super) struct Gone {
    pub(super) section: String,
    pub(super) at: usize,
    pub(super) row: ChannelRow,
}

/// The rows of `v` whose conversation has none in `other`: section, place, row.
fn only_in<'a>(v: &'a ViewState, other: &ViewState) -> Vec<(&'a str, usize, &'a ChannelRow)> {
    let there: HashSet<&str> = (other.sections.iter())
        .flat_map(|s| s.rows.iter().map(|r| r.id.as_str()))
        .collect();
    (v.sections.iter())
        .flat_map(|s| (s.rows.iter().enumerate()).map(|(i, r)| (s.id.as_str(), i, r)))
        .filter(|(_, _, r)| !there.contains(r.id.as_str()))
        .collect()
}

impl State {
    /// Whether the sidebar draws `r`.
    pub(super) fn row_drawn(&self, r: &ChannelRow) -> bool {
        !r.out_of_sight || self.hold.rows.contains_key(&r.id)
    }

    /// The pointer is over the sidebar list, or the Manage menu or one about a row or header of
    /// the list is open.
    fn holds_rows(&self) -> bool {
        self.hold.pointer
            || self.menu_is_keyed(MANAGE_MENU)
            || self.menu_target().is_some_and(|t| {
                t == ADD_CHANNELS_KEY
                    || (self.view.sections.iter())
                        .any(|s| s.id == t || s.rows.iter().any(|r| r.id == t))
            })
    }

    /// Before `next` replaces the view: which of its rows are held.
    pub(super) fn hold_view_taken(&mut self, next: &ViewState) {
        if self.taking_hidden {
            return;
        }
        let before = self.view.clone();
        let mut rows = HashMap::new();
        if before.team_id == next.team_id && before.hide_muted == next.hide_muted {
            let keeps = before.status != Status::Loading && self.holds_rows();
            for sec in &next.sections {
                let Some(old) = before.sections.iter().find(|s| s.id == sec.id) else {
                    continue;
                };
                if old.collapsed != sec.collapsed || old.effective_show != sec.effective_show {
                    continue;
                }
                let in_sight: HashSet<&str> = (old.rows.iter())
                    .filter(|o| keeps && !o.out_of_sight)
                    .map(|o| o.id.as_str())
                    .collect();
                for r in sec.rows.iter().filter(|r| r.out_of_sight) {
                    let held = self.hold.rows.get(&r.id) == Some(&sec.id);
                    if held || in_sight.contains(r.id.as_str()) {
                        rows.insert(r.id.clone(), sec.id.clone());
                    }
                }
            }
        }
        self.hold.rows = rows;
    }

    /// One conversation left the list or came into it: its row folds out or in. Several at once
    /// (a sync) land at once. `held` is the hold before this view.
    pub(super) fn fold_gone_or_new(
        &mut self,
        before: &ViewState,
        held: &HashMap<String, String>,
        tx: &mut Tx,
    ) {
        let after = self.view.clone();
        let (left, new) = (only_in(before, &after), only_in(&after, before));
        let (section, row) = match (&left[..], &new[..]) {
            (&[(section, at, row)], []) if !row.out_of_sight || held.contains_key(&row.id) => {
                self.hold.gone.push(Gone {
                    section: section.into(),
                    at,
                    row: row.clone(),
                });
                (section, row)
            }
            ([], &[(section, _, row)]) if self.row_drawn(row) => (section, row),
            _ => return,
        };
        self.fold_flips(&row_fold(section, &row.id), tx);
    }

    /// Forgets the rows that have folded away or are in the list again.
    pub(super) fn drop_gone(&mut self) {
        if self.hold.gone.is_empty() {
            return;
        }
        let mut gone = std::mem::take(&mut self.hold.gone);
        gone.retain(|g| {
            let mut rows = self.view.sections.iter().flat_map(|s| &s.rows);
            self.fold_moving(&row_fold(&g.section, &g.row.id)) && !rows.any(|r| r.id == g.row.id)
        });
        self.hold.gone = gone;
    }

    /// The pointer entered or left the sidebar list.
    pub(super) fn sidebar_pointer(&mut self, inside: bool, tx: &mut Tx) {
        self.hold.pointer = inside;
        self.release_hold(tx);
    }

    /// Folds the held rows away once nothing holds them.
    pub(super) fn release_hold(&mut self, tx: &mut Tx) {
        if self.hold.rows.is_empty() || self.holds_rows() {
            return;
        }
        let rows = std::mem::take(&mut self.hold.rows);
        if !Motion::reduced() {
            for (row, section) in rows {
                self.fold_flips(&row_fold(&section, &row), tx);
            }
        }
    }
}
