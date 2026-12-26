//! The keys for actions that had none: react, open the thread, the rail's views and the
//! workspace menu. Headless, on the demo workspace.

use crate::support;
use rune::{Key, KeyEvent, Mods, PhysicalInput, PhysicalKeyCode, Runtime};
use rusty_slack::ui::State;
use slack_core::{ActivityFilter, Command, FilesCommand, LaterTab, ViewKind};
use support::{
    demo_runtime_keys, focused_key, has_key, launch, press, primary, settle, type_text, wait,
};

const PICKER: &str = "emoji-picker";
const CMD_SHIFT: Mods = Mods {
    cmd: true,
    shift: true,
    ..Mods::NONE
};

fn react(rt: &mut Runtime<State>) {
    press(rt, Key::Command('\\'), CMD_SHIFT);
    settle(rt);
}

fn esc(rt: &mut Runtime<State>) {
    press(rt, Key::Escape, Mods::NONE);
    settle(rt);
}

fn newest(rt: &Runtime<State>) -> String {
    rt.state.view_state().messages.last().unwrap().ts.clone()
}

fn target(rt: &Runtime<State>) -> Option<String> {
    rt.state.picker_message().map(str::to_string)
}

/// Opens #general and its thread; returns the newest reply's ts.
fn open_thread(rt: &mut Runtime<State>) -> String {
    rt.click("CDEMOGEN");
    wait(rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOGEN")
    });
    let root = rt
        .state
        .view_state()
        .messages
        .iter()
        .find(|m| m.reply_count > 0)
        .expect("a thread root")
        .ts
        .clone();
    rt.click(&format!("replies-{root}"));
    wait(rt, "the thread", |s| s.view_state().thread.is_some());
    let thread = rt.state.view_state().thread.as_ref().unwrap();
    thread.rows.last().unwrap().ts.clone()
}

#[test]
fn react_takes_the_newest_message_and_gives_the_box_the_focus_back() {
    let mut rt = demo_runtime_keys();
    type_text(&mut rt, "draft");
    let ts = newest(&rt);
    react(&mut rt);
    assert_eq!(target(&rt), Some(ts));
    esc(&mut rt);
    assert!(!has_key(&rt, PICKER));
    assert!(rt.state.composer_focused());
    type_text(&mut rt, "!");
    assert_eq!(rt.state.composer_text(), "draft!");
}

#[test]
fn react_takes_the_focused_message() {
    let mut rt = demo_runtime_keys();
    press(&mut rt, Key::Up, Mods::SHIFT);
    press(&mut rt, Key::Up, Mods::NONE);
    settle(&mut rt);
    let focused = rt.state.focused_message().map(str::to_string);
    assert_ne!(focused, Some(newest(&rt)));
    react(&mut rt);
    assert_eq!(target(&rt), focused);
}

#[test]
fn react_from_the_reply_box_takes_the_thread_and_returns_there() {
    let mut rt = demo_runtime_keys();
    let reply = open_thread(&mut rt);
    rt.click("thread-composer-input");
    settle(&mut rt);
    let from = focused_key(&rt);
    react(&mut rt);
    assert_eq!(target(&rt), Some(reply));
    esc(&mut rt);
    assert_eq!(focused_key(&rt), from);
}

#[test]
fn react_takes_the_newest_message_in_sight() {
    let mut rt = demo_runtime_keys();
    rt.click("CDEMOGEN");
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOGEN")
    });
    let newest = newest(&rt);
    for _ in 0..60 {
        rt.wheel(600.0, 300.0, 400.0);
        rt.frame(1.0 / 60.0);
    }
    wait(&mut rt, "the older page", |s| {
        !s.view_state().messages.is_empty()
    });
    assert!(!has_key(&rt, &newest), "the newest row is out of sight");
    react(&mut rt);
    let got = target(&rt).expect("a message in sight");
    assert_ne!(got, newest);
    assert!(has_key(&rt, &got));
}

#[test]
fn react_accepts_the_alternates_and_the_backslash_key() {
    for c in ['|', '`', '~'] {
        let mut rt = demo_runtime_keys();
        press(&mut rt, Key::Command(c), CMD_SHIFT);
        settle(&mut rt);
        assert!(has_key(&rt, PICKER), "{c}");
    }
    // A layout whose backslash key types something else.
    let mut rt = demo_runtime_keys();
    let input = PhysicalInput::Key {
        key: PhysicalKeyCode::Backslash,
        mods: CMD_SHIFT,
        pressed: true,
        repeat: false,
        text: None,
        consumed_mods: Default::default(),
    };
    let ev = KeyEvent {
        key: Key::Command('\u{b5}'),
        mods: CMD_SHIFT,
    };
    rt.physical_key_input(input, ev, None);
    settle(&mut rt);
    assert!(has_key(&rt, PICKER));
}

