//! Notifications: drained on a wake, clicks open the conversation. A recording notifier only:
//! nothing here can reach the system.

use rusty_slack::notify::RecordingNotifier;
use rusty_slack::ui::State;
use slack_core::{Command, DemoWorkspace, Source};
use std::sync::Arc;
use std::time::{Duration, Instant};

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
