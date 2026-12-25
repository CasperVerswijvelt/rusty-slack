//! The list of shortcuts (Cmd+/). Headless, on the demo workspace.

use crate::support;
use rune::{Key, KeyEvent, Mods, PhysicalInput, PhysicalKeyCode, Runtime};
use rusty_slack::ui::State;
use slack_core::shortcuts::{self, Action, BoxAction, Platform};
use support::{click, demo_runtime_keys, focused_key, has_key, has_text, press, settle, type_text};

const LIST: &str = "shortcuts";
const FIND: &str = "shortcuts-find";

fn slash(rt: &mut Runtime<State>) {
    press(rt, Key::Command('/'), Mods::CMD);
    settle(rt);
}

fn esc(rt: &mut Runtime<State>) {
    press(rt, Key::Escape, Mods::NONE);
    settle(rt);
}

/// What a screen reader says for each row shown.
fn rows(rt: &Runtime<State>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && e.role == "listitem")
        .filter_map(|e| e.label)
        .collect()
}

#[test]
fn cmd_slash_toggles_the_list_and_keeps_the_draft_and_focus() {
    let mut rt = demo_runtime_keys();
    type_text(&mut rt, "draft");
    slash(&mut rt);
    assert!(has_key(&rt, LIST));
    assert_eq!(focused_key(&rt).as_deref(), Some(FIND));
    assert!(has_text(&rt, "Keyboard shortcuts"));
    slash(&mut rt);
    assert!(!has_key(&rt, LIST));
    assert!(rt.state.composer_focused());
    type_text(&mut rt, "!");
    assert_eq!(rt.state.composer_text(), "draft!");
}

#[test]
fn esc_closes_the_list_and_it_opens_clear_again() {
    let mut rt = demo_runtime_keys();
    slash(&mut rt);
    let all = rows(&rt).len();
    type_text(&mut rt, "strike");
    settle(&mut rt);
    assert_eq!(rows(&rt).len(), 1, "{:?}", rows(&rt));
    esc(&mut rt);
    assert!(!has_key(&rt, LIST));
    assert!(rt.state.composer_focused());
    assert_eq!(rt.state.composer_text(), "");
    slash(&mut rt);
    assert_eq!(rows(&rt).len(), all);
}

#[test]
fn find_narrows_the_rows_and_says_when_none_match() {
    let mut rt = demo_runtime_keys();
    slash(&mut rt);
    type_text(&mut rt, "STRIKE");
    settle(&mut rt);
    assert!(rows(&rt)[0].starts_with("Strikethrough"), "{:?}", rows(&rt));
    type_text(&mut rt, "zzz");
    settle(&mut rt);
    assert!(rows(&rt).is_empty());
    assert!(has_text(&rt, "No shortcuts match"));
}

#[test]
fn the_enter_rows_follow_the_setting() {
    let mut rt = demo_runtime_keys();
    let new_line = |rt: &mut Runtime<State>| {
        slash(rt);
        let row = rows(rt)
            .into_iter()
            .find(|r| r.starts_with("New line"))
            .expect("the New line row");
        esc(rt);
        row
    };
    let sends = new_line(&mut rt);
    press(&mut rt, Key::Command(','), Mods::CMD);
    settle(&mut rt);
    rt.click("prefs-nav-messages");
    settle(&mut rt);
    rt.update(|_, tx| tx.scroll_into_view("prefs-enter-newline"));
    settle(&mut rt);
    rt.click("prefs-enter-newline");
    settle(&mut rt);
    esc(&mut rt);
    let adds = new_line(&mut rt);
    assert_eq!(adds.matches(", ").count(), sends.matches(", ").count() + 1);
}

#[test]
fn page_keys_scroll_the_list() {
    let mut rt = demo_runtime_keys();
    slash(&mut rt);
    let top = |rt: &Runtime<State>| {
        let first = rt.elements().into_iter().find(|e| e.role == "listitem");
        first.expect("a row").rect[1]
    };
    let at = top(&rt);
    press(&mut rt, Key::PageDown, Mods::NONE);
    settle(&mut rt);
    let paged = top(&rt);
    assert!(paged < at, "{paged} < {at}");
    press(&mut rt, Key::Up, Mods::NONE);
    settle(&mut rt);
    assert!(top(&rt) > paged);
    press(&mut rt, Key::Down, Mods::NONE);
    settle(&mut rt);
    assert!(top(&rt) < at);
}

#[test]
fn nothing_opens_over_another_modal() {
    let mut rt = demo_runtime_keys();
    press(&mut rt, Key::Command(','), Mods::CMD);
    settle(&mut rt);
    slash(&mut rt);
    assert!(!has_key(&rt, LIST));
}

#[test]
fn a_shifted_slash_counts() {
    let mut rt = demo_runtime_keys();
    press(&mut rt, Key::Command('?'), Mods::CMD.union(Mods::SHIFT));
    settle(&mut rt);
    assert!(has_key(&rt, LIST));
}

/// Cmd+Shift+7 on a German layout types "/".
fn german_slash(rt: &mut Runtime<State>) {
    let mods = Mods::CMD.union(Mods::SHIFT);
    let input = PhysicalInput::Key {
        key: PhysicalKeyCode::Digit7,
        mods,
        pressed: true,
        repeat: false,
        text: None,
        consumed_mods: Default::default(),
    };
    let ev = KeyEvent {
        key: Key::Command('/'),
        mods,
    };
    rt.physical_key_input(input, ev, None);
    settle(rt);
}

#[test]
fn in_a_box_the_numbered_list_wins_over_a_slash_on_the_7_key() {
    let mut rt = demo_runtime_keys();
    type_text(&mut rt, "one");
    german_slash(&mut rt);
    assert!(!has_key(&rt, LIST));
    let doc = format!("{:?}", rt.state.composer_doc());
    assert!(doc.contains("Ordered") || doc.contains("List"), "{doc}");
}

#[test]
fn outside_a_box_a_slash_on_the_7_key_opens_the_list() {
    let mut rt = demo_runtime_keys();
    press(&mut rt, Key::Up, Mods::SHIFT);
    settle(&mut rt);
    assert!(rt.state.focused_message().is_some());
    german_slash(&mut rt);
    assert!(has_key(&rt, LIST));
}

#[test]
fn the_workspace_menu_opens_the_list() {
    let mut rt = demo_runtime_keys();
    rt.click("workspace-tile-TDEMO");
    settle(&mut rt);
    click(&mut rt, "workspace-menu-shortcuts");
    settle(&mut rt);
    assert!(!has_key(&rt, "workspace-menu"));
    assert!(has_key(&rt, LIST));
    assert_eq!(focused_key(&rt).as_deref(), Some(FIND));
}

#[test]
fn a_filtered_list_still_says_the_keys_need_a_focused_message() {
    let mut rt = demo_runtime_keys();
    slash(&mut rt);
    type_text(&mut rt, "edit your message");
    settle(&mut rt);
    assert_eq!(rows(&rt).len(), 1, "{:?}", rows(&rt));
    assert!(has_text(&rt, "With a message focused"));
    let key = shortcuts::label(Platform::here(), Action::Box(BoxAction::FocusNewest));
    assert!(has_text(
        &rt,
        &format!("To focus one, press {key} in an empty message box")
    ));
}

#[test]
fn f1_toggles_the_list_too() {
    let mut rt = demo_runtime_keys();
    type_text(&mut rt, "draft");
    press(&mut rt, Key::Function(1), Mods::NONE);
    settle(&mut rt);
    assert!(has_key(&rt, LIST));
    press(&mut rt, Key::Function(1), Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, LIST));
    assert!(rt.state.composer_focused());
}
