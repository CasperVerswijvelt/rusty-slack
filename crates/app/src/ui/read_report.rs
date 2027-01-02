//! Read reporting: what `Core` is told about what the window shows.

use super::*;
use slack_core::{NoticeCommand, Win};

impl State {
    /// The list reached or left its bottom.
    pub(super) fn list_at_bottom(&mut self, pane: Pane, at: bool) {
        self.conv_ui_mut(pane).at_bottom = Some(at);
        self.report_read(pane);
    }

    /// The window in turn came to the front, or left it.
    pub(super) fn window_focus(&mut self, focused: bool) {
        let win = self.win_id();
        let was = self.front;
        if focused {
            if self.in_main() {
                self.window_reopened();
                self.prefs_focused();
            }
            self.front = Some(win);
        } else if was == Some(win) {
            self.front = None;
        }
        self.frame.focused = focused;
        self.record_focus(focused);
        // Core first: it takes the reports below only from the window in front.
        self.sync_focus();
        // The window that was in front may hear of it later than this one.
        if let Some(was) = was.filter(|was| focused && *was != win) {
            self.in_turn_of(was, |s| {
                s.frame.focused = false;
                s.report_focus();
            });
        }
        self.report_focus();
        #[cfg(target_os = "macos")]
        self.in_turn_of(WinId::MAIN, State::update_app_menu);
    }

    fn report_focus(&mut self) {
        self.report_read(self.pane(Slot::Channel));
        // What came while away may be on screen already: no new rows report it.
        self.see_unread(self.pane(Slot::Channel));
    }

    /// Tells every core which of its windows is in front: the main one's only for the workspace
    /// it shows, so a hidden workspace's open conversation still notifies.
    pub(super) fn sync_focus(&self) {
        let main = self.main_active();
        for (i, w) in self.workspaces.iter().enumerate() {
            let front = match self.front {
                Some(WinId::MAIN) => (i == main).then_some(Win::Main),
                Some(id) => (w.ui.others.iter().chain([&w.ui.win]))
                    .find(|w| w.id == id)
                    .and_then(|w| w.channel.clone())
                    .map(Win::Conv),
                None => None,
            };
            if let Some(sent) = self.focus_sent.borrow_mut().as_mut() {
                sent.push((w.view.team_id.clone(), front.is_some()));
            }
            w.core.send(Command::WindowFocus(front));
        }
    }

    /// Tells `Core` whether the open conversation shows its newest message: only when that
    /// changes, and never "viewing" while the window is not focused (D9).
    pub(super) fn report_read(&mut self, pane: Pane) {
        self.report_seen(pane);
        self.report_thread_seen(self.pane(Slot::Thread));
        // A view covers the conversation: it is not seen.
        if self.taking_hidden || self.view_shown() {
            return;
        }
        let at_bottom = self.conv_ui(pane).at_bottom;
        let (Some(channel), Some(at)) = (self.conv(pane).selected.clone(), at_bottom) else {
            return;
        };
        let latest = self
            .conv(pane)
            .messages
            .iter()
            .rev()
            .find(|m| m.send_state == SendState::Sent)
            .map(|m| m.ts.clone());
        // Under a covering thread the channel is not seen: it reads as scrolled away.
        let viewing = at && self.frame.focused && self.conversation_visible();
        if viewing && latest.is_none() {
            return;
        }
        let state = (channel.clone(), viewing.then_some(latest).flatten());
        if self.conv_ui(pane).reported.as_ref() == Some(&state) {
            return;
        }
        self.conv_ui_mut(pane).reported = Some(state);
        self.command(if viewing {
            Command::ViewedLatest { channel }
        } else {
            Command::ScrolledAway { channel }
        });
    }

    /// Tells `Core` how far the open thread is seen: up to its newest reply at its bottom, else
    /// to the reply a jump flashed. Sent on a change, and again once focus returns.
    pub(super) fn report_thread_seen(&mut self, pane: Pane) {
        if self.taking_hidden {
            return;
        }
        let at_bottom = self.thread_at_bottom(pane);
        let v = self.conv(pane);
        let seen = (v.thread.as_ref().filter(|_| self.frame.focused)).and_then(|th| {
            let ts = match at_bottom {
                Some(true) => th.latest_ts.as_ref(),
                Some(false) => v.thread_highlight.as_ref(),
                None => (v.thread_highlight.as_ref()).or(th.latest_ts.as_ref()),
            };
            Some((th.channel.clone(), th.root_ts.clone(), ts?.clone()))
        });
        if self.conv_ui(pane).thread_seen_sent == seen {
            return;
        }
        self.conv_ui_mut(pane).thread_seen_sent = seen.clone();
        if let Some((channel, root, ts)) = seen {
            let seen = NoticeCommand::ThreadSeen { channel, root, ts };
            self.command(Command::Notices(seen));
        }
    }

    /// Tells `Core` which conversation is in the user's sight, wherever its list stands: none
    /// while the window is not focused or something covers it. Call when either may change.
    pub(super) fn report_seen(&mut self, pane: Pane) {
        // A hidden workspace was told when it left.
        if self.taking_hidden {
            return;
        }
        let in_sight = self.conversation_drawn() && self.frame.focused;
        let seen = self.conv(pane).selected.clone().filter(|_| in_sight);
        self.tell_seen(pane, seen);
    }

    /// Sent on a change only.
    pub(super) fn tell_seen(&mut self, pane: Pane, seen: Option<String>) {
        if self.conv_ui(pane).seen_sent != seen {
            self.conv_ui_mut(pane).seen_sent = seen.clone();
            self.command(Command::ConversationSeen(seen));
        }
    }

    /// Esc outside a field with text and with nothing open: marks the conversation read.
    pub(super) fn mark_read_on_esc(&mut self, pane: Pane) -> bool {
        let Some(channel) = self
            .conv(pane)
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
