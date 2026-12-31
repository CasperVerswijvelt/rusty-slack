//! Keyboard routing: the focused-message keys, the global keys and `on_key`.

use super::announce::say;
use super::edit_flow::Return;
use super::menu::Anchor;
use super::theme::MENU_GAP;
use super::workspace_menu::WhichMenu;
use super::{Pane, Slot, State, emoji_picker, files, saving, window};
use rune::{Key, KeyEvent, Mods, PhysicalKeyCode, Tx};
use rune_kit::Placement;
use slack_core::UpArrow;
use slack_core::shortcuts::{
    self, Action, BoxAction, Chord, MessageAction, Platform, Scope, WindowAction,
};
use slack_core::{
    ActivityFilter, DetailsTab, MenuOpen, NavDir, RailKey, RailTab, Settings, ViewKind,
};

/// `ev` as a chord of the shortcut table; `None` for a key no chord holds. A character comes as
/// typed text, or as `Key::Command` with a modifier: text typed with Cmd (AltGr) is neither.
pub(super) fn chord(ev: &KeyEvent) -> Option<Chord> {
    use shortcuts::Key as K;
    let m = ev.mods;
    let one = |c: char| K::Char(c.to_lowercase().next().unwrap_or(c));
    let key = match &ev.key {
        Key::Command(c) if m.cmd || m.ctrl || m.alt || m.logo => one(*c),
        Key::Text(t) if !m.cmd => {
            let mut chars = t.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) => one(c),
                _ => return None,
            }
        }
        Key::Up => K::Up,
        Key::Down => K::Down,
        Key::Left => K::Left,
        Key::Right => K::Right,
        Key::Enter => K::Enter,
        Key::Escape => K::Esc,
        Key::Tab => K::Tab,
        Key::Delete => K::Delete,
        Key::Backspace => K::Backspace,
        Key::PageUp => K::PageUp,
        Key::PageDown => K::PageDown,
        Key::Home => K::Home,
        Key::End => K::End,
        Key::Function(n) => K::F(*n),
        _ => return None,
    };
    Some(Chord::pressed(m.cmd, m.ctrl, m.alt, m.shift, m.logo, key))
}

/// Held in a click that opens a conversation in its own window: Cmd, off macOS Ctrl.
pub(super) const NEW_WINDOW_CLICK: Mods = Mods::CMD;

/// The digit of a number row key; the numpad has its own.
fn row_digit(key: PhysicalKeyCode) -> Option<u8> {
    use PhysicalKeyCode as P;
    [
        P::Digit0,
        P::Digit1,
        P::Digit2,
        P::Digit3,
        P::Digit4,
        P::Digit5,
        P::Digit6,
        P::Digit7,
        P::Digit8,
        P::Digit9,
    ]
    .iter()
    .zip(0..)
    .find_map(|(k, digit)| (*k == key).then_some(digit))
}

/// [`chord`] with the keys a layout hides behind another character read by their place
/// (`physical`): the key of US "\\" reacts, the number row gives its digits
/// (`shortcuts::by_digit_key`, with `base`, the key's unmodified character), and in a message box
/// the 7 key is the numbered list, though German and Nordic layouts type "/" with it.
fn placed(
    ev: &KeyEvent,
    physical: Option<PhysicalKeyCode>,
    base: Option<char>,
    in_box: bool,
) -> Option<Chord> {
    let mut c = chord(ev)?;
    if ev.mods.cmd && ev.mods.shift {
        match physical {
            Some(PhysicalKeyCode::Backslash) => c.key = shortcuts::Key::Char('\\'),
            Some(PhysicalKeyCode::Digit7) if in_box => c.key = shortcuts::Key::Char('7'),
            _ => {}
        }
    }
    Some(match physical.and_then(row_digit) {
        Some(digit) => shortcuts::by_digit_key(Platform::here(), c, digit, base),
        None => c,
    })
}

/// A text field's own Copy or Cut, which the table does not list.
pub(super) fn writes_clipboard(ev: &KeyEvent) -> bool {
    chord(ev).is_some_and(|c| {
        matches!(c.key, shortcuts::Key::Char('c' | 'x')) && (ev.mods.cmd || ev.mods.ctrl)
    })
}

