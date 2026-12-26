use super::*;
use crate::RailTab;

const PLATFORMS: [Platform; 2] = [Platform::Mac, Platform::Other];

/// Modifiers as the toolkit reports them.
#[derive(Clone, Copy)]
struct M {
    cmd: bool,
    ctrl: bool,
    alt: bool,
    shift: bool,
    logo: bool,
}

impl M {
    fn all() -> impl Iterator<Item = M> {
        (0..32u8).map(|b| M {
            cmd: b & 1 != 0,
            ctrl: b & 2 != 0,
            alt: b & 4 != 0,
            shift: b & 8 != 0,
            logo: b & 16 != 0,
        })
    }

    fn none(self) -> bool {
        !(self.cmd || self.ctrl || self.alt || self.shift || self.logo)
    }

    fn primary(self, p: Platform) -> bool {
        self.cmd
            && !self.alt
            && match p {
                Platform::Mac => !self.ctrl,
                Platform::Other => !self.logo,
            }
    }
}

fn keys() -> Vec<Key> {
    let mut keys: Vec<Key> = "abcdefghijklmnopqrstuvwxyz0123456789=+-,.[]&*( /`\\#?|~"
        .chars()
        .map(Key::Char)
        .collect();
    keys.extend([
        Key::Up,
        Key::Down,
        Key::Left,
        Key::Right,
        Key::Enter,
        Key::Esc,
        Key::Tab,
        Key::Delete,
        Key::Backspace,
        Key::PageUp,
        Key::PageDown,
        Key::F(1),
        Key::F(6),
        Key::F(11),
        Key::Home,
        Key::End,
    ]);
    keys
}

/// The window's keys as the app takes them.
fn old_window(p: Platform, m: M, key: Key) -> Option<WindowAction> {
    use WindowAction::*;
    let mac = p == Platform::Mac;
    if key == Key::Tab && m.ctrl && !m.alt {
        return Some(if m.shift {
            PreviousWorkspace
        } else {
            NextWorkspace
        });
    }
    let held = if mac {
        m.ctrl && !m.alt && !m.shift
    } else {
        m.alt && !m.ctrl && !m.logo
    };
    if held && !m.cmd {
        match key {
            Key::Char('1') => return Some(Home),
            Key::Char('0') => return Some(More),
            _ => {}
        }
    }
    let ctrl_held = if mac {
        m.ctrl && !m.alt && !m.shift && !m.cmd
    } else {
        m.alt && !m.ctrl && !m.logo && !m.cmd
    };
    let tab = |t| Some(Tab(t));
    if ctrl_held {
        match key {
            Key::Char('2') => return tab(RailTab::Dms),
            Key::Char('3') => return tab(RailTab::Activity),
            Key::Char('4') => return tab(RailTab::Later),
            Key::Char('5') => return tab(RailTab::Files),
            _ => {}
        }
    }
    let page = if mac {
        m.ctrl && !m.alt && !m.shift && !m.cmd
    } else {
        m.primary(p) && !m.shift
    };
    if page && matches!(key, Key::PageUp | Key::PageDown) {
        return Some(if key == Key::PageUp {
            PreviousTab
        } else {
            NextTab
        });
    }
    let bare = !(m.cmd || m.ctrl || m.alt || m.shift);
    if key == Key::F(1) && m.none() {
        return Some(Shortcuts);
    }
    if key == Key::F(11) && !mac && bare && !m.logo {
        return Some(FullScreen);
    }
    if key == Key::Esc && m.shift && !m.cmd && !m.alt && !m.ctrl {
        return Some(MarkAllRead);
    }
    if m.alt && !m.cmd && !m.ctrl && matches!(key, Key::Up | Key::Down) {
        return Some(match (key == Key::Up, m.shift) {
            (true, false) => PreviousConversation,
            (false, false) => NextConversation,
            (true, true) => PreviousUnread,
            (false, true) => NextUnread,
        });
    }
    if m.alt && matches!(key, Key::Left | Key::Right) {
        let arrow = !mac && !m.cmd && !m.ctrl && !m.shift;
        return arrow.then_some(if key == Key::Left { Back } else { Forward });
    }
    // Keys with a character only reach these with a modifier held.
    let Key::Char(c) = key else {
        return None;
    };
    if mac && c == 'f' && m.cmd && m.ctrl && !m.alt && !m.shift {
        return Some(FullScreen);
    }
    if !m.primary(p) {
        return None;
    }
    Some(match (c, m.shift) {
        ('j', true) => Downloads,
        ('t', false) if !mac => SearchMenu,
        ('w', false) if !mac => CloseWindow,
        ('q', false) if !mac => Quit,
        ('[', false) => Back,
        (']', false) => Forward,
        ('j', false) => NewMessages,
        ('1'..='9', false) => Workspace,
        ('f', false) => SearchHere,
        ('g', false) => Search,
        ('k', false) => SearchMenu,
        ('n', false) => NewMessage,
        ('o', false) => Upload,
        ('y', true) => SetStatus,
        ('i', true) => Details,
        ('l', true) => BrowseChannels,
        ('e', true) => People,
        ('a', true) => Unreads,
        ('t', true) => Threads,
        ('k', true) => Dms,
        ('m', true) => Activity,
        (',', false) => Preferences,
        ('=' | '+', _) => ZoomIn,
        ('-', _) => ZoomOut,
        ('0', _) => ZoomReset,
        ('.', false) => HideRightPane,
        ('d', true) => ToggleSidebar,
        ('/' | '?', _) => Shortcuts,
        ('s', true) => WorkspaceMenu,
        ('\\' | '`', true) | ('|' | '~', _) => React,
        ('#', _) if mac => React,
        _ => return None,
    })
}

