//! Saying a message that arrived on screen to a screen reader.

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
