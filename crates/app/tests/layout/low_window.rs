//! A window with few view points, here 1200x800 at twice the size: the formatting strip, then the
//! tabs and bookmarks make room for the messages.

use crate::support;
use rune::{Env, Runtime};
use rusty_slack::ui::{self, State, theme::MIN_WINDOW};
use support::{demo_state, focused_key, has_key, info, settle, wait};

/// A channel with bookmarks.
const GENERAL: &str = "CDEMOGEN";
const BOLD: &str = "format-bold";
const TAB: &str = "header-tab-messages";

fn open(size: (f32, f32)) -> Runtime<State> {
    let mut rt = Runtime::new(demo_state(), ui::view, size, Env::new(true, 1.0));
    rt.on_key = Some(ui::on_key);
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    settle(&mut rt);
    rt.click(GENERAL);
    wait(&mut rt, "the bookmarks", |s| {
        !s.view_state().bookmarks.is_empty()
    });
    settle(&mut rt);
    rt
}

/// 600x400 view points, or back to the window's own.
fn scale(rt: &mut Runtime<State>, to: f32) {
    rt.set_system_text_scale(to);
    settle(rt);
    settle(rt);
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    info(rt, key)
        .unwrap_or_else(|| panic!("{key} not shown"))
        .rect
}

#[test]
fn the_messages_keep_half_of_a_low_pane() {
    let mut rt = open((1200.0, 800.0));
    scale(&mut rt, 2.0);
    let list = rect(&rt, "composer")[1] - rect(&rt, "message-list")[1];
    let pane = rect(&rt, "main-slot")[3];
    assert!(list >= pane / 2.0, "{list} of {pane}");
    assert!(!has_key(&rt, BOLD) && !has_key(&rt, TAB));
    assert!(!has_key(&rt, "bookmark-add"));

    // What the header no longer shows is in its menu.
    rt.click("header-kebab");
    settle(&mut rt);
    for key in [
        "header-menu-files",
        "header-menu-pins",
        "header-menu-bookmarks",
    ] {
        assert!(has_key(&rt, key), "{key}");
    }
}

#[test]
fn nothing_folds_at_the_default_and_minimum_sizes() {
    for size in [(1200.0, 800.0), MIN_WINDOW] {
        let rt = open(size);
        for key in [BOLD, TAB, "bookmark-add"] {
            assert!(has_key(&rt, key), "{key} at {size:?}");
        }
    }
}

#[test]
fn aa_shows_the_strip_until_the_window_grows_and_keeps_the_choice() {
    let mut rt = open((1200.0, 800.0));
    // Hidden by choice.
    rt.click("composer-aa");
    settle(&mut rt);
    assert!(!has_key(&rt, BOLD));

    scale(&mut rt, 2.0);
    rt.click("composer-aa");
    settle(&mut rt);
    assert!(has_key(&rt, BOLD), "shown for this window");

    scale(&mut rt, 1.0);
    assert!(!has_key(&rt, BOLD), "the choice stands");
    rt.click("composer-aa");
    settle(&mut rt);
    scale(&mut rt, 2.0);
    assert!(!has_key(&rt, BOLD), "a low window folds it again");
}

#[test]
fn focus_in_what_folds_moves_to_the_composer() {
    for key in [BOLD, TAB] {
        let mut rt = open((1200.0, 800.0));
        rt.update(|_, tx| tx.focus(key, true));
        settle(&mut rt);
        assert_eq!(focused_key(&rt).as_deref(), Some(key));
        scale(&mut rt, 2.0);
        assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"), "{key}");
    }
}

#[test]
fn focus_in_a_strip_that_folds_as_the_window_grows_moves_to_the_composer() {
    let mut rt = open((1200.0, 800.0));
    // Hidden by choice, shown by Aa while the window is low.
    rt.click("composer-aa");
    settle(&mut rt);
    scale(&mut rt, 2.0);
    rt.click("composer-aa");
    settle(&mut rt);
    rt.update(|_, tx| tx.focus(BOLD, true));
    settle(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some(BOLD));
    scale(&mut rt, 1.0);
    assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"));
}
