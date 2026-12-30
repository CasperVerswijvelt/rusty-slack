//! The keyboard inside a conversation window, and from it to the main one.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use support::windows::{self, handed, in_window, read};
use support::{focused_key, press, settle_frames, wait};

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
