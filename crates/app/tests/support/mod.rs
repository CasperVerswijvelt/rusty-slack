//! Helpers shared by the headless UI tests (`mod support;`).
#![allow(dead_code)]

use rune::{Key, KeyEvent, Mods, PresentedOutcome, Runtime};
use rusty_slack::ui::State;
use std::time::{Duration, Instant};

/// How long a wait for the core lasts before the test fails.
const WAIT: Duration = Duration::from_secs(20);

/// One frame of `dt` seconds, then what the host does once it presented: runs the
/// `after_presented` callbacks (the jump tint's fade waits for them).
pub fn step(rt: &mut Runtime<State>, dt: f64) {
    rt.frame(dt);
    for id in rt.core_mut().take_after_presented() {
        rt.core_mut()
            .answer_after_presented(id, PresentedOutcome::Presented(None));
    }
}

/// One second of frames: animations and fades end.
pub fn settle(rt: &mut Runtime<State>) {
    for _ in 0..20 {
        step(rt, 0.05);
    }
}

/// A key press and one frame.
pub fn press(rt: &mut Runtime<State>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    rt.frame(1.0 / 60.0);
}

pub fn type_text(rt: &mut Runtime<State>, s: &str) {
    press(rt, Key::Text(s.into()), Mods::NONE);
}

/// An element with `k` as its key is on screen (not leaving).
pub fn has_key(rt: &Runtime<State>, k: &str) -> bool {
    rt.elements()
        .into_iter()
        .any(|e| e.key.as_deref() == Some(k) && !e.exiting)
}

pub fn focused_key(rt: &Runtime<State>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused)
        .and_then(|e| e.key)
}

/// Polls `state` (the core's updates) until `done`, failing after 20 s.
pub fn wait_state(state: &mut State, what: &str, done: impl Fn(&State) -> bool) {
    let deadline = Instant::now() + WAIT;
    while !done(state) {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(10));
        state.refresh();
    }
}

/// [`wait_state`] on the runtime's state, then a redraw and a second of frames.
pub fn wait(rt: &mut Runtime<State>, what: &str, done: impl Fn(&State) -> bool) {
    wait_state(&mut rt.state, what, done);
    rt.invalidate();
    settle(rt);
}
