//! The focused message and the real keyboard focus: which one a screen reader is on, the Tab
//! into the row and when the message is let go.

use super::{Pane, Slot, State, keys, message_actions, right_click};
use rune::{KeyEvent, Tx};
use slack_core::shortcuts::{Chord, Key};

impl State {
    /// Closes the menu by a key or a pick: the row a key opened it from has the focus again.
    pub(super) fn close_menu_to_row(&mut self) {
        self.open.box_next = self.menu.take().is_some_and(|m| m.outlived);
        if let Some(back) = self.open.menu_return.take() {
            let pane = back.0;
            self.conv_ui_mut(pane).msg_focus = Some(back);
        }
    }

    /// The real focus entered or left the window's elements.
    pub(super) fn window_focus_within(&mut self, within: bool, tx: &mut Tx) {
        let changed = self.frame.real_focus != within;
        self.frame.real_focus = within;
        if self.open.msg_focus.is_none() {
            // A list's arrow cursor gives the reader up to the real focus.
            if changed && (self.view_ui.keyed || self.side_ui.keyed) {
                return;
            }
            return tx.live_only();
        }
        // Landed outside the message's row (F6 too): the message is let go.
        if within && !self.frame.focus_in_row && !self.overlay_open() {
            self.open.msg_focus = None;
        } else if !changed {
            tx.live_only();
        }
    }

    /// The real focus entered or left the focused message's row. Not let go for what the row
    /// opened over the window.
    pub(super) fn row_focus_within(&mut self, pane: Pane, within: bool, tx: &mut Tx) {
        self.frame.focus_in_row = within;
        if !within && tx.focused().is_some() && !self.overlay_open() {
            self.conv_ui_mut(pane).msg_focus = None;
        } else {
            tx.live_only();
        }
    }

    /// F6 (`back` with Shift) into the message list and out of it: a focused message is no
    /// element, so the toolkit cannot. It lands on the last one focused, else the newest in
    /// sight, so nothing scrolls. False: the toolkit's F6 does.
    pub(super) fn region_key(&mut self, back: bool, tx: &mut Tx) -> bool {
        if self.overlay_open() {
            return false;
        }
        let pane = self.pane(Slot::Channel);
        if tx.focused().is_none() && self.focused(pane).is_some_and(|(p, _)| p == pane) {
            if !back {
                self.leave_for_box(pane, tx);
                return true;
            }
            // The first region of a conversation's own window: the toolkit loops to the last.
            if !self.in_main() {
                return false;
            }
            // Back to the region before the messages: the toolkit would loop to the box.
            let before = match (self.sidebar_shown(), self.side_kind()) {
                (false, _) => "rail",
                (true, None) => "sidebar-rows",
                (true, Some(_)) => "sidebar-pane",
            };
            tx.focus_next_in(before, true);
            return true;
        }
        let enters = tx.focused_path().is_some_and(|p| {
            let in_box = p.contains("/main-pane/") && p.contains("/composer-");
            if back {
                in_box
            } else if !self.in_main() {
                // From the last region.
                p.contains("/inspector-pane/") || in_box && self.view.thread.is_none()
            } else {
                p.contains("/sidebar-pane/") || (!self.sidebar_shown() && p.contains("/rail/"))
            }
        });
        if !enters || !self.conversation_drawn() || self.files_tab(self.pane(Slot::Channel)) {
            return false;
        }
        let last = (self.conv_ui(pane).last_message.as_ref())
            .filter(|(channel, _)| self.conv(pane).selected.as_ref() == Some(channel))
            // Its row, when it is a hidden line of a run since.
            .and_then(|(_, ts)| {
                let rows = self.pane_info(pane)?.rows;
                let row = rows.iter().find(|m| m.holds(ts))?;
                self.message_in(pane, &row.ts).map(|m| m.ts.clone())
            });
        let Some(ts) = last.or_else(|| self.newest_in_sight(pane, |_| true)) else {
            return false;
        };
        self.focus_message(pane, &ts, tx);
        true
    }

    /// Tab and Shift+Tab from a focused message, while no element has the real focus: into the
    /// row (its toolbar first) and back to the message box. True when the key was one of them.
    pub(super) fn message_tab(&mut self, pane: Pane, ts: &str, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let shift = ev.mods.shift;
        let tab = Chord::pressed(false, false, false, shift, false, Key::Tab);
        if keys::chord(ev) != Some(tab) || tx.focused().is_some() {
            return false;
        }
        if shift {
            self.leave_for_box(pane, tx);
            return true;
        }
        // A run of join lines holds nothing to Tab into.
        if self.message_in(pane, ts).is_some_and(|m| m.run.is_some()) {
            self.leave_for_box(pane, tx);
            return true;
        }
        let toolbar = self
            .message_in(pane, ts)
            .and_then(|m| message_actions::toolbar_top(self, m, pane));
        let scope = match toolbar {
            Some(_) => format!("{}actions-{ts}", pane.prefix()),
            None => right_click::line_key(pane, ts),
        };
        tx.focus_next_in(scope, true);
        true
    }
}