fn find(ev: &KeyEvent, scope: Scope) -> Option<Action> {
    shortcuts::find(Platform::here(), scope, chord(ev)?)
}

/// What `ev` does in a focused message box; `tx` knows the key's place.
pub(super) fn box_action(ev: &KeyEvent, tx: &Tx) -> Option<BoxAction> {
    box_action_up(ev, tx, UpArrow::default())
}

/// [`box_action`] with the Up setting, for the composer: the one box where Up does something.
pub(super) fn box_action_up(ev: &KeyEvent, tx: &Tx, up: UpArrow) -> Option<BoxAction> {
    let chord = placed(ev, tx.physical_key(), tx.key_base(), true)?;
    shortcuts::box_action(Platform::here(), chord, up)
}

pub(super) fn window_action(ev: &KeyEvent) -> Option<WindowAction> {
    match find(ev, Scope::Window)? {
        Action::Window(a) => Some(a),
        _ => None,
    }
}

impl State {
    /// A key while a message has the focus. Keys that do not apply do nothing.
    fn message_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let Some((pane, ts)) = self
            .focused(self.pane(Slot::Channel))
            .map(|(pane, ts)| (pane, ts.to_string()))
        else {
            return false;
        };
        if self.message_tab(pane, &ts, ev, tx) {
            return true;
        }
        let menu_key = (ev.key == Key::ContextMenu && ev.mods == Mods::NONE)
            || (ev.key == Key::Function(10) && ev.mods == Mods::SHIFT);
        if menu_key {
            self.menu_of_focused_row(pane, &ts);
            return true;
        }
        let Some(Action::Message(action)) = find(ev, Scope::Message) else {
            return false;
        };
        self.message_action(action, pane, &ts, tx);
        true
    }

    /// What `action` does to message `ts` of `pane`: its key and the row's named action.
    pub(super) fn message_action(
        &mut self,
        action: MessageAction,
        pane: Pane,
        ts: &str,
        tx: &mut Tx,
    ) {
        if pane.is_card() && self.card_move(action, pane, ts, tx) {
            return;
        }
        let Some(p) = self.pane_info(pane) else {
            return;
        };
        let (prev, next) = slack_core::message_neighbours(p.rows, ts);
        let (prev, next) = (prev.map(str::to_string), next.map(str::to_string));
        let channel = p.channel.to_string();
        let row = self.message_in(pane, ts);
        let own = row.is_some_and(|m| m.is_own);
        // A run of join lines is many messages: only the keys that move apply.
        let moves = matches!(
            action,
            MessageAction::Previous
                | MessageAction::Next
                | MessageAction::Leave
                | MessageAction::First
                | MessageAction::Last
                | MessageAction::PageUp
                | MessageAction::PageDown
                | MessageAction::PreviousDay
                | MessageAction::NextDay
                | MessageAction::LeaveThread
        );
        if !moves && row.is_some_and(|m| m.run.is_some()) {
            return;
        }
        let ts = ts.to_string();
        match action {
            MessageAction::Previous => {
                if let Some(prev) = prev {
                    self.focus_message(pane, &prev, tx);
                }
            }
            MessageAction::Next => match next {
                Some(next) => self.focus_message(pane, &next, tx),
                None => self.leave_for_box(pane, tx),
            },
            MessageAction::Leave => self.leave_for_box(pane, tx),
            MessageAction::First
            | MessageAction::Last
            | MessageAction::PageUp
            | MessageAction::PageDown
            | MessageAction::PreviousDay
            | MessageAction::NextDay => self.focus_far(action, pane, &ts, tx),
            MessageAction::LeaveThread => {
                if pane.is_thread() {
                    self.leave_thread(tx);
                }
            }
            MessageAction::Delete => {
                if own {
                    self.ask_delete(pane, channel, ts, tx);
                }
            }
            MessageAction::Edit => {
                if own {
                    self.start_edit(pane, &ts, tx);
                }
            }
            MessageAction::React if !self.messages_change(pane) => {}
            MessageAction::React => {
                let target = emoji_picker::Target::Message {
                    pane,
                    ts: ts.clone(),
                };
                self.open_picker(target, format!("{}react-{ts}", pane.prefix()), tx);
            }
            MessageAction::Save => {
                let saved = self.is_saved(pane, &ts);
                self.toggle_save(&channel, &ts, saved);
            }
            MessageAction::Pin => self.toggle_pin(pane, &ts),
            MessageAction::DownloadAll => {
                let command = self
                    .message_in(pane, &ts)
                    .and_then(|m| files::download_all(self, m, pane));
                if let Some(Some(command)) = command {
                    self.command(command);
                }
            }
            MessageAction::Forward => self.open_forward(pane, &ts, tx),
            MessageAction::MarkUnread => {
                if pane.is_channel() {
                    self.mark_unread(&channel, &ts);
                }
            }
            MessageAction::Remind => {
                self.conv_ui_mut(pane).msg_focus = None;
                let menu = saving::remind_menu(self, pane, &channel, &ts);
                self.open_menu(menu);
            }
            MessageAction::OpenThread => {
                // Replies have no thread of their own: T does nothing in the thread pane.
                if !pane.is_thread() {
                    // A card opens its own thread. A broadcast reply opens its parent's thread.
                    let root = self
                        .message_in(pane, &ts)
                        .map_or(ts, |m| m.thread_root().to_string());
                    if pane.is_card() {
                        self.open_card_box(pane, tx);
                    } else {
                        self.open_thread(pane, &root);
                    }
                }
            }
        }
    }
}

