//! What is said to a screen reader unasked: a message that arrived on screen, a failed send, a
//! list's count.

use super::State;
use rune::{LiveRegion, Tx};

impl State {
    /// The focused message of the window in turn was deleted. Not an arrival: said whatever
    /// the switch says.
    pub(super) fn announce_deleted(&mut self, tx: &mut Tx) {
        if std::mem::take(&mut self.open.deleted_unsaid) {
            say("Message deleted", tx);
        }
    }

    /// Takes what every workspace's core has to say and says the one on screen's. The rest is
    /// dropped, as are arriving messages with the switch off: nothing is said later.
    pub(super) fn announce_messages(&mut self, tx: &mut Tx) {
        for (i, w) in self.workspaces.iter().enumerate() {
            let failed = w.core.take_send_failure();
            if let Some(text) = failed.filter(|_| i == self.active) {
                tx.announce(text, LiveRegion::Polite);
            }
            let sent = w.core.take_files_sent();
            if let Some(text) = sent.filter(|_| i == self.active) {
                say(text, tx);
            }
            let said = w.core.take_announcement();
            if let Some(text) = said.filter(|_| i == self.active && self.settings.announce_messages)
            {
                tx.announce(text, LiveRegion::Polite);
            }
        }
    }
}

/// Says `text` after what is being read.
pub(super) fn say(text: impl Into<String>, tx: &mut Tx) {
    tx.announce(text.into(), LiveRegion::Polite);
}

/// Says what [`slack_core::ListCount::say`] answered, after what is being read.
pub(super) fn say_count(said: Option<String>, tx: &mut Tx) {
    if let Some(text) = said {
        tx.announce(text, LiveRegion::Polite);
    }
}
