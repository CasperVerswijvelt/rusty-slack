//! Headless Rune runtime on demo data: no network, no account.

use rune::{Env, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{DemoWorkspace, Source, Span};
use std::time::{Duration, Instant};

fn demo_runtime() -> Runtime<State> {
    let state = State::new(
        None,
        Some(Source::Demo {
            live: false,
            workspace: DemoWorkspace::Main,
        }),
        chrono_tz::Tz::UTC,
    );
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

/// The sidebar scrolls: in a short window a row below the fold comes into view by wheel.
#[test]
fn sidebar_rows_scroll_in_a_short_window() {
    let state = State::new(
        None,
        Some(Source::Demo {
            live: false,
            workspace: DemoWorkspace::Main,
        }),
        chrono_tz::Tz::UTC,
    );
    let mut rt = Runtime::new(state, ui::view, (1200.0, 200.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let last = rt
        .state
        .view_state()
        .sections
        .iter()
        .flat_map(|s| &s.rows)
        .last()
        .expect("a sidebar row")
        .id
        .clone();
    let top = |rt: &Runtime<State>| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(last.as_str()))
            .map(|e| e.rect[1])
    };
    let before = top(&rt).expect("last row laid out");
    assert!(
        before > 200.0,
        "the last row starts below the fold: {before}"
    );
    for _ in 0..40 {
        rt.wheel(100.0, 120.0, -100.0);
        rt.frame(1.0 / 60.0);
    }
    let after = top(&rt).expect("last row still laid out");
    assert!(
        after < 200.0,
        "wheel brings the last row into view: {after}"
    );
}

/// A control without an action (a rail item that is not built yet) does nothing when clicked.
#[test]
fn disabled_control_ignores_press() {
    let mut rt = demo_runtime();
    let before = (
        rt.state.view_state().selected.clone(),
        rt.state.view_state().channel_title.clone(),
    );
    rt.click("rail-DMs");
    rt.click("workspace-tile");
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    let after = (
        rt.state.view_state().selected.clone(),
        rt.state.view_state().channel_title.clone(),
    );
    assert_eq!(after, before);
}