fn old_message(m: M, key: Key) -> Option<MessageAction> {
    use MessageAction::*;
    let shift_only = m.shift && !m.cmd && !m.ctrl && !m.alt && !m.logo;
    if shift_only && key == Key::PageUp {
        return Some(PreviousDay);
    }
    if shift_only && key == Key::PageDown {
        return Some(NextDay);
    }
    if !m.none() {
        return None;
    }
    Some(match key {
        Key::Up => Previous,
        Key::Down => Next,
        Key::Esc => Leave,
        Key::Home => First,
        Key::End => Last,
        Key::PageUp => PageUp,
        Key::PageDown => PageDown,
        Key::Left => LeaveThread,
        Key::Delete | Key::Backspace => MessageAction::Delete,
        Key::Char('e') => Edit,
        Key::Char('r') => React,
        Key::Char('a') => Save,
        Key::Char('p') => Pin,
        Key::Char('f') => MessageAction::Forward,
        Key::Char('u') => MarkUnread,
        Key::Char('m') => Remind,
        Key::Char('t') | Key::Right => OpenThread,
        _ => return None,
    })
}

fn old_box(p: Platform, m: M, key: Key) -> Option<BoxAction> {
    use BoxAction::{EditLast, FocusNewest, MarkRead, Send, Snippet, TakeBack};
    use FormatKey::*;
    if key == Key::Esc {
        return m.none().then_some(MarkRead);
    }
    if key == Key::Up {
        let shift_only = m.shift && !m.cmd && !m.ctrl && !m.alt && !m.logo;
        if shift_only {
            return Some(FocusNewest);
        }
        return (m.none() || (m.primary(p) && !m.shift)).then_some(EditLast);
    }
    if key == Key::Enter {
        return m.primary(p).then_some(if m.shift { Snippet } else { Send });
    }
    let Key::Char(c) = key else {
        return None;
    };
    if c == 'z' && m.primary(p) && !m.shift {
        return Some(TakeBack);
    }
    if !m.cmd || !m.shift {
        return None;
    }
    let format = match (m.alt, c) {
        (true, 'c') => CodeBlock,
        (false, 'x') => Strike,
        (false, 'c') => Code,
        (false, '7' | '&') => Ordered,
        (false, '8' | '*') => Bullet,
        (false, '9' | '(') => Quote,
        (false, 'f') => Markdown,
        (false, 'u') => Link,
        _ => return None,
    };
    Some(BoxAction::Format(format))
}

