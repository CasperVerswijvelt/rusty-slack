//! Headless Rune runtime on demo data: no network, no account.

use rune::{Env, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{Source, Span};
use std::time::{Duration, Instant};

fn demo_runtime() -> Runtime<State> {
    let state = State::new(None, Some(Source::Demo), chrono_tz::Tz::UTC);
    let mut rt = Runtime::new(state, ui::view, (1200.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn texts(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|e| e.text).collect()
}

/// Plain text of a message row, for a substring to look for.
fn first_plain_text(spans: &[Span]) -> Option<String> {
    spans.iter().rev().find_map(|s| match s {
        Span::Text { text, style } if !style.code && text.trim().len() > 3 => {
            Some(text.trim().to_string())
        }
        _ => None,
    })
}

#[test]
fn opening_a_channel_shows_its_messages() {
    let mut rt = demo_runtime();
    assert_eq!(rt.state.view_state().channel_title, "#firehose");
    assert!(texts(&rt).iter().any(|t| t == "#firehose"));

    // Another demo channel: click its sidebar row; Core answers on its own thread.
    rt.click("CDEMOGEN");
    let deadline = Instant::now() + Duration::from_secs(10);
    while rt.state.view_state().selected.as_deref() != Some("CDEMOGEN") {
        assert!(
            Instant::now() < deadline,
            "Core never published the channel"
        );
        std::thread::sleep(Duration::from_millis(10));
        rt.state.refresh();
    }
    rt.invalidate();
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);

    let view = rt.state.view_state();
    assert_eq!(view.channel_title, "#general");
    let known = view
        .messages
        .iter()
        .rev()
        .find_map(|m| first_plain_text(&m.spans))
        .expect("a message with plain text");
    let shown = texts(&rt);
    assert!(shown.iter().any(|t| t == "#general"), "title in the tree");
    assert!(
        shown.iter().any(|t| t.contains(&known)),
        "message {known:?} in the tree, got {} texts",
        shown.len()
    );
}
