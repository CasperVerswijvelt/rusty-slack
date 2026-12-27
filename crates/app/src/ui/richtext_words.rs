//! An unsupported element whose pill shows words of its own (a date): whether Rune dropped the
//! pill, so that saving would send the words as text and lose the element.

use super::richtext_edit::{OTHER, OTHER_LABEL};
use rune::TextEdit;

/// The pills of unsupported elements with words of their own (a date), one entry per element.
#[derive(Debug, Clone)]
pub(super) struct Worded {
    id: String,
    label: String,
    pills: usize,
    /// How often the words stood outside any pill.
    strays: usize,
}

pub(super) fn worded(edit: &TextEdit) -> Vec<Worded> {
    let mut all: Vec<Worded> = Vec::new();
    for (r, id) in edit.pills() {
        let label = &edit.text[r];
        if !id.starts_with(OTHER) || label == OTHER_LABEL || all.iter().any(|w| w.id == id) {
            continue;
        }
        all.push(Worded {
            id: id.to_string(),
            label: label.to_string(),
            pills: pills_of(edit, id),
            strays: outside_pills(edit, label),
        });
    }
    all
}

fn pills_of(edit: &TextEdit, id: &str) -> usize {
    edit.pills().filter(|(_, i)| *i == id).count()
}

fn outside_pills(edit: &TextEdit, words: &str) -> usize {
    let pills: Vec<_> = edit.pills().map(|(r, _)| r).collect();
    let inside = |at: usize| {
        let end = at + words.len();
        pills.iter().any(|r| r.start <= at && end <= r.end)
    };
    let all = edit.text.match_indices(words);
    all.filter(|(at, _)| !inside(*at)).count()
}

/// Whether one of them became its words: fewer pills and the words more often as text. Words
/// typed beside the pill, or a pill deleted whole, are no loss.
pub(super) fn lost_words(edit: &TextEdit, opened: &[Worded]) -> bool {
    opened
        .iter()
        .any(|w| pills_of(edit, &w.id) < w.pills && outside_pills(edit, &w.label) > w.strays)
}