impl State {
    /// The menu key and Shift+F10: the More menu of the focused row. A run of join lines has none.
    fn menu_of_focused_row(&mut self, pane: Pane, ts: &str) {
        if self.message_in(pane, ts).is_none_or(|m| m.run.is_some()) {
            return;
        }
        let anchor = Anchor::Element {
            key: super::right_click::line_key(pane, ts),
            placement: Placement::BottomStart,
            gap: MENU_GAP,
        };
        let back = self.conv_ui(pane).msg_focus.clone();
        self.open_message_menu(pane, ts, anchor, None);
        self.open.menu_return = back;
    }

    /// Home, End and the page and day keys: the focus goes further than a neighbour.
    fn focus_far(&mut self, action: MessageAction, pane: Pane, ts: &str, tx: &mut Tx) {
        // The newest message of a jumped window is not loaded: End goes and gets it.
        if action == MessageAction::Last && self.latest_on_end(pane) {
            return;
        }
        let shown = self.conv_ui(pane).shown(pane.slot);
        let Some(rows) = self.pane_info(pane).map(|p| p.rows) else {
            return;
        };
        // Rows, not messages: a run's row is in sight once, with all of its ts.
        let in_sight = rows.iter().filter(|m| shown.contains(&m.ts)).count();
        let to = match action {
            MessageAction::First => slack_core::oldest_message(rows),
            MessageAction::Last => slack_core::newest_message(rows),
            MessageAction::PageUp => slack_core::page_neighbour(rows, ts, in_sight, false),
            MessageAction::PageDown => slack_core::page_neighbour(rows, ts, in_sight, true),
            MessageAction::PreviousDay => slack_core::day_neighbour(rows, ts, false),
            MessageAction::NextDay => slack_core::day_neighbour(rows, ts, true),
            _ => None,
        };
        if let Some(to) = to.map(str::to_string) {
            self.focus_message(pane, &to, tx);
        }
    }

    /// Left on a message of the thread pane: the thread's message in the channel takes the
    /// focus, or the channel's box (or the bar in its place) while it is not loaded. A pane that
    /// covers the channel closes; nothing happens while the thread's channel is not the one
    /// behind it.
    fn leave_thread(&mut self, tx: &mut Tx) {
        let Some(thread) = &self.view.thread else {
            return;
        };
        let (channel, root) = (thread.channel.clone(), thread.root_ts.clone());
        let behind = self.view.selected.as_deref() == Some(channel.as_str());
        if !behind
            || self.window_thread().is_some()
            || self.view_shown()
            || self.files_tab(self.pane(Slot::Channel))
        {
            return;
        }
        if self.thread_full() {
            self.close_thread();
        }
        if self.message_in(self.pane(Slot::Channel), &root).is_some() {
            self.focus_message(self.pane(Slot::Channel), &root, tx);
        } else {
            self.leave_for_box(self.pane(Slot::Channel), tx);
        }
    }

