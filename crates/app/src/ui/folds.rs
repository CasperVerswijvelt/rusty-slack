//! Folds on the move: sidebar sections (by section id) and Unreads groups (by conversation).
//! The rows of a shut fold exist only until it has closed, so a shut one costs nothing and a
//! screen reader finds none.
//!
//! Timed, not by Rune's completion callback: a fold that leaves the tree on the way (scrolled
//! out of a virtual list, a side list over the sidebar) never completes.

use super::{State, motion::Motion};
use rune::{PresentedOutcome, Tx};

impl State {
    pub(super) fn fold_moving(&self, id: &str) -> bool {
        self.folding.contains_key(id)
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

/// Forgets fold `id` once `MEDIUM` has passed since it last turned, or at once when nothing is
/// shown any more (the window closed).
fn settle(tx: &mut Tx, id: String) {
    tx.after_presented(move |s: &mut State, outcome, tx: &mut Tx| {
        if matches!(outcome, PresentedOutcome::Discarded) {
            s.folding.remove(&id);
        } else if let Some(&Some(since)) = s.folding.get(&id) {
            if tx.clock() - since < Motion::move_of(Motion::MEDIUM).as_secs_f64() {
                settle(tx, id);
            } else {
                s.folding.remove(&id);
                tx.instant();
            }
        }
    });
}