/// The table accepts exactly these chords, on both platforms.
#[test]
fn accepts_exactly_these_chords() {
    for p in PLATFORMS {
        for m in M::all() {
            for key in keys() {
                // A character with no modifier but Shift never matched a window key.
                let chord = Chord::pressed(m.cmd, m.ctrl, m.alt, m.shift, m.logo, key);
                let at = || format!("{p:?} {chord:?}");
                assert_eq!(
                    find(p, Scope::Window, chord),
                    old_window(p, m, key).map(Action::Window),
                    "{}",
                    at()
                );
                assert_eq!(
                    find(p, Scope::Message, chord),
                    old_message(m, key).map(Action::Message),
                    "{}",
                    at()
                );
                assert_eq!(
                    find(p, Scope::MessageBox, chord),
                    old_box(p, m, key).map(Action::Box),
                    "{}",
                    at()
                );
            }
        }
    }
}

fn overlaps(a: Chord, b: Chord) -> bool {
    let held = |a: Held, b: Held| a == Held::Any || b == Held::Any || a == b;
    let key = match (a.key, b.key) {
        (Key::Digit(a, b), Key::Digit(c, d)) => a <= d && c <= b,
        (Key::Digit(a, b), Key::Char(c)) | (Key::Char(c), Key::Digit(a, b)) => c
            .to_digit(10)
            .is_some_and(|c| (u32::from(a)..=u32::from(b)).contains(&c)),
        (a, b) => a == b,
    };
    key && held(a.primary, b.primary)
        && held(a.ctrl, b.ctrl)
        && held(a.alt, b.alt)
        && held(a.shift, b.shift)
        && held(a.logo, b.logo)
}

#[test]
fn no_chord_twice_in_a_scope() {
    for p in PLATFORMS {
        // A click is told apart by what is clicked.
        let all: Vec<(Scope, Action, Chord)> = BINDINGS
            .iter()
            .flat_map(|b| b.chords(p).iter().map(|c| (b.scope, b.action, *c)))
            .filter(|(_, _, c)| c.key != Key::Click)
            // One key with Undo: the box takes a message back only with nothing to undo.
            .filter(|(_, a, _)| *a != Action::Box(BoxAction::TakeBack))
            .collect();
        for (i, (scope, action, chord)) in all.iter().enumerate() {
            for (other_scope, other, c) in &all[i + 1..] {
                assert!(
                    scope != other_scope || !overlaps(*chord, *c),
                    "{p:?}: {action:?} and {other:?} share {c:?}"
                );
            }
        }
    }
}

#[test]
fn every_binding_has_a_label_and_a_chord_on_both_platforms() {
    for b in BINDINGS {
        assert!(!b.label.is_empty(), "{:?}", b.action);
        assert!(!b.group.title().is_empty());
        for p in PLATFORMS {
            let has = |o: &Binding| o.label == b.label && !o.chords(p).is_empty();
            assert!(BINDINGS.iter().any(has), "{:?} on {p:?}", b.action);
        }
        assert_eq!(
            b.by == By::Toolkit,
            matches!(b.action, Action::Toolkit(_)),
            "{:?}",
            b.action
        );
    }
}

