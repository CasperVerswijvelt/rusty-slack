//! Read reporting: what `Core` is told about what the window shows.

use super::*;

impl State {
    /// The list reached or left its bottom.
    pub(super) fn list_at_bottom(&mut self, at: bool) {
        self.at_bottom = Some(at);
        self.report_read();
    }

    pub(super) fn window_focus(&mut self, focused: bool) {
        self.window_focused = focused;
        if focused {
            self.window_reopened();
            self.prefs_focused();
        }
        self.sync_focus();
        self.report_read();
        // What came while away may be on screen already: no new rows report it.
        self.see_unread();
    }

    /// Tells every core whether the window shows it: only the active workspace's core counts as
    /// focused, so a hidden workspace's open conversation still notifies.
    pub(super) fn sync_focus(&self) {
        for (i, w) in self.workspaces.iter().enumerate() {
            let shown = self.window_focused && i == self.active;
            if let Some(sent) = self.focus_sent.borrow_mut().as_mut() {
                sent.push((w.view.team_id.clone(), shown));
            }
            w.core.send(Command::WindowFocus(shown));
        }
    }

    /// Tells `Core` whether the open conversation shows its newest message: only when that
    /// changes, and never "viewing" while the window is not focused (D9).
    pub(super) fn report_read(&mut self) {
        self.report_seen();
        // A view covers the conversation: it is not seen.
        if self.taking_hidden || self.view_shown() {
            return;
        }
        let (Some(channel), Some(at)) = (self.view.selected.clone(), self.at_bottom) else {
            return;
        };
        let latest = self
            .view
            .messages
            .iter()
            .rev()
            .find(|m| m.send_state == SendState::Sent)
            .map(|m| m.ts.clone());
        // Under a covering thread the channel is not seen: it reads as scrolled away.
        let viewing = at && self.window_focused && self.conversation_visible();
        if viewing && latest.is_none() {
            return;
        }
        let state = (channel.clone(), viewing.then_some(latest).flatten());
        if self.reported.as_ref() == Some(&state) {
            return;
        }
        self.reported = Some(state);
        self.command(if viewing {
            Command::ViewedLatest { channel }
        } else {
            Command::ScrolledAway { channel }
        });
    }

    /// Tells `Core` which conversation is in the user's sight, wherever its list stands: none
    /// while the window is not focused or something covers it. Call when either may change.
    pub(super) fn report_seen(&mut self) {
        // A hidden workspace was told when it left.
        if self.taking_hidden {
            return;
        }
        let covered = !self.conversation_visible()
            || self.view.search.is_some()
            || self.new_msg.is_some()
            || !self.window_focused;
        let seen = self.view.selected.clone().filter(|_| !covered);
        self.tell_seen(seen);
    }

    /// Sent on a change only.
    pub(super) fn tell_seen(&mut self, seen: Option<String>) {
        if self.seen_sent != seen {
            self.seen_sent = seen.clone();
            self.command(Command::ConversationSeen(seen));
        }
    }

    /// Esc outside a field with text and with nothing open: marks the conversation read.
    pub(super) fn mark_read_on_esc(&mut self) -> bool {
        let Some(channel) = self
            .view
            .selected
            .clone()
            .filter(|_| self.conversation_visible())
        else {
            return false;
        };
        if self.typing_text() || self.overlay_open() {
            return false;
        }
        self.command(Command::MarkRead { channel });
        true
    }
}
