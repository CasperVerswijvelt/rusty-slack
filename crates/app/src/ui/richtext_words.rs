//! Whether Rune dropped the pill of an unsupported element, so that saving an edit would send its
//! words as text and lose the element. The message edit and the scheduled edit both ask here.

use super::richtext_edit::{OTHER, OTHER_BLOCK, OTHER_LABEL};
use rune::TextEdit;
use std::cell::Cell;

/// What a field held when its box opened.
#[derive(Debug, Clone)]
pub(super) struct Opened {
    /// `[unsupported]` labels outside a pill (a message may say the word).
    strays: usize,
    /// The pills with words of their own.
    words: Vec<Worded>,
}

impl Opened {
    pub(super) fn of(edit: &TextEdit) -> Self {
        Self {
            strays: outside_pills(edit, OTHER_LABEL),
            words: worded(edit),
        }
    }

    /// The field changed; `typed`: by the keyboard. A pill's words typed out again after it
    /// went are the user's own.
    pub(super) fn observe(&mut self, edit: &TextEdit, typed: bool) {
        let caret = edit.range().1;
        for w in &mut self.words {
            let room = outside_pills(edit, &w.label).saturating_sub(w.strays);
            let here = typed
                && edit
                    .text
                    .get(..caret)
                    .is_some_and(|t| t.ends_with(&w.label));
            w.typed.set((w.typed.get() + usize::from(here)).min(room));
        }
    }

    /// Whether saving `edit` would lose an element.
    pub(super) fn lost(&self, edit: &TextEdit) -> bool {
        outside_pills(edit, OTHER_LABEL) > self.strays || lost_words(edit, &self.words)
    }

    /// The pills of `edit` were built again and may say other words (a date's "ago"): the ones
    /// still all there are looked for by their new words.
    pub(super) fn relabel(&mut self, edit: &TextEdit) {
        for w in &mut self.words {
            if pills_of(edit, &w.id) < w.pills {
                continue;
            }
            let Some((r, _)) = edit.pills().find(|(_, id)| *id == w.id) else {
                continue;
            };
            let label = &edit.text[r];
            if label != w.label {
                w.label = label.to_string();
                w.typed.set(0);
                w.strays = outside_pills(edit, label);
            }
        }
    }
}

/// The pills of unsupported elements with words of their own (a date, a fallback), one entry per
/// element.
#[derive(Debug, Clone)]
struct Worded {
    id: String,
    label: String,
    pills: usize,
    /// How often the words stood outside any pill.
    strays: usize,
    /// How often the user typed them since a pill of this element went.
    typed: Cell<usize>,
}

fn worded(edit: &TextEdit) -> Vec<Worded> {
    let mut all: Vec<Worded> = Vec::new();
    for (r, id) in edit.pills() {
        let label = &edit.text[r];
        let other = id.starts_with(OTHER) || id.starts_with(OTHER_BLOCK);
        if !other || label == OTHER_LABEL || all.iter().any(|w| w.id == id) {
            continue;
        }
        all.push(Worded {
            id: id.to_string(),
            label: label.to_string(),
            pills: pills_of(edit, id),
            strays: outside_pills(edit, label),
            typed: Cell::new(0),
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
/// typed beside the pill or typed again after it went, or a pill deleted whole, are no loss.
fn lost_words(edit: &TextEdit, opened: &[Worded]) -> bool {
    let mut lost = false;
    for w in opened {
        if pills_of(edit, &w.id) >= w.pills {
            // Forgotten here, on the frame: an undo that brings the pill back with the same
            // text reports no change.
            w.typed.set(0);
        } else {
            lost |= outside_pills(edit, &w.label) > w.strays + w.typed.get();
        }
    }
    lost
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Mark, MarkRange};

    /// "due " and the pill of one date saying `label`; `pill`: false leaves the words as text.
    fn field(label: &str, pill: bool) -> TextEdit {
        let text = format!("due {label}");
        let mark = MarkRange::new(4..text.len(), Mark::Pill(format!("{OTHER}{{}}")));
        TextEdit::from_parts(text, pill.then_some(mark).into_iter().collect(), Vec::new())
    }

    #[test]
    fn a_pill_built_again_is_looked_for_by_its_new_words() {
        let mut opened = Opened::of(&field("1 hour ago", true));
        opened.relabel(&field("2 hours ago", true));
        assert!(!opened.lost(&field("2 hours ago", true)));
        assert!(opened.lost(&field("2 hours ago", false)));
        // One already lost keeps the words it was lost as.
        let mut opened = Opened::of(&field("1 hour ago", true));
        opened.relabel(&field("1 hour ago", false));
        assert!(opened.lost(&field("1 hour ago", false)));
    }
}
