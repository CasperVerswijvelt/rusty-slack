//! What the tests' `settle` asks of the state. Compiled for tests only.

use super::workspace::Workspace;
use super::*;
use std::time::Duration;

impl State {
    /// Waits until every core is idle ([`Core::settle_for_test`]).
    pub fn settle_cores(&self, limit: Duration) {
        for w in &self.workspaces {
            w.core.settle_for_test(limit);
        }
    }

    /// How many commands the cores were sent.
    pub fn commands_sent(&self) -> u64 {
        self.workspaces.iter().map(|w| w.core.sent_count()).sum()
    }

    /// A core woke the window since its view was last taken. Not one whose view a test changed
    /// ([`State::edit_view`], [`State::publish_view`]): that stays until [`State::refresh`].
    pub fn has_news(&self) -> bool {
        let news = |w: &Workspace| !w.faked && w.core.wakes() != w.taken_wakes;
        !self.core_held && self.workspaces.iter().any(news)
    }

    /// The wake-up of the window, but for the views a test changed.
    pub fn take_news(&mut self, tx: &mut Tx) {
        self.wake_taking(tx, false, |s| s.refresh_where(|w| !w.faked));
    }
}