#[test]
fn names_follow_the_platform() {
    let on = |p, a| label(p, a);
    let new = Action::Window(WindowAction::NewMessage);
    let details = Action::Window(WindowAction::Details);
    let block = Action::Box(BoxAction::Format(FormatKey::CodeBlock));
    let ordered = Action::Box(BoxAction::Format(FormatKey::Ordered));
    assert_eq!(on(Platform::Other, new), "Ctrl+N");
    assert_eq!(on(Platform::Mac, new), "\u{2318}N");
    assert_eq!(keycaps(Platform::Other, details), ["Ctrl", "Shift", "I"]);
    assert_eq!(
        keycaps(Platform::Mac, details),
        ["\u{21e7}", "\u{2318}", "I"]
    );
    assert_eq!(on(Platform::Other, block), "Ctrl+Alt+Shift+C");
    assert_eq!(on(Platform::Mac, block), "\u{2325}\u{21e7}\u{2318}C");
    assert_eq!(on(Platform::Other, ordered), "Ctrl+Shift+7");
    assert_eq!(
        on(Platform::Other, Action::Box(BoxAction::Send)),
        "Ctrl+Enter"
    );
    assert_eq!(
        on(Platform::Mac, Action::Window(WindowAction::NextWorkspace)),
        "\u{2303}\u{21e5}"
    );
    assert_eq!(
        on(Platform::Other, Action::Window(WindowAction::NextWorkspace)),
        "Ctrl+Tab"
    );
    assert_eq!(
        on(Platform::Other, Action::Window(WindowAction::Workspace)),
        "Ctrl+1 to 9"
    );
    assert_eq!(send_keycaps(Platform::Mac, EnterKey::Sends), ["\u{21b5}"]);
    assert_eq!(
        send_keycaps(Platform::Other, EnterKey::NewLine),
        ["Ctrl", "Enter"]
    );
}

#[test]
fn the_new_keys_are_listed_with_their_names() {
    let on = |a| label(Platform::Other, Action::Window(a));
    assert_eq!(on(WindowAction::Shortcuts), "Ctrl+/");
    assert_eq!(on(WindowAction::React), "Ctrl+Shift+\\");
    assert_eq!(on(WindowAction::WorkspaceMenu), "Ctrl+Shift+S");
    assert_eq!(on(WindowAction::Tab(RailTab::Files)), "Alt+5");
    assert_eq!(on(WindowAction::Downloads), "Ctrl+Shift+J");
    assert_eq!(on(WindowAction::FullScreen), "F11");
    assert_eq!(
        label(Platform::Mac, Action::Window(WindowAction::FullScreen)),
        "\u{2303}\u{2318}F"
    );
    assert_eq!(on(WindowAction::NextTab), "Ctrl+Page Down");
    assert_eq!(
        label(Platform::Mac, Action::Window(WindowAction::PreviousTab)),
        "\u{2303}Page Up"
    );
}

fn row(p: Platform, enter: EnterKey, label: &str) -> Vec<String> {
    sections(p, enter, UpArrow::EditLast, "")
        .into_iter()
        .flat_map(|s| s.rows)
        .find(|r| r.label == label)
        .unwrap_or_else(|| panic!("no row {label}"))
        .keys
}

#[test]
fn the_enter_rows_follow_the_setting() {
    let p = Platform::Other;
    assert_eq!(
        row(p, EnterKey::Sends, "Send message"),
        ["Enter", "Ctrl+Enter"]
    );
    assert_eq!(row(p, EnterKey::Sends, "New line"), ["Shift+Enter"]);
    assert_eq!(row(p, EnterKey::NewLine, "Send message"), ["Ctrl+Enter"]);
    assert_eq!(
        row(p, EnterKey::NewLine, "New line"),
        ["Enter", "Shift+Enter"]
    );
}

#[test]
fn every_binding_is_listed_once() {
    for p in PLATFORMS {
        let rows: usize = sections(p, EnterKey::Sends, UpArrow::EditLast, "")
            .iter()
            .map(|s| s.rows.len())
            .sum();
        // The two Return bindings share the send row with Cmd+Return, the rail's DMs and
        // Activity share their rows with the chords of the same views, and Close and Quit are
        // one row each for the app's key and the toolkit's.
        assert_eq!(rows, BINDINGS.len() - 5);
    }
}

