//! The sidebar's hold (D7): a row that goes out of sight through its own state (read, muted, no
//! longer the open one) stays drawn while the pointer is over the sidebar (its header too) or a
//! menu opened from it is open, and folds away once neither is so. Changing a section's filter or collapse,
//! or hide muted, applies at once. A row whose conversation leaves the list (closed, left) stays
//! until it has folded away, and so does a built-in section that left with it.

use super::{
    State, channel_browser::ADD_CHANNELS_KEY, folds::row_fold, row_hold, sidebar::MANAGE_MENU,
};
use rune::Tx;
use slack_core::{ChannelRow, SidebarSection, Status, ViewState};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub(super) struct Hold {
    /// The pointer is over the sidebar.
    pointer: bool,
    /// The rows held in sight: conversation to section.
    pub(super) rows: HashMap<String, String>,
    /// The rows that left the list and still fold away, the last to go last.
    pub(super) gone: Vec<Gone>,
    /// The sections that left the view and still fold away, the last to go last.
    pub(super) gone_sections: Vec<GoneSection>,
}

/// A section as last drawn, only the rows then in sight, and its place then.
pub(super) struct GoneSection {
    pub(super) at: usize,
    pub(super) section: SidebarSection,
}

/// The fold of a whole section, apart from the fold of its rows.
pub(super) fn section_fold(section: &str) -> String {
    format!("section:{section}")
}

/// A row as last drawn, and its place in its section then.
pub(super) struct Gone {
    pub(super) section: String,
    pub(super) at: usize,
    pub(super) row: ChannelRow,
}

/// The rows of `v` that `other` does not have in the same section: section, place, row.
fn only_in<'a>(v: &'a ViewState, other: &ViewState) -> Vec<(&'a str, usize, &'a ChannelRow)> {
    let there: HashSet<(&str, &str)> = (other.sections.iter())
        .flat_map(|s| s.rows.iter().map(|r| (s.id.as_str(), r.id.as_str())))
        .collect();
    (v.sections.iter())
        .flat_map(|s| (s.rows.iter().enumerate()).map(|(i, r)| (s.id.as_str(), i, r)))
        .filter(|(s, _, r)| !there.contains(&(*s, r.id.as_str())))
        .collect()
}

/// A section's rows as the hold reads them.
fn sight(s: &SidebarSection) -> impl Iterator<Item = (&str, bool)> {
    s.rows.iter().map(|r| (r.id.as_str(), r.out_of_sight))
}

impl State {
    /// Whether the sidebar draws `r`.
    pub(super) fn row_drawn(&self, r: &ChannelRow) -> bool {
        !r.out_of_sight || self.hold.rows.contains_key(&r.id)
    }

    /// The pointer is over the sidebar, or the Manage menu or one about a row or header of
    /// the list is open, or something of it is dragged.
    fn holds_rows(&self) -> bool {
        self.hold.pointer
            || self.arrange.dragging()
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
                let held = row_hold::held(
                    sight(old),
                    sight(sec),
                    |id| self.hold.rows.get(id) == Some(&sec.id),
                    |_| keeps,
                );
                rows.extend(held.map(|id| (id.to_string(), sec.id.clone())));
            }
        }
        self.hold.rows = rows;
    }

    /// One conversation left the list, came into it or moved to another section: its row folds
    /// out, in, or both, or the whole section when it goes or comes with it. Several at once (a
    /// sync, a bulk move) land at once. `held` is the hold before this view.
    pub(super) fn fold_gone_or_new(
        &mut self,
        before: &ViewState,
        held: &HashMap<String, String>,
        tx: &mut Tx,
    ) {
        let after = self.view.clone();
        let (left, new) = (only_in(before, &after), only_in(&after, before));
        let (left, new) = match (&left[..], &new[..]) {
            (&[l], []) => (Some(l), None),
            ([], &[n]) => (None, Some(n)),
            (&[l], &[n]) if l.2.id == n.2.id => (Some(l), Some(n)),
            _ => return,
        };
        let has = |v: &ViewState, id: &str| v.sections.iter().any(|s| s.id == id);
        let mut folds = Vec::new();
        if let Some((section, at, row)) = left {
            if !has(&after, section) {
                self.keep_section(before, held, section);
                folds.push(section_fold(section));
            } else if !row.out_of_sight || held.contains_key(&row.id) {
                self.hold.gone.push(Gone {
                    section: section.into(),
                    at,
                    row: row.clone(),
                });
                folds.push(row_fold(section, &row.id));
            }
        }
        if let Some((section, _, row)) = new {
            if !has(before, section) {
                folds.push(section_fold(section));
            } else if self.row_drawn(row) {
                folds.push(row_fold(section, &row.id));
            }
        }
        for fold in folds {
            self.fold_flips(&fold, tx);
        }
    }

    /// Keeps section `id` of `before` as it was drawn, to fold away.
    fn keep_section(&mut self, before: &ViewState, held: &HashMap<String, String>, id: &str) {
        let Some(at) = before.sections.iter().position(|s| s.id == id) else {
            return;
        };
        let mut section = before.sections[at].clone();
        section
            .rows
            .retain(|r| !r.out_of_sight || held.contains_key(&r.id));
        for r in &mut section.rows {
            r.out_of_sight = false;
        }
        self.hold.gone_sections.push(GoneSection { at, section });
    }

    /// Forgets the rows and sections that have folded away or are in the view again.
    pub(super) fn drop_gone(&mut self) {
        let view = self.view.clone();
        let mut gone = std::mem::take(&mut self.hold.gone);
        gone.retain(|g| {
            let mut rows = (view.sections.iter())
                .filter(|s| s.id == g.section)
                .flat_map(|s| &s.rows);
            self.fold_moving(&row_fold(&g.section, &g.row.id)) && !rows.any(|r| r.id == g.row.id)
        });
        self.hold.gone = gone;
        let mut gone = std::mem::take(&mut self.hold.gone_sections);
        gone.retain(|g| {
            self.fold_moving(&section_fold(&g.section.id))
                && !view.sections.iter().any(|s| s.id == g.section.id)
        });
        self.hold.gone_sections = gone;
    }

    /// The pointer entered or left the sidebar.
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
        self.fold_released(rows.into_iter().map(|(row, section)| (section, row)), tx);
    }
}