    /// The message box (or the New message To field) with the focus.
    fn focused_box(&self) -> Option<Return> {
        let focused = |pane| self.composer_of(pane).is_some_and(|c| c.focused);
        if self.edit_focused() {
            Some(Return::Edit)
        } else if let Some(n) = self
            .new_msg
            .as_ref()
            .filter(|n| n.to_focused() || n.text.focused)
        {
            Some(if n.to_focused() {
                Return::To
            } else {
                Return::Composer(self.pane(Slot::Channel))
            })
        } else {
            self.box_panes()
                .into_iter()
                .rev()
                .find(|p| focused(*p))
                .map(Return::Composer)
        }
    }

    /// A field that writes a message has the focus.
    fn writing(&self) -> bool {
        matches!(self.focused_box(), Some(Return::Composer(_) | Return::Edit))
            || self.scheduled_edit.as_ref().is_some_and(|e| e.edit.focused)
    }

    /// The newest message of `pane`'s list that is in sight and can take a reaction.
    pub(super) fn newest_in_sight(
        &self,
        pane: Pane,
        fits: impl Fn(&slack_core::MessageRow) -> bool,
    ) -> Option<String> {
        if pane.is_channel() && !self.conversation_drawn() {
            return None;
        }
        // A card is short: all its rows count.
        let card = match pane.is_card() {
            true => self.pane_info(pane).map(|p| p.rows),
            false => None,
        };
        let card: Vec<String> = card.into_iter().flatten().map(|m| m.ts.clone()).collect();
        let shown = match pane.is_card() {
            true => &card[..],
            false => self.conv_ui(pane).shown(pane.slot),
        };
        // The row being edited has no toolbar to hang the picker from.
        let edited =
            |ts: &str| (self.editing.as_ref()).is_some_and(|e| e.pane == pane && e.ts == ts);
        shown
            .iter()
            .rev()
            .find(|ts| self.message_in(pane, ts).is_some_and(&fits) && !edited(ts))
            .cloned()
    }

    /// Cmd+Shift+\: the emoji picker for reacting to the focused message, else to the newest
    /// one in sight in the pane with the focus. False when there is none.
    fn react_key(&mut self, tx: &mut Tx) -> bool {
        if self.overlay_open() || self.search.field.focused {
            return false;
        }
        let back = self.focused_box();
        let focused = self
            .focused(self.pane(Slot::Channel))
            .map(|(pane, ts)| (pane, ts.to_string()));
        let found = focused.or_else(|| {
            let in_thread = self.thread_full()
                || self.open.composer_within == Some(self.pane(Slot::Thread))
                || match back {
                    Some(Return::Composer(pane)) => pane.is_thread(),
                    Some(Return::Edit) => self.editing.as_ref().is_some_and(|e| e.pane.is_thread()),
                    _ => false,
                };
            let pane = match back {
                Some(Return::Composer(card)) if card.is_card() => card,
                _ if in_thread => self.pane(Slot::Thread),
                _ => self.pane(Slot::Channel),
            };
            self.newest_in_sight(pane, |m| m.run.is_none())
                .map(|ts| (pane, ts))
        });
        let single = |pane, ts: &str| self.message_in(pane, ts).is_some_and(|m| m.run.is_none());
        let found = found.filter(|(pane, ts)| single(*pane, ts));
        let Some((pane, ts)) = found.filter(|(pane, _)| self.messages_change(*pane)) else {
            return false;
        };
        let anchor = format!("{}react-{ts}", pane.prefix());
        self.open_picker(emoji_picker::Target::Message { pane, ts }, anchor, tx);
        if let Some(p) = &mut self.picker {
            p.back = back;
        }
        true
    }

    /// Cmd+Shift+S. The search menu and the profile menu give way to it; false when something
    /// else is open over the window.
    fn toggle_workspace_menu(&mut self, tx: &mut Tx) -> bool {
        if self.rail_menu == Some(WhichMenu::Workspace) {
            self.rail_menu = None;
            return true;
        }
        if self.rail_menu.is_none() {
            if self.shows_signin() || self.overlay_open() {
                return false;
            }
            self.open.msg_focus = None;
            if self.search_menu_open() {
                self.close_menu(tx);
            }
        }
        self.rail_menu = Some(WhichMenu::Workspace);
        true
    }

