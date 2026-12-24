//! The hold's rule, shared by the sidebar and the side lists: a row that was drawn and goes out
//! of sight stays drawn while its list keeps rows. What keeps them is each list's own; a row
//! that is let go folds away by itself.

use super::{State, folds::row_fold, motion::Motion};
use rune::Tx;
use std::collections::HashSet;

/// Of `after`'s rows out of sight, those that stay held: held `already`, or in sight in `before`
/// while the list keeps that row. A row is its id and whether it is out of sight.
pub(super) fn held<'a>(
    before: impl IntoIterator<Item = (&'a str, bool)>,
    after: impl IntoIterator<Item = (&'a str, bool)>,
    already: impl Fn(&str) -> bool,
    keeps: impl Fn(&str) -> bool,
) -> impl Iterator<Item = &'a str> {
    let in_sight: HashSet<&str> = (before.into_iter())
        .filter(|&(id, out)| !out && keeps(id))
        .map(|(id, _)| id)
        .collect();
    (after.into_iter())
        .filter(move |&(id, out)| out && (already(id) || in_sight.contains(id)))
        .map(|(id, _)| id)
}

impl State {
    /// The rows let go, as (section, row): each folds away.
    pub(super) fn fold_released<S: AsRef<str>>(
        &mut self,
        rows: impl IntoIterator<Item = (S, String)>,
        tx: &mut Tx,
    ) {
        for (section, row) in rows {
            if !Motion::reduced() {
                self.fold_flips(&row_fold(section.as_ref(), &row), tx);
            }
        }
    }
}
