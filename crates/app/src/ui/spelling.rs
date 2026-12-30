//! Spell check in the message boxes: the platform's checker through Rune, red lines and
//! suggestions on right-click. What it leaves alone is `slack-core`'s.

use super::State;
use rune::{Block, El, Mark, TextEdit};
use slack_core::spell_applied;

impl State {
    /// The installed dictionaries, asked of the system once. None on macOS, which finds each
    /// text's language itself.
    pub(super) fn read_spell_installed(&mut self) -> &[String] {
        self.spell_installed
            .get_or_insert_with(rune::spell::available_languages)
    }

    /// Hands the saved languages to the checker; none follows the system's.
    pub(super) fn apply_spell_languages(&mut self) {
        let saved = self.settings.spell_languages.clone();
        let chosen = if saved.is_empty() {
            saved
        } else {
            spell_applied(&saved, self.read_spell_installed())
        };
        rune::spell::set_languages(&chosen);
    }

    /// Saves the languages picked in Preferences and checks with them.
    pub(super) fn set_spell_languages(&mut self, languages: Vec<String>) {
        self.change_settings(|s| s.spell_languages = languages);
        self.apply_spell_languages();
    }

    /// Stands `installed` in for the system's dictionaries. For tests.
    #[cfg(feature = "test-support")]
    pub fn set_spell_installed(&mut self, installed: Vec<String>) {
        self.spell_installed = Some(installed);
    }
}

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
