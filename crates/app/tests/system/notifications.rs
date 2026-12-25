//! Notifications: drained on a wake, clicks open the conversation. A recording notifier only:
//! nothing here can reach the system.

use crate::support;

use rune::{Key, Mods, Runtime};
use rusty_slack::notify::RecordingNotifier;
use rusty_slack::ui::State;
use slack_core::{Command, DemoWorkspace, Source};
use std::sync::Arc;
use std::time::{Duration, Instant};
use support::{demo_runtime_keys, press, settle, wait_state, wait_synced};

fn state(notes: &RecordingNotifier) -> State {
    let mut s = State::new(
        None,
        Some(Source::Demo {
            live: false,
            workspace: DemoWorkspace::Main,
        }),
        chrono_tz::Tz::UTC,
    );
    s.set_notifier(Arc::new(notes.clone()));
    s.record_commands();
    s
}

#[test]
fn notifications_drained_on_wake() {
    let notes = RecordingNotifier::default();
    let mut s = state(&notes);
    // Every fifth demo step is a message elsewhere; the third of those mentions you.
    for _ in 0..15 {
        s.demo_tick();
    }
    let deadline = Instant::now() + Duration::from_secs(10);
    while notes.posted().is_empty() {
        assert!(Instant::now() < deadline, "no notification posted");
        std::thread::sleep(Duration::from_millis(10));
        s.refresh();
    }
    let seen = notes.posted().len();
    // A wake with nothing new posts nothing again.
    s.refresh();
    s.refresh();
    assert_eq!(notes.posted().len(), seen);
}

#[test]
fn notification_click_opens_conversation() {
    let notes = RecordingNotifier::default();
    let mut s = state(&notes);
    s.notification_clicked("D1", None);
    s.notification_clicked("C2", Some("1700000000.000100"));
    assert_eq!(
        s.sent_commands(),
        [
            Command::OpenChannel("D1".into()),
            Command::OpenChannel("C2".into()),
            Command::OpenThread {
                channel: "C2".into(),
                ts: "1700000000.000100".into()
            },
        ]
    );
}

/// The demo with its open conversation in sight.
fn looking() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    wait_synced(&mut rt);
    settle(&mut rt);
    rt.take_announcements();
    rt
}

/// The demo's next message into the open conversation, taken without a wake-up: its second
/// event (the first is elsewhere).
fn arrive(rt: &mut Runtime<State>) {
    let newest = |s: &State| s.view_state().messages.last().map(|m| m.ts.clone());
    let before = newest(&rt.state);
    rt.state.demo_tick();
    rt.state.demo_tick();
    wait_state(&mut rt.state, "a message", |s| newest(s) != before);
}

/// What a few wake-ups say.
fn wake(rt: &mut Runtime<State>) -> Vec<String> {
    for _ in 0..3 {
        rt.update(|s, tx| s.wake_refresh(tx, false));
    }
    rt.take_announcements().into_iter().map(|a| a.0).collect()
}

#[test]
fn an_incoming_message_is_announced_once() {
    let mut rt = looking();
    arrive(&mut rt);
    let said = wake(&mut rt);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].contains(": "), "{said:?}");
    assert_eq!(wake(&mut rt), Vec::<String>::new());
}

#[test]
fn the_switch_off_announces_nothing() {
    let mut rt = looking();
    press(&mut rt, Key::Command(','), Mods::CMD);
    rt.click("prefs-nav-accessibility");
    settle(&mut rt);
    rt.click("prefs-announce");
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    arrive(&mut rt);
    assert_eq!(wake(&mut rt), Vec::<String>::new());
}

#[test]
fn a_waiting_message_is_not_said_in_another_workspace() {
    let mut rt = looking();
    rt.state.add_second_demo();
    arrive(&mut rt);
    press(&mut rt, Key::Command('2'), Mods::CMD);
    settle(&mut rt);
    assert_eq!(rt.state.view_state().team_id, "TDEMO2");
    assert_eq!(wake(&mut rt), Vec::<String>::new());
    press(&mut rt, Key::Command('1'), Mods::CMD);
    settle(&mut rt);
    assert_eq!(wake(&mut rt), Vec::<String>::new());
}
