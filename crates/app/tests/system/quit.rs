//! A quit while typed text cannot be written is held and asked about (`ui/quit_confirm.rs`).
//! The demo cache refuses writes, as a full disk does.

use crate::support;

use rune::{Key, Mods, QuitReason, QuitResponse, Runtime};
use rusty_slack::ui::{self, State};
use support::{
    click, demo_runtime, focused_key, has_key, has_text, launch, press, settle, settle_frames,
    type_text, wait_synced,
};

const ONE: &str = "1 text you typed isn't saved yet: the disk is full or can't be written.";
const AGAIN: &str = "Tried again: it still can't be saved.";

fn refusing() -> Runtime<State> {
    refusing_in(demo_runtime())
}

fn refusing_in(mut rt: Runtime<State>) -> Runtime<State> {
    wait_synced(&mut rt);
    rt.state.refuse_writes(true);
    type_text(&mut rt, "unsent");
    settle(&mut rt);
    rt
}

fn quit(rt: &mut Runtime<State>, reason: QuitReason) -> QuitResponse {
    let mut answer = None;
    rt.update(|s, tx| answer = Some(ui::on_quit_request(s, reason, tx)));
    settle_frames(rt);
    answer.expect("the hook ran")
}

#[test]
fn a_quit_with_unwritten_text_is_held_and_quit_anyway_quits() {
    let mut rt = refusing();
    assert_eq!(quit(&mut rt, QuitReason::User), QuitResponse::Defer);
    assert!(has_key(&rt, "quit-confirm"));
    assert!(has_text(&rt, ONE));
    assert_eq!(
        focused_key(&rt).as_deref(),
        Some("quit-confirm-retry"),
        "Try again is the default"
    );
    // A second quit does not stack a dialog.
    assert_eq!(quit(&mut rt, QuitReason::User), QuitResponse::Defer);
    let dialogs = rt.elements().into_iter().filter(|e| !e.exiting);
    let dialogs = dialogs.filter(|e| e.key.as_deref() == Some("quit-confirm"));
    assert_eq!(dialogs.count(), 1);
    assert_eq!(rt.state.quit_count(), 0);
    click(&mut rt, "quit-confirm-anyway");
    assert_eq!(rt.state.quit_count(), 1);
}

#[test]
fn try_again_says_it_failed_then_quits_once_there_is_room() {
    let mut rt = refusing();
    quit(&mut rt, QuitReason::User);
    press(&mut rt, Key::Enter, Mods::NONE);
    settle_frames(&mut rt);
    assert_eq!(rt.state.quit_count(), 0);
    assert!(has_text(&rt, AGAIN));
    rt.state.refuse_writes(false);
    press(&mut rt, Key::Enter, Mods::NONE);
    settle_frames(&mut rt);
    assert_eq!(rt.state.quit_count(), 1);
    assert!(!has_key(&rt, "quit-confirm"));
}

#[test]
fn escape_keeps_the_app_open_and_a_hidden_window_is_shown() {
    let mut rt = refusing();
    rt.state.window_closed();
    quit(&mut rt, QuitReason::User);
    assert!(!rt.state.is_window_closed());
    press(&mut rt, Key::Escape, Mods::NONE);
    settle_frames(&mut rt);
    assert!(!has_key(&rt, "quit-confirm"));
    assert_eq!(rt.state.quit_count(), 0);
}

#[test]
fn texts_of_every_workspace_add_up() {
    let two = State::demo(None, false, chrono_tz::Tz::UTC, None);
    let mut rt = refusing_in(launch(two, false));
    rt.click("workspace-tile-TDEMO2");
    settle(&mut rt);
    type_text(&mut rt, "more");
    settle(&mut rt);
    quit(&mut rt, QuitReason::User);
    assert!(has_text(
        &rt,
        "2 texts you typed aren't saved yet: the disk is full or can't be written."
    ));
}

#[test]
fn only_unwritten_text_holds_a_quit_and_never_a_session_end() {
    let mut rt = demo_runtime();
    wait_synced(&mut rt);
    assert_eq!(quit(&mut rt, QuitReason::User), QuitResponse::Quit);
    type_text(&mut rt, "written");
    assert_eq!(quit(&mut rt, QuitReason::User), QuitResponse::Quit);
    let mut rt = refusing();
    assert_eq!(quit(&mut rt, QuitReason::SessionEnd), QuitResponse::Quit);
    assert!(!has_key(&rt, "quit-confirm"));
}
