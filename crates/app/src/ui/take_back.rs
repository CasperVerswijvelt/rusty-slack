//! Cmd+Z in an empty message box takes back the message just sent. Core decides which one, if
//! any (`slack_core`'s `take_back.rs`); here only what the box itself knows.

use super::State;
use super::pending_files::has_files;
use rune::Tx;
use slack_core::Command;

impl State {
    /// The Undo key in composer `id`. False, so the box undoes, while it holds or can undo
    /// anything.
    pub(super) fn take_back(&mut self, id: &str, tx: &Tx) -> bool {
        // A held key undoes the typing and stops there.
        if tx.key_repeat() {
            return false;
        }
        let bare = self
            .composers
            .get(id)
            .is_none_or(|e| e.text.is_empty() && e.preedit().is_none() && e.history_len().0 == 0);
        if !bare || has_files(&self.view, id) || !self.record_can_schedule(id, true) {
            return false;
        }
        self.command(Command::TakeBack(id.to_string()));
        true
    }

    /// Says what came back. In every workspace: a window of its own may show another than the
    /// main one does.
    pub(super) fn announce_taken_back(&mut self, tx: &mut Tx) {
        let main = self.active;
        for i in 0..self.workspaces.len() {
            self.at(i, |s| {
                let count = s.view.taken_back;
                if count > std::mem::replace(&mut s.taken_back, count) {
                    let win = s.news_window(i == main);
                    s.say_in(win, "Message taken back".into(), tx);
                }
            });
        }
    }
}
