//! Keyboard routing: the focused-message keys, the global keys and `on_key`.

use super::{Pane, State, emoji_picker, pane_info, saving, window};
use rune::{Key, KeyEvent, Mods, Tx};
use slack_core::{ActivityFilter, DetailsTab, MenuOpen, RailKey, Settings, ViewKind};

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
        let letter = match &ev.key {
            Key::Text(t) if ev.mods == Mods::NONE => t.to_lowercase(),
            _ => String::new(),
        };
        match (&ev.key, letter.as_str()) {
            (Key::Up, _) if ev.mods == Mods::NONE => {
                if let Some(prev) = prev {
                    self.focus_message(pane, &prev, tx);
                }
            }
            (Key::Down, _) if ev.mods == Mods::NONE => match next {
                Some(next) => self.focus_message(pane, &next, tx),
                None => self.focus_composer(pane),
            },
            (Key::Escape, _) if ev.mods == Mods::NONE => self.focus_composer(pane),
            (Key::Delete | Key::Backspace, _) if ev.mods == Mods::NONE => {
                if own {
                    self.ask_delete(pane, channel, ts, tx);
                }
            }
            (_, "e") => {
                if own {
                    self.start_edit(pane, &ts, tx);
                }
            }
            (_, "r") => {
                let target = emoji_picker::Target::Message {
                    pane,
                    ts: ts.clone(),
                };
                self.open_picker(target, format!("{}react-{ts}", pane.prefix()), tx);
            }
            (_, "a") => {
                let saved = self.is_saved(pane, &ts);
                self.toggle_save(&channel, &ts, saved);
            }
            (_, "p") => self.toggle_pin(pane, &ts),
            (_, "f") => self.open_forward(pane, &ts, tx),
            (_, "u") => {
                if pane == Pane::Channel {
                    self.mark_unread(&channel, &ts);
                }
            }
            (_, "m") => {
                self.msg_focus = None;
                let menu = saving::remind_menu(self, pane, &channel, &ts);
                self.open_menu(menu);
            }
            (_, "t") => {
                // Replies have no thread of their own: T does nothing in the thread pane.
                if pane == Pane::Channel {
                    // A broadcast reply opens its parent's thread.
                    let root = self
                        .message_in(pane, &ts)
                        .map_or(ts, |m| m.thread_root().to_string());
                    self.open_thread(&root);
                }
            }
            _ => return false,
        }
        true
    }
}

/// The primary shortcut modifier (Cmd on macOS, Ctrl elsewhere) held, with no Alt. Rune reports
/// Ctrl off macOS as `cmd` and `ctrl` together, so a `cmd && !ctrl` test never passes there.
pub(super) fn primary(m: Mods) -> bool {
    primary_on(m, cfg!(target_os = "macos"))
}

fn primary_on(m: Mods, mac: bool) -> bool {
    m.cmd && !m.alt && if mac { !m.ctrl } else { !m.logo }
}

/// The Home (`'1'`) and More (`'0'`) keys: Ctrl+1 and Ctrl+0 on macOS, Alt+1 and Alt+0
/// elsewhere, where Ctrl is the primary modifier (Ctrl+1 is workspace 1, Ctrl+0 resets the zoom).
/// Off macOS Shift may be held: French and Belgian layouts need it to type a digit.
fn home_more_key(ev: &KeyEvent, mac: bool) -> Option<char> {
    let m = ev.mods;
    let digit = match &ev.key {
        Key::Text(t) => t.parse().ok()?,
        Key::Command(c) => *c,
        _ => return None,
    };
    let held = if mac {
        m.ctrl && !m.alt && !m.shift
    } else {
        m.alt && !m.ctrl && !m.logo
    };
    (matches!(digit, '0' | '1') && held && !m.cmd).then_some(digit)
}

/// Cmd+. closes the thread pane.
pub(super) fn hide_right_sidebar(s: &mut State, ev: &KeyEvent) -> bool {
    let m = ev.mods;
    ev.is_command('.') && primary(m) && !m.shift && s.close_thread()
}

/// Keys that work whatever has focus: Cmd+K opens the search menu, Cmd+, the Preferences, Cmd = / + / - / 0 zoom.
pub(super) fn global_keys(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let handled = global_keys_inner(s, ev, tx);
    s.blur_if_search_closed(tx);
    handled
}

