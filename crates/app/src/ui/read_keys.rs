//! Read-state keys (phase 5 T13): mark unread, Shift+Esc, Option(+Shift)+Up/Down over the
//! sidebar, Cmd+[ and Cmd+] history, Cmd+J to the "New" divider. They only send commands:
//! what is unread and where each key goes is decided in `slack-core`.

use super::{Pane, State, jump};
use rune::{Key, KeyEvent, Tx};
use slack_core::{
    Command, NavDir, NavTarget, composer_key, first_unread_ts, next_row, next_unread,
};

impl State {
    /// Marks message `ts` of `channel` and every later one unread. Replies sit on their thread,
    /// not on the channel's read cursor, so the thread pane has no such action.
    pub(super) fn mark_unread(&mut self, channel: &str, ts: &str) {
        self.command(Command::MarkUnread {
            channel: channel.to_string(),
            ts: ts.to_string(),
        });
    }

    /// A composer holds text being typed, or the open edit has the focus.
    pub(super) fn typing_text(&self) -> bool {
        let channel = self.view.selected.clone();
        let thread = self
            .view
            .thread
            .as_ref()
            .map(|t| composer_key(&t.channel, Some(&t.root_ts)));
        self.edit_focused()
            || [channel, thread].iter().flatten().any(|id| {
                self.composers
                    .get(id)
                    .is_some_and(|c| c.focused && !c.text.is_empty())
            })
    }

    /// Shift+Esc: marks every conversation read ([`State::ask_mark_all`]). Not under a menu or modal, not while typing.
    fn mark_all_read_key(&mut self) -> bool {
        if self.overlay_open() || self.typing_text() {
            return false;
        }
        self.ask_mark_all();
        true
    }

    /// Where the sidebar keys start from: the view shown, else the open conversation.
    fn nav_current(&self) -> Option<NavTarget> {
        match &self.view.view {
            Some(data) => Some(NavTarget::View(data.kind)),
            None => self.view.selected.clone().map(NavTarget::Conversation),
        }
    }

    /// Option+Up/Down (`unread` false) and Option+Shift+Up/Down: opens the neighbour row.
    fn step_sidebar(&mut self, dir: NavDir, unread: bool) -> bool {
        if self.overlay_open() {
            return false;
        }
        let order = self.view.sidebar_order();
        let current = self.nav_current();
        let to = if unread {
            next_unread(&order, &self.view, current.as_ref(), dir)
        } else {
            next_row(&order, current.as_ref(), dir)
        };
        match to {
            Some(NavTarget::Conversation(id)) => self.command(Command::OpenChannel(id)),
            Some(NavTarget::View(kind)) => self.open_view(kind),
            // The sidebar order never holds the search page.
            Some(NavTarget::Search) | None => {}
        }
        true
    }

    /// Cmd+J: scrolls the open conversation to its "New" divider, at once and without the jump
    /// highlight (the divider already marks the place). Nothing without one.
    fn scroll_to_divider(&mut self, tx: &mut Tx) -> bool {
        let Some(channel) = self
            .view
            .selected
            .clone()
            .filter(|_| self.conversation_visible())
        else {
            return false;
        };
        if let Some(ts) = first_unread_ts(&self.view) {
            let (scope, key) = jump::row_target(Pane::Channel, &channel, &ts);
            tx.scroll_center_unless_visible_in_instant(scope, key);
        }
        true
    }

    /// The read-state keys that work whatever has focus. False: not one of them.
    pub(super) fn read_state_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let m = ev.mods;
        if ev.key == Key::Escape && m.shift && !m.cmd && !m.alt && !m.ctrl {
            return self.mark_all_read_key();
        }
        if m.alt && !m.cmd && !m.ctrl && matches!(ev.key, Key::Up | Key::Down) {
            let dir = if ev.key == Key::Up {
                NavDir::Up
            } else {
                NavDir::Down
            };
            return self.step_sidebar(dir, m.shift);
        }
        if m.alt && matches!(ev.key, Key::Left | Key::Right) && !self.modal_open() {
            // Alt+Left and Alt+Right step history off macOS; on macOS they move the caret.
            return self.nav_key(ev);
        }
        if !super::keys::primary(m) || m.shift || self.modal_open() {
            return false;
        }
        if ev.is_command('[') || ev.is_command(']') {
            self.nav_key(ev)
        } else if ev.is_command('j') {
            self.scroll_to_divider(tx)
        } else {
            false
        }
    }
}