#[test]
fn a_query_matches_label_or_key_name_in_any_case() {
    let found = |p, q: &str| -> Vec<String> {
        sections(p, EnterKey::Sends, UpArrow::EditLast, q)
            .into_iter()
            .flat_map(|s| s.rows)
            .map(|r| r.label)
            .collect()
    };
    assert_eq!(found(Platform::Other, "STRIKE"), ["Strikethrough"]);
    assert_eq!(found(Platform::Other, "ctrl+shift+x"), ["Strikethrough"]);
    assert_eq!(found(Platform::Mac, "\u{21e7}\u{2318}x"), ["Strikethrough"]);
    assert!(found(Platform::Other, "no such thing").is_empty());
    assert!(
        sections(
            Platform::Other,
            EnterKey::Sends,
            UpArrow::EditLast,
            "no such thing"
        )
        .is_empty()
    );
}

#[test]
fn keys_of_a_focused_message_have_their_own_section_saying_how_to_focus_one() {
    for (p, up) in [
        (Platform::Mac, "\u{21e7}\u{2191}"),
        (Platform::Other, "Shift+Up"),
    ] {
        for q in ["", "edit"] {
            let all = sections(p, EnterKey::Sends, UpArrow::EditLast, q);
            let s = all
                .iter()
                .find(|s| s.title == "With a message focused")
                .unwrap_or_else(|| panic!("no section for {q:?}"));
            let note = format!("To focus one, press {up} in an empty message box");
            assert_eq!(s.note.as_deref(), Some(note.as_str()));
            assert!(s.rows.iter().any(|r| r.label == "Edit your message"));
            assert!(
                all.iter()
                    .filter(|o| o.title != s.title)
                    .all(|o| o.note.is_none())
            );
        }
    }
    let focused = sections(Platform::Other, EnterKey::Sends, UpArrow::EditLast, "")
        .into_iter()
        .find(|s| s.title == "With a message focused")
        .unwrap();
    let message = BINDINGS
        .iter()
        .filter(|b| b.scope == Scope::Message)
        .count();
    assert_eq!(focused.rows.len(), message);
}

#[test]
fn alternates_are_listed_and_layout_forms_are_not() {
    let (mac, other) = (Platform::Mac, Platform::Other);
    let on = |p, label| row(p, EnterKey::Sends, label);
    assert_eq!(on(other, "Open the thread"), ["T", "Right"]);
    assert_eq!(on(other, "Delete your message"), ["Backspace", "Delete"]);
    assert_eq!(
        on(other, "Edit your last message (empty box)"),
        ["Up", "Ctrl+Up"]
    );
    assert_eq!(
        on(mac, "Edit your last message (empty box)"),
        ["\u{2191}", "\u{2318}\u{2191}"]
    );
    assert_eq!(on(other, "Back in history"), ["Ctrl+[", "Alt+Left"]);
    assert_eq!(on(other, "Forward in history"), ["Ctrl+]", "Alt+Right"]);
    assert_eq!(on(mac, "Back in history"), ["\u{2318}["]);
    for p in PLATFORMS {
        for (label, keys) in [
            ("React to the focused or newest message", 1),
            ("Keyboard shortcuts", 2),
            ("Zoom in", 1),
            ("Numbered list", 1),
            ("Bulleted list", 1),
            ("Quote", 1),
        ] {
            assert_eq!(on(p, label).len(), keys, "{p:?} {label}");
        }
    }
    let found = |q: &str| -> Vec<String> {
        sections(other, EnterKey::Sends, UpArrow::EditLast, q)
            .into_iter()
            .flat_map(|s| s.rows)
            .map(|r| r.label)
            .collect()
    };
    assert_eq!(found("alt+left"), ["Back in history"]);
    assert_eq!(found("alt+right"), ["Forward in history"]);
    for hidden in ["|", "`", "#", "~", "&", "*", "("] {
        let hits = found(hidden);
        assert!(
            hits.iter().all(|l| l.contains(hidden)),
            "{hidden}: {hits:?}"
        );
    }
}

