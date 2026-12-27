//! Switching workspace and back keeps the reply field's focus, also when the thread covers the
//! channel. Headless, on demo data.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use support::{focused_key, launch, press, settle, type_text, wait};

const THREAD: &str = "thread-composer-input";

fn cmd(rt: &mut Runtime<State>, key: char) {
    press(rt, Key::Command(key), Mods::CMD);
    settle(rt);
}

/// Two demo workspaces in a window `width` wide.
fn demo(width: f32) -> Runtime<State> {
    let mut state = State::demo(None, false, chrono_tz::Tz::UTC, None);
    state.record_commands();
    let mut rt = launch(state, true);
    rt.set_viewport((width, 800.0), 1.0);
    settle(&mut rt);
    rt
}

/// Opens the newest thread of the shown channel.
fn open_thread(rt: &mut Runtime<State>) {
    let root = rt
        .state
        .view_state()
        .messages
        .iter()
        .rev()
        .find(|m| m.reply_count > 0)
        .expect("a thread root")
        .ts
        .clone();
    // At the bar's left end: the stuck day chip can lie over the middle of a bar at the top.
    let bar = support::info(rt, &format!("replies-{root}")).expect("the reply bar");
    let (x, y) = (bar.rect[0] + 20.0, bar.rect[1] + bar.rect[3] / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
    wait(rt, "the thread", |s| s.view_state().thread.is_some());
}

/// [`demo`] with a thread of the first workspace open.
fn with_thread(width: f32) -> Runtime<State> {
    let mut rt = demo(width);
    rt.click("CDEMOGEN");
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOGEN")
    });
    open_thread(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some(THREAD));
    rt
}

#[test]
fn switching_workspace_and_back_keeps_the_reply_field_focused() {
    // Over the channel, and beside it.
    for width in [1000.0, 1400.0] {
        let mut rt = with_thread(width);
        for round in 0..2 {
            cmd(&mut rt, '2');
            cmd(&mut rt, '1');
            assert_eq!(focused_key(&rt).as_deref(), Some(THREAD), "{width} {round}");
        }
        type_text(&mut rt, "on it");
        assert_eq!(rt.state.thread_composer_text(), "on it", "{width}");
    }
}

/// A focus the user took away is not brought back by the switch.
#[test]
fn switching_workspace_and_back_does_not_pull_focus_into_the_reply_field() {
    for width in [1000.0, 1400.0] {
        let mut rt = with_thread(width);
        rt.click("thread-header");
        settle(&mut rt);
        assert_ne!(focused_key(&rt).as_deref(), Some(THREAD));
        cmd(&mut rt, '2');
        cmd(&mut rt, '1');
        assert_ne!(focused_key(&rt).as_deref(), Some(THREAD), "{width}");
    }
}

/// The window's width holds for every workspace: a thread opened in one just switched to covers
/// the channel at once and its reply field gets the focus.
#[test]
fn a_thread_opened_right_after_a_switch_covers_the_channel_and_takes_focus() {
    let mut rt = demo(1000.0);
    cmd(&mut rt, '2');
    open_thread(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some(THREAD));
}

#[test]
fn narrowing_in_another_workspace_keeps_the_reply_field_focused() {
    let mut rt = with_thread(1400.0);
    cmd(&mut rt, '2');
    rt.set_viewport((1000.0, 800.0), 1.0);
    settle(&mut rt);
    cmd(&mut rt, '1');
    assert_eq!(focused_key(&rt).as_deref(), Some(THREAD));
    type_text(&mut rt, "on it");
    assert_eq!(rt.state.thread_composer_text(), "on it");
}
