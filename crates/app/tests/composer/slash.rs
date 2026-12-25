//! Slash commands from the composer: the run, the ephemeral reply row, Dismiss and `/status`.
//! Headless, on demo data (the demo answers `chat.command` locally).

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::Command;
use support::{demo_runtime, has_key, press, settle, type_text, wait};

/// Types `/poll "q"` and sends it; the field is clear and the command went out.
fn run_poll(rt: &mut Runtime<State>) {
    type_text(rt, "/poll \"q\"");
    press(rt, Key::Enter, Mods::NONE);
}

fn reply_key(rt: &Runtime<State>) -> Option<String> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.key)
        .find(|k| k.starts_with("ephemeral-dismiss-"))
}

#[test]
fn slash_command_runs_and_shows_reply() {
    let mut rt = demo_runtime();
    assert!(reply_key(&rt).is_none(), "no reply before a command");
    run_poll(&mut rt);
    assert_eq!(rt.state.composer_text(), "");
    assert!(
        rt.state
            .sent_commands()
            .iter()
            .any(|c| matches!(c, Command::RunSlash { .. })),
        "the command runs"
    );
    assert!(
        !rt.state
            .sent_commands()
            .iter()
            .any(|c| matches!(c, Command::SendDoc { .. })),
        "it is not sent as a message"
    );
    wait(&mut rt, "the reply", |s| {
        !s.view_state().ephemerals.is_empty()
    });
    assert!(reply_key(&rt).is_some(), "the reply row is drawn");
    assert!(has_key(&rt, "ephemerals"));
}

#[test]
fn dismiss_removes_reply() {
    let mut rt = demo_runtime();
    run_poll(&mut rt);
    wait(&mut rt, "the reply", |s| {
        !s.view_state().ephemerals.is_empty()
    });
    let id = rt.state.view_state().ephemerals[0].id;
    rt.click(&format!("ephemeral-dismiss-{id}"));
    // At once: no waiting for the core.
    assert!(rt.state.view_state().ephemerals.is_empty());
    rt.frame(1.0 / 60.0);
    assert!(reply_key(&rt).is_none(), "the row is gone");
    assert!(
        rt.state
            .sent_commands()
            .contains(&Command::DismissEphemeral(id))
    );
    // The core agrees.
    wait(&mut rt, "the core", |s| {
        s.view_state().ephemerals.is_empty()
    });
    settle(&mut rt);
    assert!(reply_key(&rt).is_none());
}

#[test]
fn app_buttons_change_and_remove_the_row() {
    let mut rt = demo_runtime();
    type_text(&mut rt, "/giphy whiplash");
    press(&mut rt, Key::Enter, Mods::NONE);
    wait(&mut rt, "the preview", |s| {
        !s.view_state().ephemerals.is_empty()
    });
    let before = rt.state.view_state().ephemerals[0].clone();
    // Its buttons are drawn once, by the message's own blocks.
    let ts = before.message.ts.clone();
    let button = |i: usize| format!("block-a-{ts}-1-1-control-{i}");
    rt.click(&button(1));
    wait(&mut rt, "another picture", |s| {
        let r = &s.view_state().ephemerals[0];
        r.message.attachments != before.message.attachments && !r.busy
    });
    rt.click(&button(2));
    wait(&mut rt, "the row to go", |s| {
        s.view_state().ephemerals.is_empty()
    });
}

#[test]
fn status_command_opens_status_modal() {
    let mut rt = demo_runtime();
    assert!(rt.state.status_modal_fields().is_none());
    type_text(&mut rt, "/status ");
    press(&mut rt, Key::Enter, Mods::NONE);
    wait(&mut rt, "the status modal", |s| {
        s.status_modal_fields().is_some()
    });
    assert!(has_key(&rt, "status-input"));
    assert_eq!(rt.state.composer_text(), "");
}

/// The list runs under the composer, so its end (after an ephemeral reply, Dismiss included)
/// must still come to rest above the composer.
#[test]
fn ephemeral_reply_ends_above_the_composer() {
    let mut rt = demo_runtime();
    run_poll(&mut rt);
    wait(&mut rt, "the reply", |s| {
        !s.view_state().ephemerals.is_empty()
    });
    settle(&mut rt);
    let id = rt.state.view_state().ephemerals[0].id;
    let dismiss = support::info(&rt, &format!("ephemeral-dismiss-{id}")).expect("dismiss");
    let composer = support::info(&rt, "composer").expect("composer");
    assert!(
        dismiss.rect[1] + dismiss.rect[3] <= composer.rect[1],
        "dismiss bottom {} is above the composer top {}",
        dismiss.rect[1] + dismiss.rect[3],
        composer.rect[1]
    );
}

/// Dismiss takes the row's room with it: nothing holds the list up while the row fades out.
#[test]
fn dismissing_the_reply_leaves_no_gap() {
    let mut rt = demo_runtime();
    run_poll(&mut rt);
    wait(&mut rt, "the reply", |s| {
        !s.view_state().ephemerals.is_empty()
    });
    settle(&mut rt);
    let last = rt.state.view_state().messages.last().unwrap().ts.clone();
    let id = rt.state.view_state().ephemerals[0].id;
    rt.click(&format!("ephemeral-dismiss-{id}"));
    rt.frame(1.0 / 60.0);
    let at_once = support::info(&rt, &last).expect("the last message").rect;
    settle(&mut rt);
    let settled = support::info(&rt, &last).expect("the last message").rect;
    assert_eq!(at_once, settled);
}