    /// Ctrl+PageUp and Ctrl+PageDown: the rail's previous or next view.
    fn step_rail_tab(&mut self, forward: bool) -> bool {
        let from = RailTab::of(self.view_kind(), self.side_kind());
        let to = slack_core::step_tab(&self.settings, from, forward);
        unless_modal(self, |s| s.open_view(to.view()))
    }
}

/// Cmd+. closes the thread pane.
pub(super) fn hide_right_sidebar(s: &mut State, ev: &KeyEvent) -> bool {
    window_action(ev) == Some(WindowAction::HideRightPane) && s.close_right_pane()
}

/// The window's chords of the shortcut table. They work whatever has focus, but for those a
/// text field keeps ([`shortcuts::field_takes`]).
pub(super) fn global_keys(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let handled = global_keys_inner(s, ev, tx);
    s.blur_if_search_closed(tx);
    handled
}

fn global_keys_inner(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    use WindowAction as W;
    if s.menu_key(ev, tx) {
        return true;
    }
    if ev.key == Key::Function(6) && (ev.mods == Mods::NONE || ev.mods == Mods::SHIFT) {
        return s.region_key(ev.mods.shift, tx);
    }
    let pressed = placed(ev, tx.physical_key(), tx.key_base(), s.writing());
    let found = pressed.and_then(|c| shortcuts::find(Platform::here(), Scope::Window, c));
    let Some(Action::Window(action)) = found else {
        return false;
    };
    if tx.text_focused() && pressed.is_some_and(|c| shortcuts::field_takes(Platform::here(), c)) {
        return false;
    }
    let digit = match pressed.map(|c| c.key) {
        Some(shortcuts::Key::Char(c)) => c.to_digit(10).and_then(|d| u8::try_from(d).ok()),
        _ => None,
    };
    if s.in_main() || action.in_conversation_window() {
        return run(s, action, digit, tx);
    }
    // There is no sidebar here.
    if action == W::ToggleSidebar || s.modal_open() {
        return false;
    }
    let act = move |s: &mut State, tx: &mut Tx| {
        run(s, action, digit, tx);
    };
    if action.picks_workspace() {
        s.raise_main(act);
    } else {
        s.hand_to_main(act);
    }
    true
}

