//! The counts of the lists under a field (the suggestions and the emoji picker say their own):
//! the one whose field has the keys is counted, said as the field takes them and as it changes.

use super::{State, announce::say_count};
use rune::{El, Tx};
use slack_core::ListNoun;

impl State {
    /// The list under the focused field: its rows, whether more may still come, what they are.
    fn field_list(&self) -> Option<(usize, bool, ListNoun)> {
        use ListNoun::{Results, Suggestions};
        let suggestions = |(n, pending)| (n, pending, Suggestions);
        let results = |(n, pending)| (n, pending, Results);
        (self.search_menu_listed().map(suggestions))
            .or_else(|| self.control_popover_listed().map(suggestions))
            .or_else(|| self.search_pick_listed().map(results))
            .or_else(|| self.files_pick_listed().map(results))
            .or_else(|| self.forward_listed().map(results))
            .or_else(|| self.new_message_listed().map(results))
            .or_else(|| self.add_people_listed().map(results))
            .or_else(|| self.browser_listed().map(results))
            .or_else(|| self.pref_pick_listed().map(results))
            .or_else(|| self.people_listed().map(results))
            .or_else(|| self.bulk_listed().map(results))
            .or_else(|| self.section_find_listed().map(results))
            .or_else(|| self.shortcuts_listed().map(results))
            .or_else(|| self.members_listed().map(results))
    }

    /// Call after anything that may change that list.
    pub(super) fn say_list_count(&mut self, tx: &mut Tx) {
        let list = self.field_list();
        let rows = list.map(|l| l.0);
        let pending = list.is_some_and(|l| l.1);
        let noun = list.map_or(ListNoun::Results, |l| l.2);
        if let Some(said) = self.list_count.say(rows, pending, noun) {
            self.say_words(said, tx);
        }
        self.say_gifs(tx);
    }

    /// Says `words` about a list, unasked.
    pub(super) fn say_words(&mut self, words: String, tx: &mut Tx) {
        #[cfg(feature = "test-support")]
        {
            self.list_said = Some(words.clone());
        }
        say_count(Some(words), tx);
    }

    /// A list's field took or lost the keys: its count is said anew.
    pub(super) fn list_focused(&mut self, focused: bool, tx: &mut Tx) {
        if focused {
            self.list_count = Default::default();
            if let Some(p) = &mut self.picker {
                p.gif_said = None;
            }
        }
        self.say_list_count(tx);
    }

    /// The last count said, for tests.
    #[cfg(feature = "test-support")]
    pub fn list_said(&self) -> Option<&str> {
        self.list_said.as_deref()
    }

    /// The last count said, forgotten: the next one seen is new. For tests.
    #[cfg(feature = "test-support")]
    pub fn take_list_said(&mut self) -> Option<String> {
        self.list_said.take()
    }
}

/// Wires the field of a list: `changed` runs at each change of its text, and the list's count is
/// said then and as the field takes the keys. A focus handler the field has already runs first.
pub(super) fn counted(field: El, changed: impl Fn(&mut State, &mut Tx) + 'static) -> El {
    field
        .chain_on_focus_change(|s: &mut State, focused: bool, tx: &mut Tx| {
            s.list_focused(focused, tx)
        })
        .on_input_change(move |s: &mut State, tx: &mut Tx| {
            changed(s, tx);
            s.say_list_count(tx);
        })
}