#[test]
fn one_row_per_view_with_both_chords() {
    let on = |label| row(Platform::Other, EnterKey::Sends, label);
    assert_eq!(
        on("Direct messages"),
        ["Ctrl+Shift+K", "Alt+2", "Ctrl+Shift+2"]
    );
    assert_eq!(on("Activity"), ["Ctrl+Shift+M", "Alt+3", "Ctrl+Shift+3"]);
    assert_eq!(on("Open Home"), ["Alt+1", "Ctrl+Shift+1"]);
    assert_eq!(on("Open the More menu"), ["Alt+0", "Ctrl+Shift+0"]);
    assert_eq!(on("Jump to a conversation or search"), ["Ctrl+K", "Ctrl+T"]);
    assert_eq!(on("Keyboard shortcuts"), ["Ctrl+/", "F1"]);
    assert_eq!(on("Close the window"), ["Ctrl+W"]);
    assert_eq!(on("Quit"), ["Ctrl+Q"]);
    let mac = |label| row(Platform::Mac, EnterKey::Sends, label);
    assert_eq!(mac("Close the window"), ["\u{2318}W"]);
    assert_eq!(mac("Quit"), ["\u{2318}Q"]);
    assert_eq!(on("Close the thread"), ["Ctrl+."]);
}

/// The list spells Return out: its glyph is unreadably small in a keycap. Tooltips keep it.
#[test]
fn the_list_names_the_enter_key_on_macos() {
    let p = Platform::Mac;
    assert_eq!(
        row(p, EnterKey::Sends, "Send message"),
        ["Enter", "\u{2318}Enter"]
    );
    assert_eq!(
        row(p, EnterKey::NewLine, "New line"),
        ["Enter", "\u{21e7}Enter"]
    );
    let found: Vec<String> = sections(p, EnterKey::Sends, UpArrow::EditLast, "enter")
        .into_iter()
        .flat_map(|s| s.rows)
        .map(|r| r.label)
        .collect();
    assert_eq!(found, ["Send message", "New line", "Create a text snippet"]);
    assert_eq!(label(p, Action::Box(BoxAction::Send)), "\u{2318}\u{21b5}");
}

/// `c` typed on the number row key of `digit`, which types `base` unmodified.
fn on_digit_key(p: Platform, m: M, c: char, digit: u8, base: char) -> Option<Action> {
    let pressed = Chord::pressed(m.cmd, m.ctrl, m.alt, m.shift, m.logo, Key::Char(c));
    let chord = by_digit_key(p, pressed, digit, Some(base));
    find(p, Scope::Window, chord).or_else(|| find(p, Scope::MessageBox, chord))
}

const NONE: M = M {
    cmd: false,
    ctrl: false,
    alt: false,
    shift: false,
    logo: false,
};

/// The platform's shortcut modifier, as the toolkit reports it.
fn primary_of(p: Platform) -> M {
    M {
        cmd: true,
        ctrl: p == Platform::Other,
        logo: p == Platform::Mac,
        ..NONE
    }
}

/// What French AZERTY's number row types unshifted, from the 1 key to the 0 key.
const FRENCH: [char; 10] = ['&', 'é', '"', '\'', '(', '-', 'è', '_', 'ç', 'à'];

