//! F6 into the main pane lands on a message, whatever the box holds and without scrolling.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use support::{demo_runtime_keys, focused_key, press, primary, settle, type_text, wait_synced};

fn channel() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    wait_synced(&mut rt);
    rt
}

fn key(rt: &mut Runtime<State>, key: Key, mods: Mods) {
    press(rt, key, mods);
    settle(rt);
}

fn newest(rt: &Runtime<State>) -> String {
    let rows = &rt.state.view_state().messages;
    slack_core::newest_message(rows)
        .expect("a message")
        .to_string()
}

/// F6 until the focus is on a row of the sidebar.
fn to_sidebar(rt: &mut Runtime<State>) {
    let open = rt.state.view_state().selected.clone();
    for _ in 0..8 {
        key(rt, Key::Function(6), Mods::NONE);
        if focused_key(rt) == open {
            return;
        }
    }
    panic!("F6 never reached the sidebar");
}

#[test]
fn f6_from_the_sidebar_and_back_from_the_box_go_to_the_messages_with_a_draft() {
    let mut rt = channel();
    type_text(&mut rt, "a draft");
    let newest = newest(&rt);
    to_sidebar(&mut rt);
    key(&mut rt, Key::Function(6), Mods::NONE);
    assert_eq!(rt.state.focused_message(), Some(newest.as_str()));
    key(&mut rt, Key::Function(6), Mods::NONE);
    assert!(rt.state.composer_focused(), "on to the box");
    key(&mut rt, Key::Function(6), Mods::SHIFT);
    assert_eq!(rt.state.focused_message(), Some(newest.as_str()));
    key(&mut rt, Key::Function(6), Mods::SHIFT);
    let open = rt.state.view_state().selected.clone();
    assert_eq!(focused_key(&rt), open, "back to the sidebar");
    assert_eq!(rt.state.composer_text(), "a draft");
}

#[test]
fn f6_goes_back_to_the_message_it_was_on() {
    let mut rt = channel();
    let newest = newest(&rt);
    key(&mut rt, Key::Up, Mods::SHIFT);
    key(&mut rt, Key::Up, Mods::NONE);
    let older = rt.state.focused_message().expect("a message").to_string();
    assert_ne!(older, newest);
    key(&mut rt, Key::Function(6), Mods::NONE);
    assert!(rt.state.composer_focused());
    key(&mut rt, Key::Function(6), Mods::SHIFT);
    assert_eq!(rt.state.focused_message(), Some(older.as_str()));
}

/// The path of the focused element, empty with none.
fn path(rt: &Runtime<State>) -> String {
    let found = rt.elements().into_iter().find(|e| e.focused);
    found.map_or_else(String::new, |e| e.path)
}

#[test]
fn shift_f6_from_a_message_goes_to_the_region_before_it() {
    // Beside a side list, then with the sidebar hidden.
    for (hidden, region) in [(false, "/sidebar-pane/"), (true, "/rail/")] {
        let mut rt = channel();
        if hidden {
            let mods = Mods {
                shift: true,
                ..primary()
            };
            key(&mut rt, Key::Command('d'), mods);
        } else {
            rt.click("rail-tile-DMs");
            support::wait(&mut rt, "the list", |s| s.view_state().side.is_some());
            settle(&mut rt);
            rt.click("composer-input");
            settle(&mut rt);
        }
        key(&mut rt, Key::Up, Mods::SHIFT);
        assert!(rt.state.focused_message().is_some(), "{region}");
        key(&mut rt, Key::Function(6), Mods::SHIFT);
        assert!(path(&rt).contains(region), "{region}: {:?}", path(&rt));
    }
}
