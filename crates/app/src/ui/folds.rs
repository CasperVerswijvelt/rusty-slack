//! Folds on the move: sidebar sections (by section id), single sidebar rows ([`row_fold`]) and
//! Unreads groups (by conversation).
//! The rows of a shut fold exist only until it has closed, so a shut one costs nothing and a
//! screen reader finds none.
//!
//! Timed, not by Rune's completion callback: a fold that leaves the tree on the way (scrolled
//! out of a virtual list, a side list over the sidebar) never completes.

use super::{State, motion::Motion};
use rune::{PresentedOutcome, Tx};
use slack_core::{SidebarSection, Status};
use std::collections::HashSet;

impl State {
    pub(super) fn fold_moving(&self, id: &str) -> bool {
        self.folding.contains_key(id)
    }

    /// Whether `id` is a row's fold in a section that is itself on the move.
    fn section_moving(&self, id: &str) -> bool {
        let row = id.strip_prefix("row:").and_then(|id| id.split_once(':'));
        row.is_some_and(|(section, _)| self.fold_moving(section))
    }

    /// `section` as it was before it turns, with `open` the conversation shown: which rows had a
    /// fold of their own. A turn on the way keeps the first.
    pub(super) fn hold_runs(&mut self, section: &SidebarSection, open: Option<&str>) {
        let apart: HashSet<String> = section
            .rows
            .iter()
            .filter(|r| {
                !slack_core::hidden_when_collapsed(r, open)
                    || self.fold_moving(&row_fold(&section.id, &r.id))
            })
            .map(|r| r.id.clone())
            .collect();
        self.kept_apart.entry(section.id.clone()).or_insert(apart);
    }

    /// Whether `row` stays in its run until `section` is at rest.
    pub(super) fn held_in_run(&self, section: &str, row: &str) -> bool {
        let apart = self.kept_apart.get(section);
        apart.is_some_and(|apart| !apart.contains(row))
    }

    /// The section `id` is at rest: its rows regroup. One that started being kept on the way
    /// eases into a shut section now.
    fn regroup(&mut self, id: &str, tx: &mut Tx) {
        // Turned again meanwhile: the runs stay until that ends.
        if self.fold_moving(id) {
            return;
        }
        let Some(apart) = self.kept_apart.remove(id) else {
            return;
        };
        let view = self.view.clone();
        let Some(section) = view.sections.iter().find(|s| s.id == id) else {
            return;
        };
        let open = view.selected.as_deref();
        // As in `fold_sections`: data that is only loading lands at once.
        let eases = section.collapsed && view.status != Status::Loading && !Motion::reduced();
        for r in &section.rows {
            let kept = !slack_core::hidden_when_collapsed(r, open);
            if kept && !apart.contains(&r.id) && eases {
                self.fold_flips(&row_fold(id, &r.id), tx);
            }
        }
        // A row that changes runs is a new element (`sidebar::keep_focus`).
        let focused = tx.focused().map(str::to_string);
        if let Some(row) = focused.filter(|f| section.rows.iter().any(|r| &r.id == f)) {
            tx.focus(row, tx.focus_visible());
        }
    }

    /// Whether fold `id` is still in the tree as it was, before it turns.
    pub(super) fn fold_waits(&self, id: &str) -> bool {
        self.folding.get(id) == Some(&None)
    }

    /// What fold `id` shows opened or shut: eases it from wherever it is now.
    pub(super) fn fold_flips(&mut self, id: &str, tx: &mut Tx) {
        match self.folding.get(id) {
            None => self.fold_mounts(id, tx),
            // Turning round: the turn gets a commit of its own, a frame later. With this one,
            // which may open a conversation, the close would count as already seen.
            Some(Some(_)) => self.fold_mounts(id, tx),
            // Back before it was shown: as it was.
            Some(None) => {
                self.folding.remove(id);
                tx.instant();
            }
        }
    }

    /// Fold `id`, in the tree as it was, opens or shuts in this commit.
    pub(super) fn fold_turns(&mut self, id: &str, tx: &mut Tx) {
        self.folding.insert(id.to_string(), Some(tx.clock()));
        settle(tx, id.to_string());
    }

    /// For a fold that is not in the tree yet: it mounts as it was and turns after that frame,
    /// since a fold that mounts is whole at once.
    pub(super) fn fold_mounts(&mut self, id: &str, tx: &mut Tx) {
        let id = id.to_string();
        self.folding.insert(id.clone(), None);
        // Rows and block change places unseen, so nothing may ease here.
        tx.instant();
        tx.after_presented(move |s: &mut State, outcome, tx: &mut Tx| {
            if matches!(outcome, PresentedOutcome::Discarded) {
                s.folding.remove(&id);
            } else if s.folding.get(&id) == Some(&None) {
                s.fold_turns(&id, tx);
                tx.animated();
            }
        });
    }
}

/// The fold of one row on its own, in section `section`.
pub(super) fn row_fold(section: &str, row: &str) -> String {
    format!("row:{section}:{row}")
}

/// Forgets fold `id` once `MEDIUM` has passed since it last turned, or at once when nothing is
/// shown any more (the window closed).
fn settle(tx: &mut Tx, id: String) {
    tx.after_presented(move |s: &mut State, outcome, tx: &mut Tx| {
        if matches!(outcome, PresentedOutcome::Discarded) {
            s.folding.remove(&id);
            s.kept_apart.remove(&id);
        } else if let Some(&Some(since)) = s.folding.get(&id) {
            // Rows change runs when a row's fold goes, which may only happen with its section
            // at rest.
            if tx.clock() - since < Motion::move_of(Motion::MEDIUM).as_secs_f64()
                || s.section_moving(&id)
            {
                settle(tx, id);
            } else {
                s.folding.remove(&id);
                tx.instant();
                // One frame on: Rune still holds the section's folds at a height in the last
                // frame of their ease, and would ease the rows that leave them.
                tx.after_presented(move |s: &mut State, _, tx: &mut Tx| {
                    tx.instant();
                    s.regroup(&id, tx);
                });
            }
        }
    });
}