#[test]
fn a_number_row_key_is_its_digit_unless_it_types_a_shortcut() {
    use WindowAction::{Home, More, Tab, Workspace, ZoomOut, ZoomReset};
    for p in PLATFORMS {
        let primary = primary_of(p);
        let shifted = M {
            shift: true,
            ..primary
        };
        let rail = match p {
            Platform::Mac => M { ctrl: true, ..NONE },
            Platform::Other => M { alt: true, ..NONE },
        };
        let is = |m, c, d, base| on_digit_key(p, m, c, d, base);
        let window = |a| Some(Action::Window(a));
        for (digit, c) in (1..=9).zip(FRENCH) {
            let want = if digit == 6 { ZoomOut } else { Workspace };
            assert_eq!(is(primary, c, digit, c), window(want), "{p:?} {c}");
        }
        assert_eq!(is(primary, 'à', 0, 'à'), window(ZoomReset));
        assert_eq!(is(rail, '&', 1, '&'), window(Home));
        assert_eq!(is(rail, 'é', 2, 'é'), window(Tab(RailTab::Dms)));
        assert_eq!(is(rail, 'à', 0, 'à'), window(More));
        // Shift types the digit. The list and quote chords stay; 6 reaches its workspace,
        // whose plain chord is zoom out.
        for (digit, format) in [
            (7, FormatKey::Ordered),
            (8, FormatKey::Bullet),
            (9, FormatKey::Quote),
        ] {
            let c = char::from(b'0' + digit);
            let base = FRENCH[usize::from(digit) - 1];
            assert_eq!(
                is(shifted, c, digit, base),
                Some(Action::Box(BoxAction::Format(format))),
                "{p:?} {digit}"
            );
        }
        assert_eq!(is(shifted, '6', 6, '-'), window(Workspace));
        // Off macOS Shift and the keys of 1 to 5 and 0 are the views of the rail.
        let files = (p == Platform::Other).then_some(Action::Window(Tab(RailTab::Files)));
        assert_eq!(is(shifted, '5', 5, '('), files, "{p:?}");
        // QWERTY: Shift+6 types "^", or "6" where the toolkit reports the unshifted key.
        assert_eq!(is(shifted, '^', 6, '6'), None);
        assert_eq!(is(shifted, '6', 6, '6'), None);
        // German Shift+7 types "/": the list of shortcuts, as before.
        assert_eq!(is(shifted, '/', 7, '7'), window(WindowAction::Shortcuts));
        // Punctuation a layout types on a number key keeps its own meaning.
        for c in ['-', '=', '+', '/', '[', ']'] {
            let chord = Chord::pressed(
                primary.cmd,
                primary.ctrl,
                false,
                false,
                primary.logo,
                Key::Char(c),
            );
            assert_eq!(by_digit_key(p, chord, 4, Some(c)), chord, "{p:?} {c}");
        }
        // AltGr (Ctrl+Alt) does nothing; with no modifier the character is text.
        let alt_gr = M {
            alt: true,
            ctrl: true,
            ..primary
        };
        assert_eq!(is(alt_gr, '{', 4, '\''), None);
        assert_eq!(is(NONE, '&', 1, '&'), None);
    }
}

#[test]
fn ctrl_shift_and_a_number_key_is_a_view_of_the_rail_off_macos_on_every_layout() {
    use WindowAction::{Home, More, Tab, Workspace, ZoomReset};
    let p = Platform::Other;
    let primary = primary_of(p);
    let shifted = M {
        shift: true,
        ..primary
    };
    let tab = |t| Some(Action::Window(Tab(t)));
    let window = |a| Some(Action::Window(a));
    let want = [
        window(Home),
        tab(RailTab::Dms),
        tab(RailTab::Activity),
        tab(RailTab::Later),
        tab(RailTab::Files),
    ];
    // What Shift types on the keys of 1 to 5 and 0: US, then French AZERTY.
    let us = (
        ['!', '@', '#', '$', '%'],
        ['1', '2', '3', '4', '5'],
        ')',
        '0',
    );
    let french = (
        ['1', '2', '3', '4', '5'],
        ['&', 'é', '"', '\'', '('],
        '0',
        'à',
    );
    for (typed, bases, zero, zero_base) in [us, french] {
        for (i, digit) in (1..=5u8).enumerate() {
            let got = on_digit_key(p, shifted, typed[i], digit, bases[i]);
            assert_eq!(got, want[i], "{digit} {}", typed[i]);
            // Without Shift the key stays the workspace.
            let plain = on_digit_key(p, primary, bases[i], digit, bases[i]);
            assert_eq!(plain, window(Workspace), "{digit}");
        }
        assert_eq!(on_digit_key(p, shifted, zero, 0, zero_base), window(More));
        assert_eq!(
            on_digit_key(p, primary, zero_base, 0, zero_base),
            window(ZoomReset)
        );
    }
    // Swiss German types "+" and "=" there, which zoom; its other symbols are no shortcut.
    for (typed, digit) in [('+', 1), ('=', 0)] {
        let got = on_digit_key(p, shifted, typed, digit, char::from(b'0' + digit));
        assert_eq!(got, window(WindowAction::ZoomIn), "{typed}");
    }
    assert_eq!(on_digit_key(p, shifted, '"', 2, '2'), tab(RailTab::Dms));
    // macOS digits are as they were.
    let mac = M {
        shift: true,
        ..primary_of(Platform::Mac)
    };
    assert_eq!(on_digit_key(Platform::Mac, mac, '@', 2, '2'), None);
    assert_eq!(
        on_digit_key(Platform::Mac, mac, '0', 0, 'à'),
        window(ZoomReset)
    );
    // A key whose place is unknown keeps its meaning (AZERTY types a digit with Shift).
    let unplaced = |c| {
        let chord = Chord::pressed(true, true, false, true, false, Key::Char(c));
        find(p, Scope::Window, chord)
    };
    assert_eq!(unplaced('0'), window(ZoomReset));
    assert_eq!(unplaced('2'), None);
}

