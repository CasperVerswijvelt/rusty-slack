//! `+:emoji:` sent alone reacts to the latest message of the conversation or thread. What it
//! is and which message is latest is `slack-core`'s.

use super::{Pane, Slot, State, richtext_edit::empty_edit};
use rune::{LiveRegion, Tx};
use slack_core::{
    Command, Doc, PLUS_NONE, PLUS_UNKNOWN, PlusTarget, plus_card_target, plus_reaction,
    plus_reaction_said, plus_target,
};

impl State {
    /// Takes the send of `doc` from box `id` of `pane` when it is a reaction. With a message
    /// for it the box is cleared as after a send, else its text stays.
    pub(super) fn plus_react(&mut self, pane: Pane, id: &str, doc: &Doc, tx: &mut Tx) -> bool {
        let Some(name) = plus_reaction(doc, &self.view.custom_emoji) else {
            return false;
        };
        let target = match pane.slot {
            Slot::Card(id) => match self.card_item(&self.view, id) {
                Some(item) => plus_card_target(&self.view, item, &name),
                None => PlusTarget::Nothing,
            },
            Slot::Channel | Slot::Thread => plus_target(&self.view, pane.is_thread(), &name),
        };
        let (channel, ts, already) = match target {
            PlusTarget::Nothing => {
                self.toast_on_screen(PLUS_NONE.into());
                return true;
            }
            PlusTarget::Older { ask } => {
                if ask {
                    self.command(Command::LoadOlder);
                }
                self.toast_on_screen(PLUS_UNKNOWN.into());
                return true;
            }
            PlusTarget::Unknown => {
                self.toast_on_screen(PLUS_UNKNOWN.into());
                return true;
            }
            PlusTarget::Message {
                channel,
                ts,
                already,
            } => (channel, ts, already),
        };
        tx.announce(plus_reaction_said(&name, already), LiveRegion::Polite);
        self.command(Command::AddReaction(channel, ts, name));
        let edit = self.composer_mut(id);
        let focused = edit.focused;
        *edit = empty_edit();
        edit.focused = focused;
        // The box's draft goes with its text.
        self.draft_edited(id);
        true
    }
}
