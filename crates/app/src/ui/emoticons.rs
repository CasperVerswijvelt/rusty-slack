//! Emoticons in the message boxes. Which words they are and what is sent is `slack-core`'s
//! (`emoticons`); this turns a typed one into its pill, and applies the setting to a send.

use super::{
    State,
    format_strip::Field,
    richtext_edit::{doc_from_edit, emoji_pill, styled_replace_with_pill},
};
use rune::{Block, InputCause, Mark, TextEdit, Tx};
use slack_core::{Doc, emoji_ref, emoticons, is_slash_command};
use std::ops::Range;

/// `doc` as it goes out, with the setting `on`.
pub(super) fn sent(on: bool, doc: Doc) -> Doc {
    if on { emoticons::sent(&doc) } else { doc }
}

/// The edit of `old`, saved as `doc`.
pub(super) fn edited(on: bool, old: &Doc, doc: Doc) -> Doc {
    if on {
        emoticons::edited(old, &doc)
    } else {
        doc
    }
}

/// A forward note.
pub(super) fn note(on: bool, text: &str) -> String {
    if on {
        emoticons::note(text)
    } else {
        text.to_string()
    }
}

impl State {
    /// Whitespace typed right after an emoticon turns it into the emoji, as its own undo
    /// step. Never from a paste, undo or a loaded draft.
    pub(super) fn typed_emoticon(&mut self, field: &Field, tx: &Tx) {
        let typed = matches!(
            tx.input_cause(),
            Some(InputCause::Typed | InputCause::ImeCommit | InputCause::LineBreak)
        );
        if !typed || !self.settings.emoticons {
            return;
        }
        let Some(edit) = self.field_mut(field) else {
            return;
        };
        let (a, b) = edit.range();
        let Some(before) = edit.text.get(..a).filter(|_| a == b) else {
            return;
        };
        let Some(space) = before.chars().next_back().filter(|c| c.is_whitespace()) else {
            return;
        };
        let space = space.len_utf8();
        let Some((range, name)) = emoticons::at_end(&before[..a - space]) else {
            return;
        };
        if !convertible(edit, &range) {
            return;
        }
        let (id, label) = emoji_pill(&emoji_ref(name));
        edit.undo_group(|e| {
            // Selected, so the pill takes the emoticon's style.
            e.set_selection(range.start, range.end);
            styled_replace_with_pill(e, range.clone(), id, &label);
            e.set_caret(range.start + label.len() + space);
        });
    }
}

/// Not in code, a link or a pill, and not on a slash command's line.
fn convertible(edit: &TextEdit, range: &Range<usize>) -> bool {
    let styled = edit.marks().iter().any(|m| {
        matches!(m.mark, Mark::Code | Mark::Link(_) | Mark::Pill(_))
            && m.start < range.end
            && range.start < m.end
    });
    let line = edit
        .paragraphs()
        .into_iter()
        .enumerate()
        .find(|(_, p)| p.range.start <= range.start && range.start <= p.range.end);
    let Some((n, line)) = line else {
        return false;
    };
    !styled && line.block != Block::Code && !(n == 0 && is_slash_command(&doc_from_edit(edit)))
}
