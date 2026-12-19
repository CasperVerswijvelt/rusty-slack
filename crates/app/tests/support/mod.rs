//! Helpers shared by the headless UI tests (`mod support;`).

use rune::{PresentedOutcome, Runtime};
use rusty_slack::ui::State;

/// One frame of `dt` seconds, then what the host does once it presented: runs the
/// `after_presented` callbacks (the jump tint's fade waits for them).
pub fn step(rt: &mut Runtime<State>, dt: f64) {
    rt.frame(dt);
    for id in rt.core_mut().take_after_presented() {
        rt.core_mut()
            .answer_after_presented(id, PresentedOutcome::Presented(None));
    }
}
