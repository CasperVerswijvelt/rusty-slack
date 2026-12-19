//! The channel composer: sending, newlines, focus and the failed-send row. Headless, on demo data.

use rune::{Env, Key, KeyEvent, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{Command, DemoWorkspace, SendState, Source};
use std::time::{Duration, Instant};

fn demo_runtime() -> Runtime<State> {
    let mut state = State::new(
        None,
        Some(Source::Demo {
            live: false,
            workspace: DemoWorkspace::Main,
        }),
        chrono_tz::Tz::UTC,
    );
    state.record_commands();
    let mut rt = Runtime::new(state, ui::view, (1200.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    rt
}

fn key(rt: &mut Runtime<State>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    rt.frame(1.0 / 60.0);
}

fn type_text(rt: &mut Runtime<State>, s: &str) {
    key(rt, Key::Text(s.into()), Mods::NONE);
}

fn has_key(rt: &Runtime<State>, k: &str) -> bool {
    rt.elements()
        .into_iter()
        .any(|e| e.key.as_deref() == Some(k))
}

/// Key of the focused element, if any.
fn focused_key(rt: &Runtime<State>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused)
        .and_then(|e| e.key)
}

/// Waits for Core to publish, as the sync thread does on its own.
fn wait_for(rt: &mut Runtime<State>, what: &str, done: impl Fn(&State) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done(&rt.state) {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(10));
        rt.state.refresh();
    }
    rt.invalidate();
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
}

#[test]
fn composer_focused_when_conversation_opens() {
    let mut rt = demo_runtime();
    assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"));

    // Another conversation opens with its own composer focused.
    rt.click("CDEMOGEN");
    wait_for(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOGEN")
    });
    assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"));
}

#[test]
fn enter_sends_and_clears_composer() {
    let mut rt = demo_runtime();
    type_text(&mut rt, "hello there");
    assert_eq!(rt.state.composer_text(), "hello there");
    let channel = rt.state.view_state().selected.clone().unwrap();

    key(&mut rt, Key::Enter, Mods::NONE);

    assert_eq!(rt.state.composer_text(), "");
    assert_eq!(
        rt.state.sent_commands(),
        [Command::Send {
            channel,
            thread_ts: None,
            text: "hello there".into(),
            broadcast: false,
        }]
    );
    // The demo source applies it locally: it shows up as your own message.
    wait_for(&mut rt, "the sent message", |s| {
        s.view_state().messages.iter().any(|m| {
            m.is_own
                && m.spans
                    .iter()
                    .any(|sp| format!("{sp:?}").contains("hello there"))
        })
    });
}

/// The rows of the channel list that are drawn whole, by ts.
fn whole_rows(rt: &Runtime<State>) -> Vec<String> {
    let list = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("message-list"))
        .expect("the message list")
        .visible;
    let rows = rt.state.view_state().messages.clone();
    rows.iter()
        .filter_map(|m| {
            let r = rt
                .elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some(m.ts.as_str()) && !e.exiting)?
                .rect;
            (r[1] >= list[1] - 0.5 && r[1] + r[3] <= list[1] + list[3] + 0.5).then(|| m.ts.clone())
        })
        .collect()
}

#[test]
fn send_scrolls_list_to_bottom() {
    let mut rt = demo_runtime();
    wait_for(&mut rt, "the messages", |s| {
        s.view_state().messages.len() > 10
    });
    let last = |rt: &Runtime<State>| rt.state.view_state().messages.last().unwrap().ts.clone();
    for _ in 0..20 {
        rt.wheel(600.0, 400.0, 400.0);
        rt.frame(1.0 / 60.0);
    }
    assert!(!whole_rows(&rt).contains(&last(&rt)), "scrolled up");

    type_text(&mut rt, "hello there");
    key(&mut rt, Key::Enter, Mods::NONE);
    wait_for(&mut rt, "the sent message", |s| {
        s.view_state().messages.last().is_some_and(|m| m.is_own)
    });
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    assert!(
        whole_rows(&rt).contains(&last(&rt)),
        "the new message shows"
    );
}

#[test]
fn shift_enter_inserts_newline() {
    let mut rt = demo_runtime();
    type_text(&mut rt, "one");
    key(&mut rt, Key::Enter, Mods::SHIFT);
    type_text(&mut rt, "two");
    assert_eq!(rt.state.composer_text(), "one\ntwo");
    assert!(rt.state.sent_commands().is_empty());
}

#[test]
fn blank_composer_does_not_send() {
    let mut rt = demo_runtime();
    key(&mut rt, Key::Enter, Mods::NONE);
    type_text(&mut rt, "  ");
    key(&mut rt, Key::Enter, Mods::NONE);
    assert!(rt.state.sent_commands().is_empty());
    // The Send button is disabled: a click does nothing either.
    rt.click("composer-send");
    assert!(rt.state.sent_commands().is_empty());
}

#[test]
fn composer_text_is_kept_per_conversation() {
    let mut rt = demo_runtime();
    type_text(&mut rt, "draft one");
    let first = rt.state.view_state().selected.clone().unwrap();
    rt.click("CDEMOENG");
    wait_for(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOENG")
    });
    assert_eq!(rt.state.composer_text(), "");
    rt.click(&first);
    wait_for(&mut rt, "the first channel", |s| {
        s.view_state().selected.as_deref() == Some(first.as_str())
    });
    assert_eq!(rt.state.composer_text(), "draft one");
}

#[test]
fn failed_send_shows_retry_and_remove() {
    let mut rt = demo_runtime();
    rt.state.edit_view(|v| {
        let m = std::sync::Arc::make_mut(v.messages.last_mut().expect("a message"));
        m.is_own = true;
        m.send_state = SendState::Failed;
        m.local_id = Some(7);
    });
    rt.invalidate();
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    assert!(
        rt.elements()
            .into_iter()
            .any(|e| e.text.as_deref() == Some("Not sent")),
        "the failed row says Not sent"
    );
    assert!(has_key(&rt, "retry-7") && has_key(&rt, "remove-7"));

    rt.click("retry-7");
    rt.click("remove-7");
    assert_eq!(
        rt.state.sent_commands(),
        [
            Command::RetrySend { local_id: 7 },
            Command::DiscardFailed { local_id: 7 }
        ]
    );
}
