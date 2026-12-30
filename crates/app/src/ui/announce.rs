//! What is said to a screen reader unasked: a message that arrived on screen, a failed send, a
//! list's count.

use super::{State, WinId};
use rune::{LiveRegion, Tx};

impl State {
    /// The focused message of the window in turn was deleted. Not an arrival: said whatever
    /// the switch says.
    pub(super) fn announce_deleted(&mut self, tx: &mut Tx) {
        if std::mem::take(&mut self.open.deleted_unsaid) {
            say("Message deleted", tx);
        }
    }

    /// Takes what every workspace's core has to say and says those of the ones on screen, each in
    /// one window. The rest is dropped, as are arriving messages with the switch off: nothing is
    /// said later.
    pub(super) fn announce_messages(&mut self, tx: &mut Tx) {
        for i in 0..self.workspaces.len() {
            let core = &self.workspaces[i].core;
            let failed = core.take_send_failure().map(String::from);
            let sent = core.take_files_sent().map(String::from);
            let said = core.take_announcement();
            let said = said.filter(|_| self.settings.announce_messages);
            let shown = i == self.active;
            if failed.is_none() && sent.is_none() && said.is_none() {
                continue;
            }
            let win = self.at(i, |s| s.news_window(shown));
            if shown || win != WinId::MAIN {
                for text in failed.into_iter().chain(sent).chain(said) {
                    self.say_in(win, text, tx);
                }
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
