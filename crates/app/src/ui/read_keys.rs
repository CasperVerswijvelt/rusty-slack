//! What the read-state keys do (phase 5 T13): mark unread, mark all read, step through the
//! sidebar, jump to the "New" divider. They only send commands: what is unread and where each
//! key goes is decided in `slack-core`, and which key is which in its shortcut table.

use super::{Slot, State, jump};
use rune::Tx;
use slack_core::{
    ChannelTab, Command, NavDir, NavTarget, composer_key, first_unread_ts, next_row, next_unread,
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
    pub(super) fn mark_all_read_key(&mut self) -> bool {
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
    pub(super) fn step_sidebar(&mut self, dir: NavDir, unread: bool) -> bool {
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
    pub(super) fn scroll_to_divider(&mut self, tx: &mut Tx) -> bool {
        if self.files_tab(self.pane(Slot::Channel)) && !self.view_shown() && !self.pane_full() {
            // Its messages first: the scroll follows once they show.
            self.show_channel_tab(self.pane(Slot::Channel), ChannelTab::Messages);
            self.open.channel_ui.to_divider = true;
            return true;
        }
        self.scroll_shown_to_divider(tx)
    }

    /// [`State::scroll_to_divider`] with the messages on screen.
    pub(super) fn scroll_shown_to_divider(&mut self, tx: &mut Tx) -> bool {
        let Some(channel) = self
            .view
            .selected
            .clone()
            .filter(|_| self.conversation_visible())
        else {
            return false;
        };
        if let Some(ts) = first_unread_ts(&self.view) {
            let key = self.element_ts(self.pane(Slot::Channel), &ts);
            let (scope, key) = jump::centre_target(self.pane(Slot::Channel), &channel, &key);
            tx.scroll_center_unless_visible_in_instant(scope, key);
        }
        true
    }
}
