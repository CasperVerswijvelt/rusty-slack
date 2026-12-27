//! `--snap --settle` waits for the loads the shell draws from, not only for images: with the
//! demo's channel facts delayed, the capture must not fire before the header has them.

use rune::{Env, ImageCache, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{DemoWorkspace, Source};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The demo answers its loads this late.
const LATENCY: Duration = Duration::from_millis(600);

#[test]
fn settle_waits_for_delayed_channel_facts() {
    slack_core::set_demo_latency(LATENCY);
    let state = State::new(
        None,
        Some(Source::Demo {
            live: false,
            workspace: DemoWorkspace::Main,
        }),
        chrono_tz::Tz::UTC,
    );
    let mut state = state;
    // As `RUSTY_SLACK_DEMO_OPEN` does: the demo's first channel has no facts until opened.
    state.open_channel("CDEMOANN");
    state.set_image_cache(ImageCache::new(Arc::new(|| {})));
    let mut rt = Runtime::new(state, ui::view, (1200.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let start = Instant::now();
    // What `--settle` does: look at the state until it says it is ready.
    while !rt.state.shell_settled() {
        assert!(start.elapsed() < Duration::from_secs(30), "never settled");
        std::thread::sleep(Duration::from_millis(2));
        rt.state.refresh();
        rt.invalidate();
        rt.frame(1.0 / 60.0);
    }
    let v = rt.state.view_state();
    assert!(
        v.header_people.count > 0,
        "settled after {:?} with no member count in the header",
        start.elapsed()
    );
}

/// A load that ended and published, whose view the UI has not taken yet, is not settled.
#[test]
fn settle_needs_the_view_core_last_published() {
    slack_core::set_demo_latency(Duration::from_millis(100));
    let mut state = State::new(
        None,
        Some(Source::Demo {
            live: false,
            workspace: DemoWorkspace::Main,
        }),
        chrono_tz::Tz::UTC,
    );
    state.set_image_cache(ImageCache::new(Arc::new(|| {})));
    state.open_channel("CDEMOANN");
    let mut rt = Runtime::new(state, ui::view, (1200.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let start = Instant::now();
    while !rt.state.shell_settled() {
        assert!(start.elapsed() < Duration::from_secs(30), "never settled");
        std::thread::sleep(Duration::from_millis(2));
        rt.state.refresh();
    }
    // Core publishes again (a demo tick); the UI has not refreshed.
    rt.state.demo_tick();
    // No refresh in between: the check turns false once core's view is newer than the drawn one.
    let tick = Instant::now();
    while rt.state.shell_settled() {
        assert!(
            tick.elapsed() < Duration::from_secs(30),
            "the tick published nothing"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
    rt.state.refresh();
    assert!(rt.state.shell_settled());
}

/// A DM asked for at launch settles with the other person's pause, read once it is open.
#[test]
fn settle_waits_for_the_pause_of_a_dm() {
    slack_core::set_demo_latency(Duration::from_millis(100));
    let mut state = State::new(
        None,
        Some(Source::Demo {
            live: false,
            workspace: DemoWorkspace::Main,
        }),
        chrono_tz::Tz::UTC,
    );
    state.set_image_cache(ImageCache::new(Arc::new(|| {})));
    state.open_channel("DDEMO6");
    let mut rt = Runtime::new(state, ui::view, (1200.0, 800.0), Env::new(true, 1.0));
    let start = Instant::now();
    while !rt.state.shell_settled() {
        assert!(
            start.elapsed() < crate::support::scaled(Duration::from_secs(10)),
            "never settled"
        );
        std::thread::sleep(Duration::from_millis(2));
        rt.state.refresh();
        rt.invalidate();
        rt.frame(1.0 / 60.0);
    }
    let notice = rt.state.view_state().dm_notice.clone();
    assert!(notice.is_some_and(|n| n.text.contains("has paused notifications")));
}