#[test]
fn react_does_nothing_without_a_message_or_under_a_modal() {
    let mut rt = demo_runtime_keys();
    rt.state.record_commands();
    press(&mut rt, Key::Command(','), Mods::CMD);
    settle(&mut rt);
    react(&mut rt);
    assert!(!has_key(&rt, PICKER));
    esc(&mut rt);
    press(&mut rt, Key::Command('a'), CMD_SHIFT);
    wait(&mut rt, "Unreads", |s| {
        s.shown_view() == Some(ViewKind::Unreads)
    });
    react(&mut rt);
    assert!(!has_key(&rt, PICKER));
}

#[test]
fn right_opens_the_thread_of_a_focused_message_only() {
    let mut rt = demo_runtime_keys();
    press(&mut rt, Key::Right, Mods::NONE);
    settle(&mut rt);
    assert!(rt.state.view_state().thread.is_none());
    press(&mut rt, Key::Up, Mods::SHIFT);
    press(&mut rt, Key::Right, Mods::NONE);
    wait(&mut rt, "the thread", |s| s.view_state().thread.is_some());
}

/// The rail's digit keys: Ctrl on macOS, Alt elsewhere.
fn rail_digit(rt: &mut Runtime<State>, d: char) {
    let mods = if cfg!(target_os = "macos") {
        Mods::CTRL
    } else {
        Mods::ALT
    };
    press(rt, Key::Command(d), mods);
    settle(rt);
}

fn page(rt: &mut Runtime<State>, key: Key) {
    let mods = if cfg!(target_os = "macos") {
        Mods::CTRL
    } else {
        Mods::CMD
    };
    press(rt, key, mods);
    settle(rt);
}

/// The view shown, or else the side list.
fn on_tab(rt: &Runtime<State>) -> Option<ViewKind> {
    let v = rt.state.view_state();
    v.view
        .as_ref()
        .map(|d| d.kind)
        .or(v.side.as_ref().map(|d| d.kind))
}

fn until_tab(rt: &mut Runtime<State>, want: Option<ViewKind>) {
    wait(rt, "the view", move |s| {
        let v = s.view_state();
        let on = v
            .view
            .as_ref()
            .map(|d| d.kind)
            .or(v.side.as_ref().map(|d| d.kind));
        on == want
    });
}

#[test]
fn ctrl_digits_and_page_keys_walk_the_rail() {
    let dms = Some(ViewKind::Dms);
    let activity = Some(ViewKind::Activity(ActivityFilter::All));
    let later = Some(ViewKind::Later(LaterTab::InProgress));
    let files = Some(ViewKind::Files);
    let mut rt = demo_runtime_keys();
    for (d, want) in [('2', dms), ('3', activity), ('4', later), ('5', files)] {
        rail_digit(&mut rt, d);
        until_tab(&mut rt, want);
    }
    for want in [None, dms, activity] {
        page(&mut rt, Key::PageDown);
        until_tab(&mut rt, want);
    }
    for want in [dms, None, files] {
        page(&mut rt, Key::PageUp);
        until_tab(&mut rt, want);
    }
}

#[test]
fn the_rail_keys_do_nothing_under_a_modal() {
    let mut rt = demo_runtime_keys();
    press(&mut rt, Key::Command(','), Mods::CMD);
    settle(&mut rt);
    rail_digit(&mut rt, '2');
    page(&mut rt, Key::PageDown);
    assert_eq!(on_tab(&rt), None);
}

#[test]
fn cmd_shift_s_opens_and_closes_the_workspace_menu() {
    let mut rt = demo_runtime_keys();
    type_text(&mut rt, "draft");
    press(&mut rt, Key::Command('s'), CMD_SHIFT);
    settle(&mut rt);
    assert!(has_key(&rt, "workspace-menu"));
    press(&mut rt, Key::Command('s'), CMD_SHIFT);
    settle(&mut rt);
    assert!(!has_key(&rt, "workspace-menu"));
    type_text(&mut rt, "!");
    assert_eq!(rt.state.composer_text(), "draft!");
    // It takes over from the profile menu.
    rt.click("rail-self");
    settle(&mut rt);
    press(&mut rt, Key::Command('s'), CMD_SHIFT);
    settle(&mut rt);
    assert!(has_key(&rt, "workspace-menu"));
    assert!(!has_key(&rt, "profile-menu"));
    press(&mut rt, Key::Command('s'), CMD_SHIFT);
    settle(&mut rt);
    press(&mut rt, Key::Command(','), Mods::CMD);
    settle(&mut rt);
    press(&mut rt, Key::Command('s'), CMD_SHIFT);
    settle(&mut rt);
    assert!(!has_key(&rt, "workspace-menu"));
}

