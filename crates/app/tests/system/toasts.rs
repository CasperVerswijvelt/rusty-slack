//! The toast by keyboard and screen reader: the undo key, and what holds its timer.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, Toast};
use support::{demo_runtime_keys, has_key, hover, info, pointer_away, press, primary, settle};

fn undone() -> Command {
    Command::UndoMarkAllRead
}

fn show(rt: &mut Runtime<State>, label: &str, seq: u64) {
    rt.state.edit_view(|v| {
        v.toast = Some(Toast {
            text: "Marked all as read".into(),
            undo: Some(undone()),
            label: label.into(),
            seq,
        })
    });
    rt.invalidate();
    settle(rt);
}

fn undo_key(rt: &mut Runtime<State>) {
    let mods = Mods {
        shift: true,
        ..primary()
    };
    press(rt, Key::Command('h'), mods);
}

/// What core was last told about the pointer and the focus on the toast.
fn over(rt: &Runtime<State>) -> Option<(u64, bool)> {
    rt.state.sent_commands().iter().rev().find_map(|c| match c {
        Command::ToastOver { seq, over } => Some((*seq, *over)),
        _ => None,
    })
}

fn reader(rt: &Runtime<State>) -> Option<bool> {
    rt.state.sent_commands().iter().rev().find_map(|c| match c {
        Command::ReaderActive(on) => Some(*on),
        _ => None,
    })
}

#[test]
fn the_undo_key_runs_the_toasts_undo_also_over_a_dialog() {
    let mut rt = demo_runtime_keys();
    let undos = |rt: &Runtime<State>| support::count(rt, |c| *c == undone());
    show(&mut rt, "View", 1);
    undo_key(&mut rt);
    assert_eq!(undos(&rt), 0, "only an undo");
    show(&mut rt, "Undo", 2);
    undo_key(&mut rt);
    assert_eq!(undos(&rt), 1);
    press(&mut rt, Key::Command(','), primary());
    settle(&mut rt);
    assert!(has_key(&rt, "prefs"));
    show(&mut rt, "Undo", 3);
    undo_key(&mut rt);
    assert_eq!(undos(&rt), 2);
    assert!(has_key(&rt, "prefs"), "the dialog stays");
}

#[test]
fn the_pointer_and_the_focus_hold_the_toast() {
    let mut rt = demo_runtime_keys();
    show(&mut rt, "Undo", 1);
    hover(&mut rt, "toast-1");
    assert_eq!(over(&rt), Some((1, true)));
    pointer_away(&mut rt);
    assert_eq!(over(&rt), Some((1, false)));
    rt.update(|_, tx| tx.focus("toast-undo", true));
    settle(&mut rt);
    assert_eq!(over(&rt), Some((1, true)));
    // The focus stays while the pointer comes and goes.
    hover(&mut rt, "toast-1");
    pointer_away(&mut rt);
    assert_eq!(over(&rt), Some((1, true)));
    let button = info(&rt, "toast-undo").expect("the button").rect;
    assert!(button[2] >= 24.0 && button[3] >= 24.0, "{button:?}");
}

#[test]
fn core_hears_that_a_reader_is_on() {
    let mut rt = demo_runtime_keys();
    show(&mut rt, "Undo", 1);
    assert_eq!(reader(&rt), Some(false));
    rt.state.reader_listening = true;
    rt.invalidate();
    settle(&mut rt);
    assert_eq!(reader(&rt), Some(true));
}

#[test]
fn a_held_toast_is_let_go_before_another_workspace_takes_over() {
    // Both demo workspaces.
    let mut state = State::demo(None, false, chrono_tz::Tz::UTC, None);
    state.record_commands();
    let mut rt = support::launch(state, true);
    show(&mut rt, "Undo", 1);
    hover(&mut rt, "toast-1");
    assert_eq!(over(&rt), Some((1, true)));
    // No frame after it: what is heard here went to the workspace left behind.
    rt.state.notification_clicked_in("TDEMO2", "none", None);
    assert_eq!(rt.state.workspace_teams().1, 1);
    assert_eq!(over(&rt), Some((1, false)));
}

#[test]
fn a_pressed_button_takes_its_toast_away() {
    let mut rt = demo_runtime_keys();
    let used = |rt: &Runtime<State>| {
        (rt.state.sent_commands().iter())
            .filter(|c| matches!(c, Command::ToastUsed { .. } | Command::UndoMarkAllRead))
            .cloned()
            .collect::<Vec<_>>()
    };
    show(&mut rt, "Undo", 1);
    rt.update(|_, tx| tx.focus("toast-undo", true));
    settle(&mut rt);
    press(&mut rt, Key::Text(" ".into()), Mods::NONE);
    settle(&mut rt);
    // The action first: core takes an undo only while its toast is shown.
    assert_eq!(used(&rt), [undone(), Command::ToastUsed { seq: 1 }]);
    show(&mut rt, "Undo", 2);
    undo_key(&mut rt);
    assert_eq!(used(&rt)[2..], [undone(), Command::ToastUsed { seq: 2 }]);
}
