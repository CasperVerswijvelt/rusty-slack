//! What is said to a screen reader unasked: a message that arrived on screen, a list's count.

use super::State;
use rune::{LiveRegion, Tx};

impl State {
    /// Takes what every workspace's core has to say and says the one on screen's. The rest is
    /// dropped, as is everything with the switch off: nothing is said later.
    pub(super) fn announce_messages(&mut self, tx: &mut Tx) {
        for (i, w) in self.workspaces.iter().enumerate() {
            let said = w.core.take_announcement();
            if let Some(text) = said.filter(|_| i == self.active && self.settings.announce_messages)
            {
                tx.announce(text, LiveRegion::Polite);
            }
        }
    }
}

/// Says what [`slack_core::ListCount::say`] answered, after what is being read.
pub(super) fn say_count(said: Option<String>, tx: &mut Tx) {
    if let Some(text) = said {
        tx.announce(text, LiveRegion::Polite);
    }
}