/// Does `action`, with the `digit` of its key.
pub(super) fn run(s: &mut State, action: WindowAction, digit: Option<u8>, tx: &mut Tx) -> bool {
    use WindowAction as W;
    if acts_behind_list(action) {
        s.close_list_for_key();
    }
    match action {
        W::UnreadSummary => {
            let views = s.workspaces.iter().map(|w| &*w.view);
            say(slack_core::unread_summary(views), tx);
            true
        }
        W::NextWorkspace => !s.modal_open() && s.rail_key(RailKey::Next, tx),
        W::PreviousWorkspace => !s.modal_open() && s.rail_key(RailKey::Prev, tx),
        W::Workspace => match digit {
            Some(n) => !s.modal_open() && s.rail_key(RailKey::Number(n), tx),
            None => false,
        },
        // Home changes something only while a view or a side list shows.
        W::Home => unless_modal(s, |s| {
            if s.view_shown() || s.side_kind().is_some() {
                s.open_view(ViewKind::Home);
            }
        }),
        W::More => unless_modal(s, State::open_more_menu),
        W::MarkAllRead => s.mark_all_read_key(),
        W::PreviousConversation => s.step_sidebar(NavDir::Up, false),
        W::NextConversation => s.step_sidebar(NavDir::Down, false),
        W::PreviousUnread => s.step_sidebar(NavDir::Up, true),
        W::NextUnread => s.step_sidebar(NavDir::Down, true),
        W::Back => unless_modal(s, |s| s.nav_step(false)),
        W::Forward => unless_modal(s, |s| s.nav_step(true)),
        W::NewMessages => !s.modal_open() && s.scroll_to_divider(tx),
        W::SearchHere => s.focus_search(true, MenuOpen::Click, tx),
        W::Search => s.focus_search(false, MenuOpen::Click, tx),
        W::SearchMenu => s.focus_search(false, MenuOpen::Shortcut, tx),
        W::NewMessage => unless_modal(s, |s| s.open_new_message(tx)),
        W::Upload => s.upload_key_pressed(tx),
        W::SetStatus => unless_modal(s, |s| s.open_status_modal(tx)),
        W::UndoToast => s.undo_toast(),
        W::Details => {
            s.open_details(DetailsTab::About);
            true
        }
        W::BrowseChannels => unless_modal(s, |s| s.open_browser(tx)),
        W::People => unless_modal(s, |s| s.open_people(tx)),
        W::Unreads => unless_modal(s, |s| s.open_view(ViewKind::Unreads)),
        W::Threads => unless_modal(s, |s| s.open_view(ViewKind::Threads)),
        W::Dms => unless_modal(s, |s| s.open_view(ViewKind::Dms)),
        W::Activity => unless_modal(s, |s| s.open_view(ViewKind::Activity(ActivityFilter::All))),
        W::Preferences => {
            s.open_prefs();
            true
        }
        W::ZoomIn => zoom(s, tx, Settings::zoom_in),
        W::ZoomOut => zoom(s, tx, Settings::zoom_out),
        W::ZoomReset => zoom(s, tx, Settings::zoom_reset),
        // `hide_right_sidebar` ran first and had nothing to close.
        W::HideRightPane => false,
        W::Shortcuts => s.toggle_shortcuts(tx),
        W::Downloads => unless_modal(s, State::open_downloads_folder),
        W::CloseWindow => {
            unless_modal(s, |s| {
                // What the close button does: keep running, or quit.
                if super::background::on_close_request(s, tx) == rune::CloseResponse::Close {
                    tx.close_window();
                }
            })
        }
        W::ReopenWindow => unless_modal(s, |s| s.reopen_window(tx)),
        W::Quit => unless_modal(s, |_| tx.request_quit()),
        W::FullScreen => unless_modal(s, |_| tx.toggle_full_screen()),
        W::WorkspaceMenu => s.toggle_workspace_menu(tx),
        W::React => s.react_key(tx),
        W::Tab(tab) => unless_modal(s, |s| s.open_view(tab.view())),
        W::PreviousTab => s.step_rail_tab(false),
        W::NextTab => s.step_rail_tab(true),
        // Not over a focused field: `on_key` does it.
        W::ToggleSidebar => false,
    }
}

/// The shortcuts that the list over the messages would block, or that work on what it covers.
/// Others open a view (which closes it) or a dialog or menu above it.
fn acts_behind_list(action: WindowAction) -> bool {
    use WindowAction as W;
    matches!(
        action,
        W::PreviousConversation
            | W::NextConversation
            | W::PreviousUnread
            | W::NextUnread
            | W::NewMessages
            | W::Upload
            | W::MarkAllRead
            | W::WorkspaceMenu
            | W::React
    )
}

/// Runs `act` unless a modal is open; true when it ran.
fn unless_modal(s: &mut State, act: impl FnOnce(&mut State)) -> bool {
    if s.modal_open() {
        return false;
    }
    act(s);
    true
}

fn zoom(s: &mut State, tx: &mut Tx, step: fn(&mut Settings)) -> bool {
    window::zoom(s, tx, step);
    true
}

