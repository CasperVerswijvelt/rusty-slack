//! The channel composer: sending, newlines, focus and the failed-send row. Headless, on demo data.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, Doc, SendState};
use support::{demo_runtime, focused_key, has_key, press, settle, type_text, wait};

#[test]
fn composer_focused_when_conversation_opens() {
    let mut rt = demo_runtime();
    assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"));

    // Another conversation opens with its own composer focused.
    rt.click("CDEMOGEN");
    wait(&mut rt, "the channel", |s| {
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

    press(&mut rt, Key::Enter, Mods::NONE);

    assert_eq!(rt.state.composer_text(), "");
    assert_eq!(
        rt.state.sent_commands(),
        [Command::SendDoc {
            conversation: channel,
            thread: None,
            doc: Doc::from_mrkdwn("hello there"),
            broadcast: false,
        }]
    );
    // The demo source applies it locally: it shows up as your own message.
    wait(&mut rt, "the sent message", |s| {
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
    // Once: each call walks the whole tree.
    let shown = rt.elements();
    let rows = rt.state.view_state().messages.clone();
    rows.iter()
        .filter_map(|m| {
            let r = shown
                .iter()
                .find(|e| e.key.as_deref() == Some(m.ts.as_str()) && !e.exiting)?
                .rect;
            (r[1] >= list[1] - 0.5 && r[1] + r[3] <= list[1] + list[3] + 0.5).then(|| m.ts.clone())
        })
        .collect()
}

#[test]
fn send_scrolls_list_to_bottom() {
    let mut rt = demo_runtime();
    wait(&mut rt, "the messages", |s| {
        s.view_state().messages.len() > 10
    });
    let last = |rt: &Runtime<State>| rt.state.view_state().messages.last().unwrap().ts.clone();
    for _ in 0..20 {
        rt.wheel(600.0, 400.0, 400.0);
        rt.frame(1.0 / 60.0);
    }
    assert!(!whole_rows(&rt).contains(&last(&rt)), "scrolled up");

    type_text(&mut rt, "hello there");
    press(&mut rt, Key::Enter, Mods::NONE);
    wait(&mut rt, "the sent message", |s| {
        s.view_state().messages.last().is_some_and(|m| m.is_own)
    });
    settle(&mut rt);
    assert!(
        whole_rows(&rt).contains(&last(&rt)),
        "the new message shows"
    );
}

#[test]
fn shift_enter_inserts_newline() {
    let mut rt = demo_runtime();
    type_text(&mut rt, "one");
    press(&mut rt, Key::Enter, Mods::SHIFT);
    type_text(&mut rt, "two");
    assert_eq!(rt.state.composer_text(), "one\ntwo");
    assert!(rt.state.sent_commands().is_empty());
}

#[test]
fn blank_composer_does_not_send() {
    let mut rt = demo_runtime();
    press(&mut rt, Key::Enter, Mods::NONE);
    type_text(&mut rt, "  ");
    press(&mut rt, Key::Enter, Mods::NONE);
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
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOENG")
    });
    assert_eq!(rt.state.composer_text(), "");
    rt.click(&first);
    wait(&mut rt, "the first channel", |s| {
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
