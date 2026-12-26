//! Cmd+Z in an empty message box takes back the message just sent. Headless, on demo data.

use crate::support;
use rune::{Key, KeyEvent, Mods, PhysicalInput, PhysicalKeyCode, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, Doc};
use std::time::{Duration, Instant};
use support::{count, demo_runtime_keys, press, primary, settle, type_text, wait_sent};

fn undo(rt: &mut Runtime<State>) {
    press(rt, Key::Command('z'), primary());
}

/// The auto-repeat of a held Undo.
fn undo_repeats(rt: &mut Runtime<State>) {
    let (key, mods) = (Key::Command('z'), primary());
    let input = PhysicalInput::Key {
        key: PhysicalKeyCode::KeyZ,
        mods,
        pressed: true,
        repeat: true,
        text: None,
        consumed_mods: Default::default(),
    };
    rt.physical_key_input(input, KeyEvent { key, mods }, None);
    rt.frame(1.0 / 60.0);
}

fn asked(rt: &Runtime<State>) -> usize {
    count(rt, |c| matches!(c, Command::TakeBack(_)))
}

fn rows(rt: &Runtime<State>) -> usize {
    rt.state.view_state().messages.len()
}

fn send(rt: &mut Runtime<State>, text: &str) {
    press(rt, Key::Enter, Mods::NONE);
    wait_sent(rt, text, |s| &s.view_state().messages);
}

#[test]
fn an_empty_box_takes_the_message_back_as_it_was_written() {
    let mut rt = demo_runtime_keys();
    let before = rows(&rt);
    let doc = Doc::from_mrkdwn("Hi <@U1>, *bold* and <https://example.com|the link> :tada: end");
    rt.state.set_composer_doc(&doc);
    settle(&mut rt);
    let written = rt.state.composer_doc();
    send(&mut rt, "end");
    assert_eq!(rows(&rt), before + 1);
    rt.take_announcements();

    undo(&mut rt);
    // Held on: once is all.
    undo_repeats(&mut rt);
    assert_eq!(asked(&rt), 1);
    // The wake-up itself, which has something to say.
    let deadline = Instant::now() + Duration::from_secs(20);
    while rt.state.view_state().taken_back == 0 {
        assert!(Instant::now() < deadline, "the text did not come back");
        std::thread::sleep(Duration::from_millis(5));
        rt.update(|s, tx| s.wake_refresh(tx, false));
    }
    settle(&mut rt);
    assert_eq!(rt.state.composer_doc(), written);
    assert_eq!(rows(&rt), before);
    let said = rt.take_announcements().into_iter();
    assert_eq!(said.filter(|a| a.0 == "Message taken back").count(), 1);
    // The focus stayed in the box: typing goes on after the text.
    type_text(&mut rt, "!");
    assert!(rt.state.composer_text().ends_with("end!"));
}

#[test]
fn undo_in_the_box_comes_first() {
    let mut rt = demo_runtime_keys();
    type_text(&mut rt, "sent");
    send(&mut rt, "sent");
    let after = rows(&rt);
    type_text(&mut rt, "typo");
    undo(&mut rt);
    assert_eq!(rt.state.composer_text(), "", "the typing is undone");
    // Emptied by hand: the box can still undo that.
    type_text(&mut rt, "x");
    press(&mut rt, Key::Backspace, Mods::NONE);
    undo(&mut rt);
    assert_eq!(rt.state.composer_text(), "x");
    // Held: it empties the box and stops there.
    undo_repeats(&mut rt);
    undo_repeats(&mut rt);
    assert_eq!(rt.state.composer_text(), "");
    assert_eq!((asked(&rt), rows(&rt)), (0, after));
}