/// Cmd+Shift+D (Slack's "Hide sidebar") shows or hides the sidebar; Cmd+. (Slack's "Hide the
/// right sidebar") closes the thread or
/// profile pane, as Esc does a profile.
pub fn on_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    s.note_copy_key(ev);
    if s.esc_stops_recording(ev, tx)
        || s.esc_closes_profile(ev)
        || s.view_key(ev, tx)
        || s.message_key(ev, tx)
    {
        return true;
    }
    if box_action(ev, tx) == Some(BoxAction::MarkRead) {
        return s.esc_closes_results() || s.mark_read_on_esc(s.pane(Slot::Channel));
    }
    // Rune skips the window's key preview while nothing has focus: the global keys run here too.
    if hide_right_sidebar(s, ev) || global_keys(s, ev, tx) {
        return true;
    }
    if s.in_main() && window_action(ev) == Some(WindowAction::ToggleSidebar) {
        s.toggle_list();
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIN_CTRL: Mods = Mods {
        cmd: true,
        ctrl: true,
        ..Mods::NONE
    };
    const MAC_CMD: Mods = Mods {
        cmd: true,
        logo: true,
        ..Mods::NONE
    };

    /// The primary shortcut modifier held with no Alt, as the table's chords take it.
    fn primary_on(m: rune::Mods, mac: bool) -> bool {
        let ev = KeyEvent {
            key: Key::Command('n'),
            mods: m,
        };
        let found = chord(&ev).and_then(|c| shortcuts::find(platform(mac), Scope::Window, c));
        found == Some(Action::Window(WindowAction::NewMessage))
    }

    /// The Home (`'1'`) and More (`'0'`) keys of the table.
    fn home_more_key(ev: &KeyEvent, mac: bool) -> Option<char> {
        match shortcuts::find(platform(mac), Scope::Window, chord(ev)?)? {
            Action::Window(WindowAction::Home) => Some('1'),
            Action::Window(WindowAction::More) => Some('0'),
            _ => None,
        }
    }

    fn platform(mac: bool) -> Platform {
        if mac { Platform::Mac } else { Platform::Other }
    }

    #[test]
    fn ctrl_is_the_primary_modifier_off_macos() {
        assert!(primary_on(WIN_CTRL, false));
        assert!(primary_on(Mods::CMD, false), "a scripted Cmd key");
        assert!(!primary_on(Mods::LOGO, false), "the Windows key alone");
        assert!(!primary_on(Mods::ALT.union(WIN_CTRL), false));
    }

    #[test]
    fn cmd_is_the_primary_modifier_on_macos() {
        assert!(primary_on(MAC_CMD, true));
        assert!(primary_on(Mods::CMD, true), "a scripted Cmd key");
        assert!(!primary_on(Mods::CTRL, true), "Ctrl alone is not Cmd");
        assert!(!primary_on(MAC_CMD.union(Mods::CTRL), true));
    }

    #[test]
    fn home_and_more_are_ctrl_on_macos_and_alt_elsewhere() {
        let key = |key, mods, mac| home_more_key(&KeyEvent { key, mods }, mac);
        let text = |d: &str| Key::Text(d.into());
        for (digit, d) in [('1', "1"), ('0', "0")] {
            assert_eq!(key(text(d), Mods::CTRL, true), Some(digit));
            assert_eq!(key(Key::Command(digit), Mods::CTRL, true), Some(digit));
            assert_eq!(key(text(d), Mods::ALT, false), Some(digit));
            // Option+digit types a character on macOS.
            assert_eq!(key(text(d), Mods::ALT, true), None);
            // Ctrl+digit is a workspace key or the zoom reset off macOS.
            assert_eq!(key(Key::Command(digit), WIN_CTRL, false), None);
            assert_eq!(key(text(d), Mods::CTRL, false), None);
            // AltGr on Windows is Ctrl+Alt: it types.
            assert_eq!(key(text(d), WIN_CTRL.union(Mods::ALT), false), None);
            // French and Belgian layouts need Shift for a digit.
            assert_eq!(
                key(text(d), Mods::ALT.union(Mods::SHIFT), false),
                Some(digit)
            );
            assert_eq!(key(text(d), Mods::CTRL.union(Mods::SHIFT), true), None);
            assert_eq!(key(text(d), Mods::ALT.union(Mods::LOGO), false), None);
            assert_eq!(key(text(d), Mods::NONE, false), None, "plain typing");
        }
        assert_eq!(key(text("2"), Mods::ALT, false), None);
    }

    #[test]
    fn a_character_is_typed_text_or_a_command_with_a_modifier() {
        let of = |key, mods| chord(&KeyEvent { key, mods }).map(|c| c.key);
        let n = Some(shortcuts::Key::Char('n'));
        assert_eq!(of(Key::Text("N".into()), Mods::NONE), n);
        assert_eq!(of(Key::Command('n'), Mods::CMD), n);
        assert_eq!(of(Key::Command('n'), Mods::NONE), None);
        assert_eq!(of(Key::Text("n".into()), Mods::CMD), None, "AltGr");
        assert_eq!(of(Key::Text("ni".into()), Mods::NONE), None);
    }
}
