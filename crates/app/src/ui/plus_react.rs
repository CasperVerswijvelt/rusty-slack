//! `+:emoji:` sent alone reacts to the latest message of the conversation or thread. What it
//! is and which message is latest is `slack-core`'s.

use super::{Pane, State, richtext_edit::empty_edit};
use rune::{LiveRegion, Tx};
use slack_core::{Command, Doc, plus_reaction, plus_reaction_said};

impl State {
    /// Takes the send of `doc` from box `id` of `pane` when it is a reaction and there is a
    /// message for it: the box is cleared as after a send.
    pub(super) fn plus_react(&mut self, pane: Pane, id: &str, doc: &Doc, tx: &mut Tx) -> bool {
        let Some(name) = plus_reaction(doc, &self.view.custom_emoji) else {
            return false;
        };
        let target = match pane {
            Pane::Channel => (self.view.selected.as_ref())
                .zip(self.view.latest_ts.as_ref())
                .map(|(c, ts)| (c.clone(), ts.clone(), &self.view.messages)),
            Pane::Thread => self.view.thread.as_ref().and_then(|t| {
                let ts = t.latest_ts.clone()?;
                Some((t.channel.clone(), ts, &t.rows))
            }),
        };
        let Some((channel, ts, rows)) = target else {
            return false;
        };
        let mine = |r: &slack_core::ReactionRow| r.mine && r.emoji.name == name;
        let already = (rows.iter()).any(|m| m.ts == ts && m.reactions.iter().any(mine));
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
