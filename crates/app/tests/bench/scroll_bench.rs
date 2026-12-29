//! Headless scroll benchmark on demo data. `#[ignore]`d: timing is for humans, not the gate.
//!
//! Run: `cargo nextest run --release -p rusty-slack --test bench scroll_bench:: --run-ignored only --no-capture`
//! `LAYOUT=compact` in front measures the Compact layout.
//!
//! `rt.frame` covers the view build (when state changed), layout and the scroll animation step.
//! It does not cover painting, which the headless Runtime does not do.

use rune::{Env, GesturePhase, ImageCache, Runtime, WheelEvent};
use rusty_slack::ui::{self, State};
use slack_core::{DemoWorkspace, Source};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::support;

const DT: f64 = 1.0 / 120.0;

pub(crate) fn demo_runtime(size: (f32, f32)) -> Runtime<State> {
    let state = State::new(
        None,
        Some(Source::Demo {
            live: false,
            workspace: DemoWorkspace::Main,
        }),
        chrono_tz::Tz::UTC,
    );
    let mut rt = Runtime::new(
        support::in_layout(state),
        ui::view,
        size,
        Env::new(true, 1.0),
    );
    rt.set_trackpad_momentum(true);
    rt.frame(0.0);
    rt
}

fn ev(x: f32, y: f32, dy: f32, phase: GesturePhase) -> WheelEvent {
    WheelEvent::new(0.0, dy).at(x, y).phase(phase).precise(true)
}

fn pct(v: &mut [f64], p: f64) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[((v.len() as f64 - 1.0) * p) as usize]
}

/// Flicks: a finger phase of small deltas, then a decaying momentum tail, one event per frame.
/// `signs` gives the direction of each flick.
pub(crate) fn scroll(rt: &mut Runtime<State>, name: &str, x: f32, y: f32, signs: &[f32]) -> f64 {
    rt.pointer_move(x, y);
    for _ in 0..10 {
        rt.frame(DT);
    }
    let before = rt.stats;
    let mut ms = Vec::new();
    let mut total = 0.0f32;
    let mut step = |rt: &mut Runtime<State>, e: WheelEvent| {
        let t = Instant::now();
        rt.wheel_event(e);
        rt.frame(DT);
        ms.push(t.elapsed().as_secs_f64() * 1000.0);
    };
    for &sign in signs {
        step(rt, ev(x, y, 0.0, GesturePhase::Began));
        for i in 0..24 {
            let d = sign * (10.0 + 30.0 * (i as f32 / 24.0));
            total += d.abs();
            step(rt, ev(x, y, d, GesturePhase::Moved));
        }
        step(rt, ev(x, y, 0.0, GesturePhase::Ended));
        let mut delta = 40.0f32;
        for _ in 0..90 {
            delta *= 0.95;
            total += delta;
            step(rt, ev(x, y, sign * delta, GesturePhase::Moved));
        }
    }
    let s = rt.stats;
    let n = ms.len() as f64;
    let (p50, p95, max) = (
        pct(&mut ms.clone(), 0.5),
        pct(&mut ms.clone(), 0.95),
        pct(&mut ms, 1.0),
    );
    println!(
        "{name}: ~{total:.0}px, {n} frames, p50 {p50:.2} ms, p95 {p95:.2} ms, max {max:.2} ms | per frame: rebuilds {:.2}, relayouts {:.2}, remounts {:.2}, layout_nodes(last) {}",
        (s.rebuilds - before.rebuilds) as f64 / n,
        (s.relayouts - before.relayouts) as f64 / n,
        (s.remounts - before.remounts) as f64 / n,
        s.layout_nodes
    );
    p95
}

#[test]
#[ignore]
fn scroll_bench() {
    let mut rt = demo_runtime((1200.0, 800.0));
    // Message list (firehose, 10k rows): up from the bottom, then back down, then up.
    scroll(&mut rt, "messages", 800.0, 400.0, &[1.0, 1.0, -1.0, 1.0]);
    // Sidebar: a short window, so the demo's rows overflow and scroll.
    let mut rt = demo_runtime((1200.0, 300.0));
    scroll(&mut rt, "sidebar", 150.0, 400.0, &[-1.0, 1.0, -1.0, 1.0]);
}

/// Waits for core and the decoder: until every image asked for is decoded.
fn settle_images(rt: &mut Runtime<State>) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        rt.state.refresh();
        rt.invalidate();
        rt.frame(DT);
        if rt.state.images_settled() && rt.state.image_counts().0 > 0 {
            return;
        }
        assert!(Instant::now() < deadline, "images did not load");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Ruling 16: #design (avatars on every message, an image every third) scrolls within 10% of the
/// firehose, measured in the same run. The two take turns and the best p95 of each counts: other
/// work on the machine only ever slows a round down. Printed for a human to judge: under load the
/// comparison is noise.
#[test]
#[ignore]
fn design_bench() {
    let mut plain = demo_runtime((1200.0, 800.0));
    let mut rt = demo_runtime((1200.0, 800.0));
    rt.click("CDEMODSN");
    for _ in 0..200 {
        rt.state.refresh();
        rt.invalidate();
        rt.frame(DT);
        if rt.state.view_state().selected.as_deref() == Some("CDEMODSN") {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    // Headless tests have no waker: decode through a cache of our own.
    rt.state.set_image_cache(ImageCache::new(Arc::new(|| {})));
    for _ in 0..5 {
        scroll(&mut rt, "#design warm-up", 800.0, 400.0, &[1.0]);
        settle_images(&mut rt);
    }
    // Measure scrolling with the images, not their placeholders: decoded, none failed.
    let (handles, failed) = rt.state.image_counts();
    assert!(
        handles > 0 && failed == 0,
        "{handles} images, {failed} failed"
    );
    assert!(rt.state.images_settled(), "every handle has its size");
    // Each round ends where it began.
    let flicks = [1.0, 1.0, -1.0, -1.0];
    let (mut firehose, mut design) = (f64::MAX, f64::MAX);
    for _ in 0..7 {
        let p95 = scroll(&mut plain, "messages (#firehose)", 800.0, 400.0, &flicks);
        firehose = firehose.min(p95);
        let p95 = scroll(&mut rt, "messages (#design)", 800.0, 400.0, &flicks);
        design = design.min(p95);
    }
    let over = 100.0 * (design / firehose - 1.0);
    println!(
        "#design p95 {design:.2} ms, firehose p95 {firehose:.2} ms: {over:+.0}% (target +10%)"
    );
}
