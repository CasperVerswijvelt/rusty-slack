//! Spell check in the message boxes: the platform's checker through Rune, red lines and
//! suggestions on right-click. What it leaves alone is `slack-core`'s.

use rune::{Block, El, Mark, TextEdit};

/// `field` with spell check over the text of `edit`, unless `on` is off
/// (`Settings::spell_check`).
pub(super) fn checked(field: El, edit: &TextEdit, on: bool) -> El {
    if !on {
        return field;
    }
    let inline = edit
        .marks()
        .iter()
        .filter(|m| m.mark == Mark::Code)
        .map(|m| m.start..m.end);
    let blocks = edit
        .paragraphs()
        .into_iter()
        .filter(|p| p.block == Block::Code)
        .map(|p| p.range);
    field
        .spellcheck(true)
        .spellcheck_skip(slack_core::spell_skip(&edit.text, inline.chain(blocks)))
}
