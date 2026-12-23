//! The sidebar's hold (D7): a row that goes out of sight through its own state (read, muted, no
//! longer the open one) stays drawn while the pointer is over the sidebar list or a menu opened
//! from it is open, and folds away once neither is so. Changing a section's filter or collapse,
//! or hide muted, applies at once.

use super::{State, channel_browser::ADD_CHANNELS_KEY, folds::row_fold, motion::Motion};
use rune::Tx;
use slack_core::{ChannelRow, Status, ViewState};
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Hold {
    /// The pointer is over the sidebar list.
    pointer: bool,
    /// The rows held in sight: conversation to section.
    pub(super) rows: HashMap<String, String>,
}

impl State {
    /// Whether the sidebar draws `r`.
    pub(super) fn row_drawn(&self, r: &ChannelRow) -> bool {
        !r.out_of_sight || self.hold.rows.contains_key(&r.id)
    }

    /// The pointer is over the sidebar list, or a menu about one of its rows or headers is open.
    fn holds_rows(&self) -> bool {
        self.hold.pointer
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
                for r in sec.rows.iter().filter(|r| r.out_of_sight) {
                    let held = self.hold.rows.get(&r.id) == Some(&sec.id);
                    let leaves = || old.rows.iter().any(|o| o.id == r.id && !o.out_of_sight);
                    if held || (keeps && leaves()) {
                        rows.insert(r.id.clone(), sec.id.clone());
                    }
                }
            }
        }
        self.hold.rows = rows;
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