/// The number row key `key` with `mods`, typing `c`; `base` is what it types unmodified.
fn number_key(rt: &mut Runtime<State>, key: PhysicalKeyCode, mods: Mods, (c, base): (char, char)) {
    let input = PhysicalInput::Key {
        key,
        mods,
        pressed: true,
        repeat: false,
        text: None,
        consumed_mods: Default::default(),
    };
    let ev = KeyEvent {
        key: Key::Command(c),
        mods,
    };
    rt.physical_key_input(input, ev, Some(base));
    settle(rt);
}

fn team(rt: &Runtime<State>) -> String {
    rt.state.view_state().team_id.clone()
}

#[test]
fn the_number_row_switches_workspaces_where_digits_need_shift() {
    use PhysicalKeyCode as P;
    // Two workspaces.
    let mut state = State::demo(None, false, chrono_tz::Tz::UTC, None);
    state.record_commands();
    let mut rt = launch(state, true);
    number_key(&mut rt, P::Digit2, primary(), ('é', 'é'));
    assert_eq!(team(&rt), "TDEMO2");
    number_key(&mut rt, P::Digit1, primary(), ('&', '&'));
    assert_eq!(team(&rt), "TDEMO");
    // QWERTY, and a key with no place (scripts, accessibility).
    number_key(&mut rt, P::Digit2, primary(), ('2', '2'));
    assert_eq!(team(&rt), "TDEMO2");
    press(&mut rt, Key::Command('1'), primary());
    settle(&mut rt);
    assert_eq!(team(&rt), "TDEMO");
}

#[test]
fn shift_and_8_on_azerty_makes_a_list_and_no_switch() {
    let mut rt = demo_runtime_keys();
    type_text(&mut rt, "one");
    let shifted = primary().union(Mods::SHIFT);
    number_key(&mut rt, PhysicalKeyCode::Digit8, shifted, ('8', '_'));
    assert_eq!(team(&rt), "TDEMO");
    let doc = format!("{:?}", rt.state.composer_doc());
    assert!(doc.contains("Bullet") || doc.contains("List"), "{doc}");
    assert_eq!(rt.state.composer_text(), "one");
}

#[test]
fn azerty_zooms_reset_on_its_0_key_and_out_on_its_6_key() {
    use PhysicalKeyCode as P;
    let mut rt = demo_runtime_keys();
    type_text(&mut rt, "one");
    number_key(&mut rt, P::Digit6, primary(), ('-', '-'));
    assert!(rt.state.zoom_percent() < 100);
    number_key(&mut rt, P::Digit0, primary(), ('à', 'à'));
    assert_eq!(rt.state.zoom_percent(), 100);
    assert_eq!(team(&rt), "TDEMO");
    assert_eq!(rt.state.composer_text(), "one");
}

#[test]
fn cmd_shift_j_opens_the_downloads_folder_from_the_box_and_a_message() {
    let mut rt = demo_runtime_keys();
    rt.state.record_commands();
    let opened = |rt: &Runtime<State>| {
        support::count(rt, |c| {
            matches!(c, Command::Files(FilesCommand::OpenDownloadsFolder))
        })
    };
    type_text(&mut rt, "draft");
    press(&mut rt, Key::Command('j'), CMD_SHIFT);
    settle(&mut rt);
    assert_eq!(opened(&rt), 1);
    assert_eq!(rt.state.composer_text(), "draft");
    press(&mut rt, Key::Up, Mods::SHIFT);
    press(&mut rt, Key::Command('j'), CMD_SHIFT);
    settle(&mut rt);
    assert_eq!(opened(&rt), 2);
    // Behind a dialog it does nothing.
    press(&mut rt, Key::Command(','), Mods::CMD);
    settle(&mut rt);
    press(&mut rt, Key::Command('j'), CMD_SHIFT);
    settle(&mut rt);
    assert_eq!(opened(&rt), 2);
}

/// Ctrl+T is jump off macOS only; the table's tests cover that platform everywhere.
#[cfg(not(target_os = "macos"))]
#[test]
fn ctrl_t_jumps() {
    let mut rt = demo_runtime_keys();
    press(&mut rt, Key::Command('t'), primary());
    settle(&mut rt);
    assert!(has_key(&rt, "search-menu"));
}