fn global_keys_inner(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let m = ev.mods;
    if s.menu_key(ev, tx) {
        return true;
    }
    // Ctrl+Tab and Ctrl+Shift+Tab move between workspaces, unless a modal is open.
    if ev.key == Key::Tab && m.ctrl && !m.alt {
        let key = if m.shift {
            RailKey::Prev
        } else {
            RailKey::Next
        };
        return !s.modal_open() && s.rail_key(key, tx);
    }
    // Home and More are not primary chords: they go before the Cmd early return. Home changes
    // something only while a view or a side list shows.
    if let Some(digit) = home_more_key(ev, cfg!(target_os = "macos")) {
        if s.modal_open() {
            return false;
        }
        if digit == '0' {
            s.open_more_menu();
        } else if s.view_shown() || s.side_kind().is_some() {
            s.open_view(ViewKind::Home);
        }
        return true;
    }
    if s.read_state_key(ev, tx) {
        return true;
    }
    if !primary(m) {
        return false;
    }
    let number = match ev.key {
        Key::Command(c) if !m.shift => c
            .to_digit(10)
            .filter(|d| *d >= 1)
            .and_then(|d| u8::try_from(d).ok()),
        _ => None,
    };
    if let Some(n) = number {
        return !s.modal_open() && s.rail_key(RailKey::Number(n), tx);
    }
    if ev.is_command('f') && !m.shift {
        return s.focus_search(true, MenuOpen::Click, tx);
    } else if ev.is_command('g') && !m.shift {
        return s.focus_search(false, MenuOpen::Click, tx);
    } else if ev.is_command('k') && !m.shift {
        return s.focus_search(false, MenuOpen::Shortcut, tx);
    } else if ev.is_command('n') && !m.shift {
        if s.modal_open() {
            return false;
        }
        s.open_new_message(tx);
    } else if ev.is_command('o') && !m.shift {
        return s.upload_key_pressed(tx);
    } else if ev.is_command('y') && m.shift {
        if s.modal_open() {
            return false;
        }
        s.open_status_modal(tx);
    } else if ev.is_command('i') && m.shift {
        s.open_details(DetailsTab::About);
    } else if ev.is_command('l') && m.shift {
        if s.modal_open() {
            return false;
        }
        s.open_browser(tx);
    } else if ev.is_command('a') && m.shift {
        return open_view_key(s, ViewKind::Unreads);
    } else if ev.is_command('t') && m.shift {
        return open_view_key(s, ViewKind::Threads);
    } else if ev.is_command('k') && m.shift {
        return open_view_key(s, ViewKind::Dms);
    } else if ev.is_command('m') && m.shift {
        return open_view_key(s, ViewKind::Activity(ActivityFilter::All));
    } else if ev.is_command(',') && !m.shift {
        s.open_prefs();
    } else if ev.is_command('=') || ev.is_command('+') {
        s.change_settings(Settings::zoom_in);
        window::sync_min_size(s, tx);
    } else if ev.is_command('-') {
        s.change_settings(Settings::zoom_out);
        window::sync_min_size(s, tx);
    } else if ev.is_command('0') {
        s.change_settings(Settings::zoom_reset);
        window::sync_min_size(s, tx);
    } else {
        return false;
    }
    true
}

/// Cmd+Shift+A, T, K and M: not under a modal.
fn open_view_key(s: &mut State, kind: ViewKind) -> bool {
    if s.modal_open() {
        return false;
    }
    s.open_view(kind);
    true
}

/// Cmd+Shift+D (Slack's "Hide sidebar") shows or hides the sidebar; Cmd+. (Slack's "Hide the
/// right sidebar") closes the thread pane.
pub fn on_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let m = ev.mods;
    if s.esc_stops_recording(ev, tx) || s.view_key(ev, tx) || s.message_key(ev, tx) {
        return true;
    }
    if ev.key == Key::Escape && m == Mods::NONE {
        return s.esc_closes_results() || s.mark_read_on_esc();
    }
    // Rune skips the window's key preview while nothing has focus: the global keys run here too.
    if hide_right_sidebar(s, ev) || global_keys(s, ev, tx) {
        return true;
    }
    if ev.is_command('d') && primary(m) && m.shift {
        s.sidebar.toggle();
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
}
