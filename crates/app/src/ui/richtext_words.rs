//! Whether Rune dropped the pill of an unsupported element, so that saving an edit would send its
//! words as text and lose the element. The message edit and the scheduled edit both ask here.

use super::richtext_edit::{OTHER, OTHER_BLOCK, OTHER_LABEL};
use rune::{InputCause, TextEdit};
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

    /// The field changed by `cause`. Words that turn up outside a pill are the user's own when
    /// they were typed, not when they were pasted, dropped, redone or are a pill turned to text.
    pub(super) fn observe(&mut self, edit: &TextEdit, cause: Option<InputCause>) {
        use InputCause::{Drop, Other, Paste, Redo, Replace, Undo};
        for w in &mut self.words {
            let by_hand = match cause {
                Some(Paste | Drop | Redo | Replace | Other) => false,
                // Undo may bring back words that were never typed.
                Some(Undo) => !w.pasted.get(),
                _ => true,
            };
            w.note(edit, by_hand);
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
                w.strays = outside_pills(edit, label);
                w.forget(edit);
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
    /// As at the last change.
    last: Cell<Count>,
    /// How many of the words outside a pill the user did not type.
    foreign: Cell<usize>,
    /// Some of them never were typed, so an undo may bring those back.
    pasted: Cell<bool>,
}

#[derive(Debug, Clone, Copy, Default)]
struct Count {
    pills: usize,
    outside: usize,
}

impl Worded {
    fn count(&self, edit: &TextEdit) -> Count {
        Count {
            pills: pills_of(edit, &self.id),
            outside: outside_pills(edit, &self.label),
        }
    }

    /// The words that turned up outside a pill since the last look are not the user's own when
    /// `by_hand` is false or a pill went with them.
    fn note(&self, edit: &TextEdit, by_hand: bool) {
        let (now, last) = (self.count(edit), self.last.get());
        let mut foreign = self.foreign.get();
        if now.pills > last.pills {
            // A pill is back: the words it took with it are no longer outside.
            foreign = foreign.saturating_sub(last.outside.saturating_sub(now.outside));
        }
        let risen = now.outside.saturating_sub(last.outside);
        if risen > 0 && (!by_hand || now.pills < last.pills) {
            self.pasted.set(true);
            foreign += risen;
        }
        self.foreign
            .set(foreign.min(now.outside.saturating_sub(self.strays)));
        self.last.set(now);
    }

    fn forget(&self, edit: &TextEdit) {
        self.foreign.set(0);
        self.last.set(self.count(edit));
    }
}

fn worded(edit: &TextEdit) -> Vec<Worded> {
    let mut all: Vec<Worded> = Vec::new();
    for (r, id) in edit.pills() {
        let label = &edit.text[r];
        let other = id.starts_with(OTHER) || id.starts_with(OTHER_BLOCK);
        if !other || label == OTHER_LABEL || all.iter().any(|w| w.id == id) {
            continue;
        }
        let w = Worded {
            id: id.to_string(),
            label: label.to_string(),
            pills: pills_of(edit, id),
            strays: outside_pills(edit, label),
            last: Cell::default(),
            foreign: Cell::new(0),
            pasted: Cell::new(false),
        };
        w.forget(edit);
        all.push(w);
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

/// Whether one of them became its words: fewer pills, and words as text that nobody typed.
/// Words typed by hand, or a pill deleted whole, are no loss.
fn lost_words(edit: &TextEdit, opened: &[Worded]) -> bool {
    let mut lost = false;
    for w in opened {
        // Not every change is reported (a format button, words pasted over a pill that says the
        // same), so the frame looks too.
        let (now, last) = (w.count(edit), w.last.get());
        let turned = now.pills < last.pills && now.outside > last.outside;
        // Noted on the frame: an undo that brings the pill back with the same text reports no
        // change. A deletion is left for the next look, so a later paste still counts.
        if now.pills >= w.pills || turned {
            w.note(edit, true);
        }
        lost |= now.pills < w.pills && w.foreign.get() > 0;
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
