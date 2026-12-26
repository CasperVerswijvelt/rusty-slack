//! Home, End, the page and day keys on a focused message, and Left out of a thread.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, day_neighbour, newest_message, oldest_message};
use support::{demo_runtime_keys, has_key, press, settle, type_text, wait};

fn key(rt: &mut Runtime<State>, key: Key, mods: Mods) {
    press(rt, key, mods);
    settle(rt);
}

/// #general with its newest message focused.
fn focused_newest() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    rt.click("CDEMOGEN");
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOGEN")
    });
    // The demo leaves a draft in #general: the box keys need it empty.
    key(&mut rt, Key::Command('a'), Mods::CMD);
    key(&mut rt, Key::Backspace, Mods::NONE);
    key(&mut rt, Key::Up, Mods::SHIFT);
    assert_eq!(focused(&rt), newest(&rt));
    rt
}

fn focused(rt: &Runtime<State>) -> String {
    rt.state
        .focused_message()
        .expect("a focused message")
        .to_string()
}

fn newest(rt: &Runtime<State>) -> String {
    newest_message(&rt.state.view_state().messages)
        .unwrap()
        .to_string()
}

fn at(rt: &Runtime<State>, ts: &str) -> usize {
    let rows = &rt.state.view_state().messages;
    rows.iter().position(|m| m.ts == ts).expect("a loaded row")
}

#[test]
fn home_and_end_go_to_the_first_and_newest_loaded_message() {
    let mut rt = focused_newest();
    rt.state.record_commands();
    let first = oldest_message(&rt.state.view_state().messages)
        .unwrap()
        .to_string();
    key(&mut rt, Key::Home, Mods::NONE);
    assert_eq!(focused(&rt), first);
    assert!(has_key(&rt, &first), "scrolled into view");
    // As with the arrows, older messages are asked for there.
    let asked = rt.state.sent_commands();
    assert!(asked.contains(&Command::LoadOlder), "{asked:?}");
    key(&mut rt, Key::End, Mods::NONE);
    assert_eq!(focused(&rt), newest(&rt));
    assert!(has_key(&rt, &newest(&rt)));
}

#[test]
fn page_keys_move_about_a_page() {
    let mut rt = focused_newest();
    let from = at(&rt, &focused(&rt));
    key(&mut rt, Key::PageUp, Mods::NONE);
    let up = focused(&rt);
    let page = from - at(&rt, &up);
    assert!(page > 1, "{page} messages");
    assert!(has_key(&rt, &up), "scrolled into view");
    key(&mut rt, Key::PageDown, Mods::NONE);
    assert!(at(&rt, &focused(&rt)) > at(&rt, &up));
}

#[test]
fn shift_page_keys_step_by_day() {
    let mut rt = focused_newest();
    let day = |rt: &Runtime<State>, forward| {
        let rows = &rt.state.view_state().messages;
        day_neighbour(rows, &focused(rt), forward)
            .unwrap()
            .to_string()
    };
    let want = day(&rt, false);
    assert_ne!(want, focused(&rt));
    key(&mut rt, Key::PageUp, Mods::SHIFT);
    assert_eq!(focused(&rt), want);
    let want = day(&rt, true);
    key(&mut rt, Key::PageDown, Mods::SHIFT);
    assert_eq!(focused(&rt), want);
}

#[test]
fn in_the_box_the_keys_stay_with_the_text() {
    let mut rt = demo_runtime_keys();
    type_text(&mut rt, "draft");
    for k in [Key::Home, Key::End, Key::PageUp, Key::Left] {
        key(&mut rt, k, Mods::NONE);
    }
    assert_eq!(rt.state.focused_message(), None);
    assert!(rt.state.composer_focused());
    assert_eq!(rt.state.composer_text(), "draft");
}

/// Opens #general's first thread and focuses its newest reply; returns the root's ts.
fn focused_reply() -> (Runtime<State>, String) {
    let mut rt = focused_newest();
    key(&mut rt, Key::Escape, Mods::NONE);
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
    wait(&mut rt, "the thread", |s| {
        s.view_state()
            .thread
            .as_ref()
            .is_some_and(|t| !t.rows.is_empty())
    });
    rt.click("thread-composer-input");
    settle(&mut rt);
    key(&mut rt, Key::Up, Mods::SHIFT);
    assert_ne!(focused(&rt), root);
    (rt, root)
}

#[test]
fn home_and_end_work_in_the_thread_pane() {
    let (mut rt, root) = focused_reply();
    let last = focused(&rt);
    key(&mut rt, Key::Home, Mods::NONE);
    assert_eq!(focused(&rt), root);
    key(&mut rt, Key::End, Mods::NONE);
    assert_eq!(focused(&rt), last);
}

#[test]
fn left_in_a_thread_focuses_its_message_in_the_channel() {
    let (mut rt, root) = focused_reply();
    key(&mut rt, Key::Left, Mods::NONE);
    assert_eq!(focused(&rt), root);
    assert!(rt.state.view_state().thread.is_some(), "the pane stays");
    // The channel's row now: Down goes on in the channel.
    key(&mut rt, Key::Down, Mods::NONE);
    assert!(at(&rt, &focused(&rt)) > at(&rt, &root));
    // Left does nothing in the channel.
    let here = focused(&rt);
    key(&mut rt, Key::Left, Mods::NONE);
    assert_eq!(focused(&rt), here);
}

#[test]
fn left_with_the_root_not_loaded_focuses_the_channels_box() {
    let (mut rt, root) = focused_reply();
    rt.state.edit_view(|v| v.messages.retain(|m| m.ts != root));
    rt.invalidate();
    settle(&mut rt);
    key(&mut rt, Key::Left, Mods::NONE);
    assert_eq!(rt.state.focused_message(), None);
    assert!(rt.state.composer_focused());
}
