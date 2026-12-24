//! Keyboard routing: the focused-message keys, the global keys and `on_key`.

use super::{Pane, State, emoji_picker, pane_info, saving, window};
use rune::{Key, KeyEvent, Tx};
use slack_core::shortcuts::{
    self, Action, BoxAction, Chord, MessageAction, Platform, Scope, WindowAction,
};
use slack_core::{ActivityFilter, DetailsTab, MenuOpen, NavDir, RailKey, Settings, ViewKind};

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
        Key::Function(n) => K::F(*n),
        _ => return None,
    };
    Some(Chord::pressed(m.cmd, m.ctrl, m.alt, m.shift, m.logo, key))
}

fn find(ev: &KeyEvent, scope: Scope) -> Option<Action> {
    shortcuts::find(Platform::here(), scope, chord(ev)?)
}

/// What `ev` does in a focused message box.
pub(super) fn box_action(ev: &KeyEvent) -> Option<BoxAction> {
    match find(ev, Scope::MessageBox)? {
        Action::Box(a) => Some(a),
        _ => None,
    }
}

fn window_action(ev: &KeyEvent) -> Option<WindowAction> {
    match find(ev, Scope::Window)? {
        Action::Window(a) => Some(a),
        _ => None,
    }
}

impl State {
    /// A key while a message has the focus. Keys that do not apply do nothing.
    fn message_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let Some((pane, ts)) = self.focused().map(|(pane, ts)| (pane, ts.to_string())) else {
            return false;
        };
        let Some(p) = pane_info(&self.view, pane) else {
            return false;
        };
        let (prev, next) = slack_core::message_neighbours(p.rows, &ts);
        let (prev, next) = (prev.map(str::to_string), next.map(str::to_string));
        let channel = p.channel.to_string();
        let own = self.message_in(pane, &ts).is_some_and(|m| m.is_own);
        let Some(Action::Message(action)) = find(ev, Scope::Message) else {
            return false;
        };
        match action {
            MessageAction::Previous => {
                if let Some(prev) = prev {
                    self.focus_message(pane, &prev, tx);
                }
            }
            MessageAction::Next => match next {
                Some(next) => self.focus_message(pane, &next, tx),
                None => self.focus_composer(pane),
            },
            MessageAction::Leave => self.focus_composer(pane),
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
            MessageAction::Forward => self.open_forward(pane, &ts, tx),
            MessageAction::MarkUnread => {
                if pane == Pane::Channel {
                    self.mark_unread(&channel, &ts);
                }
            }
            MessageAction::Remind => {
                self.msg_focus = None;
                let menu = saving::remind_menu(self, pane, &channel, &ts);
                self.open_menu(menu);
            }
            MessageAction::OpenThread => {
                // Replies have no thread of their own: T does nothing in the thread pane.
                if pane == Pane::Channel {
                    // A broadcast reply opens its parent's thread.
                    let root = self
                        .message_in(pane, &ts)
                        .map_or(ts, |m| m.thread_root().to_string());
                    self.open_thread(&root);
                }
            }
        }
        true
    }
}

/// The primary shortcut modifier held with no Alt, as the table's chords take it.
#[cfg(test)]
fn primary_on(m: rune::Mods, mac: bool) -> bool {
    let ev = KeyEvent {
        key: Key::Command('n'),
        mods: m,
    };
    let found = chord(&ev).and_then(|c| shortcuts::find(platform(mac), Scope::Window, c));
    found == Some(Action::Window(WindowAction::NewMessage))
}

/// The Home (`'1'`) and More (`'0'`) keys of the table.
#[cfg(test)]
fn home_more_key(ev: &KeyEvent, mac: bool) -> Option<char> {
    match shortcuts::find(platform(mac), Scope::Window, chord(ev)?)? {
        Action::Window(WindowAction::Home) => Some('1'),
        Action::Window(WindowAction::More) => Some('0'),
        _ => None,
    }
}

#[cfg(test)]
fn platform(mac: bool) -> Platform {
    if mac { Platform::Mac } else { Platform::Other }
}

/// Cmd+. closes the thread pane.
pub(super) fn hide_right_sidebar(s: &mut State, ev: &KeyEvent) -> bool {
    window_action(ev) == Some(WindowAction::HideRightPane) && s.close_thread()
}

/// Keys that work whatever has focus: the window's chords of the shortcut table.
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
    let Some(action) = window_action(ev) else {
        return false;
    };
    match action {
        W::NextWorkspace => !s.modal_open() && s.rail_key(RailKey::Next, tx),
        W::PreviousWorkspace => !s.modal_open() && s.rail_key(RailKey::Prev, tx),
        W::Workspace => {
            let digit = match chord(ev).map(|c| c.key) {
                Some(shortcuts::Key::Char(c)) => c.to_digit(10),
                _ => None,
            };
            match digit.and_then(|d| u8::try_from(d).ok()) {
                Some(n) => !s.modal_open() && s.rail_key(RailKey::Number(n), tx),
                None => false,
            }
        }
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
        W::Details => {
            s.open_details(DetailsTab::About);
            true
        }
        W::BrowseChannels => unless_modal(s, |s| s.open_browser(tx)),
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
        // Not over a focused field: `on_key` does it.
        W::ToggleSidebar => false,
    }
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
/// right sidebar") closes the thread pane.
pub fn on_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.esc_stops_recording(ev, tx) || s.view_key(ev, tx) || s.message_key(ev, tx) {
        return true;
    }
    if box_action(ev) == Some(BoxAction::MarkRead) {
        return s.esc_closes_results() || s.mark_read_on_esc();
    }
    // Rune skips the window's key preview while nothing has focus: the global keys run here too.
    if hide_right_sidebar(s, ev) || global_keys(s, ev, tx) {
        return true;
    }
    if window_action(ev) == Some(WindowAction::ToggleSidebar) {
        s.sidebar.toggle();
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::Mods;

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