/// The box's list and quote chords are never a view of the rail.
#[test]
fn in_a_box_ctrl_shift_7_8_and_9_stay_the_boxs() {
    let p = Platform::Other;
    let shifted = M {
        shift: true,
        ..primary_of(p)
    };
    for (digit, typed, format) in [
        (7u8, '&', FormatKey::Ordered),
        (8, '*', FormatKey::Bullet),
        (9, '(', FormatKey::Quote),
    ] {
        let base = char::from(b'0' + digit);
        let pressed = Chord::pressed(true, true, false, true, false, Key::Char(typed));
        let chord = by_digit_key(p, pressed, digit, Some(base));
        assert_eq!(chord, pressed);
        assert_eq!(find(p, Scope::Window, chord), None, "{digit}");
        assert_eq!(
            on_digit_key(p, shifted, typed, digit, base),
            Some(Action::Box(BoxAction::Format(format)))
        );
    }
}

#[test]
fn bare_up_follows_the_up_setting() {
    for p in PLATFORMS {
        let primary = match p {
            Platform::Mac => Chord::cmd(Key::Up),
            Platform::Other => Chord::win(Key::Up),
        };
        let primary = Chord::pressed(true, p == Platform::Other, false, false, false, primary.key);
        let bare = Chord::bare(Key::Up);
        let shift = Chord::bare(Key::Up).shift();
        use BoxAction::{EditLast, FocusNewest};
        for (up, plain) in [
            (UpArrow::EditLast, EditLast),
            (UpArrow::MessageList, FocusNewest),
        ] {
            assert_eq!(box_action(p, bare, up), Some(plain), "{p:?} {up:?}");
            assert_eq!(box_action(p, shift, up), Some(FocusNewest));
            assert_eq!(box_action(p, primary, up), Some(EditLast), "Cmd+Up stays");
        }
        let rows = |up| {
            let all = sections(p, EnterKey::Sends, up, "");
            let keys = |label: &str| {
                let row = all.iter().flat_map(|s| &s.rows).find(|r| r.label == label);
                row.expect(label).keys.clone()
            };
            let note = all.iter().find_map(|s| s.note.clone()).unwrap();
            (
                keys("Edit your last message (empty box)"),
                keys("Focus the newest message (empty box)"),
                note,
            )
        };
        let name = |c: Chord| c.label(p);
        let cmd_up = name(match p {
            Platform::Mac => Chord::cmd(Key::Up),
            Platform::Other => Chord::win(Key::Up),
        });
        let (edit, focus, note) = rows(UpArrow::EditLast);
        assert_eq!(edit, [name(bare), cmd_up.clone()]);
        assert_eq!(focus, [name(shift)]);
        assert!(note.contains(&name(shift)), "{note}");
        let (edit, focus, note) = rows(UpArrow::MessageList);
        assert_eq!(edit, [cmd_up]);
        assert_eq!(focus, [name(bare), name(shift)]);
        assert!(note.contains(&format!("press {} in", name(bare))), "{note}");
    }
}
