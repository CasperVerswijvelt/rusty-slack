//! The keyboard between a conversation window and the main one, and inside such a window.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use support::windows::{self, handed, in_window, read};
use support::{focused_key, has_key, press, settle, settle_frames, wait};

const RANDOM: &str = "CDEMORND";

/// Tab in the window of `rt` until `key` has the focus.
fn tab_to(rt: &mut Runtime<State>, key: &str) {
    for _ in 0..100 {
        if focused_key(rt).as_deref() == Some(key) {
            return;
        }
        press(rt, Key::Tab, Mods::NONE);
    }
    panic!("{key} not reached with Tab");
}

/// The details of the window's conversation, opened from it with Tab and Space or by a click.
fn details(rt: &mut Runtime<State>, key: &str, keyboard: bool) {
    in_window(rt, key, |w| {
        if keyboard {
            tab_to(w, "header-name");
            press(w, Key::Text(" ".into()), Mods::NONE);
        } else {
            support::click(w, "header-name");
        }
    });
    handed(rt);
    wait(rt, "the details", |s| s.view_state().details.is_some());
    settle(rt);
    assert_eq!(rt.focused_window_key(), Some("main"));
}

fn close_details(rt: &mut Runtime<State>) {
    press(rt, Key::Escape, Mods::NONE);
    wait(rt, "no details", |s| s.view_state().details.is_none());
    settle(rt);
}

#[test]
fn closing_a_dialog_a_window_opened_goes_back_there() {
    for (keyboard, on) in [(true, "header-name"), (false, "composer-input")] {
        let mut rt = windows::launch();
        let key = windows::open(&mut rt, RANDOM);
        details(&mut rt, &key, keyboard);
        close_details(&mut rt);
        assert_eq!(rt.focused_window_key(), Some(key.as_str()), "{on}");
        in_window(&mut rt, &key, |w| {
            w.window_focus(true);
            settle_frames(w);
            assert_eq!(focused_key(w).as_deref(), Some(on));
        });
    }
}

#[test]
fn a_window_that_closed_meanwhile_is_not_gone_back_to() {
    let mut rt = windows::launch();
    let key = windows::open(&mut rt, RANDOM);
    details(&mut rt, &key, false);
    assert!(rt.request_close_window(&key));
    settle(&mut rt);
    close_details(&mut rt);
    assert_eq!(rt.focused_window_key(), Some("main"));
}

#[test]
fn return_on_a_windows_header_name_opens_the_details() {
    let mut rt = windows::launch();
    let key = windows::open(&mut rt, RANDOM);
    in_window(&mut rt, &key, |w| {
        tab_to(w, "header-name");
        press(w, Key::Enter, Mods::NONE);
    });
    handed(&mut rt);
    wait(&mut rt, "the details", |s| s.view_state().details.is_some());
}

/// What a window hands over that is no dialog is not waited on: a later dialog of the main
/// window keeps the person there.
#[test]
fn a_dialog_opened_later_in_the_main_window_stays_there() {
    let mut rt = windows::launch();
    let key = windows::open(&mut rt, RANDOM);
    in_window(&mut rt, &key, |w| {
        let mods = Mods {
            shift: true,
            ..support::primary()
        };
        press(w, Key::Command('t'), mods);
    });
    handed(&mut rt);
    wait(&mut rt, "Threads", |s| s.view_state().view.is_some());
    settle(&mut rt);
    press(&mut rt, Key::Command(','), support::primary());
    settle(&mut rt);
    assert!(has_key(&rt, "prefs"));
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.focused_window_key(), Some("main"));
}

/// Also when the pick is what the main window shows already.
#[test]
fn a_pick_in_a_dialog_a_window_opened_stays_in_main() {
    const GENERAL: &str = "CDEMOGEN";
    let mut rt = windows::launch();
    support::click(&mut rt, GENERAL);
    let key = windows::open(&mut rt, RANDOM);
    in_window(&mut rt, &key, |w| {
        let mods = Mods {
            shift: true,
            ..support::primary()
        };
        press(w, Key::Command('l'), mods);
    });
    handed(&mut rt);
    let row = format!("browse-{GENERAL}");
    wait(&mut rt, "the browser", |s| s.view_state().browser.is_some());
    settle(&mut rt);
    support::click(&mut rt, &row);
    wait(&mut rt, "no browser", |s| s.view_state().browser.is_none());
    settle(&mut rt);
    assert_eq!(rt.focused_window_key(), Some("main"));
}

#[test]
fn f6_in_a_window_walks_its_own_regions() {
    let mut rt = windows::launch();
    let key = windows::open(&mut rt, RANDOM);
    in_window(&mut rt, &key, |w| {
        assert_eq!(focused_key(w).as_deref(), Some("composer-input"));
        w.on_key = Some(rusty_slack::ui::on_key);
        let mut seen = Vec::new();
        for _ in 0..8 {
            press(w, Key::Function(6), Mods::NONE);
            settle_frames(w);
            let at = focused_key(w)
                .or_else(|| read(w, |s| s.focused_message().map(|ts| format!("message {ts}"))));
            seen.push(at.unwrap_or_default());
            if seen.last().is_some_and(|k| k == "composer-input") {
                break;
            }
        }
        assert_eq!(
            seen.last().map(String::as_str),
            Some("composer-input"),
            "{seen:?}"
        );
        assert!(seen.len() > 1, "{seen:?}");
        assert!(!seen.iter().any(String::is_empty), "{seen:?}");
    });
}
