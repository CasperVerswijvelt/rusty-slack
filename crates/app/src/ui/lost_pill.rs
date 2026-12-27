//! Notices that Rune dropped the pill of an element the field cannot edit (a join into a code
//! line, a cut and paste back) and left its label as text: saving would lose the element.

use super::richtext_edit::{OTHER, OTHER_BLOCK, OTHER_LABEL};
use rune::TextEdit;
use std::ops::Range;

/// The labels of the field's unsupported elements, and how often it says each outside a pill.
pub(super) struct Strays(Vec<(String, usize)>);

/// Taken when the field opens: a message may say such a label itself.
pub(super) fn stray_labels(edit: &TextEdit) -> Strays {
    let pills = pills(edit);
    let mut labels = vec![OTHER_LABEL];
    labels.extend(pills.iter().map(|r| &edit.text[r.clone()]));
    labels.sort_unstable();
    labels.dedup();
    let count = |l: &str| (l.to_string(), strays_of(edit, &pills, l));
    Strays(labels.into_iter().map(count).collect())
}

/// Whether the field says one of the labels more often than when it `opened`.
pub(super) fn lost_pill(edit: &TextEdit, opened: &Strays) -> bool {
    let pills = pills(edit);
    (opened.0.iter()).any(|(label, count)| strays_of(edit, &pills, label) > *count)
}

fn pills(edit: &TextEdit) -> Vec<Range<usize>> {
    edit.pills()
        .filter(|(_, id)| id.starts_with(OTHER) || id.starts_with(OTHER_BLOCK))
        .map(|(r, _)| r)
        .collect()
}

fn strays_of(edit: &TextEdit, pills: &[Range<usize>], label: &str) -> usize {
    let in_pill = |at: usize| {
        pills
            .iter()
            .any(|r| r.start <= at && at + label.len() <= r.end)
    };
    let found = edit.text.match_indices(label);
    found.filter(|(at, _)| !in_pill(*at)).count()
}
