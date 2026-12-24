//! A drag in the sidebar, held: a row over a custom section, a header with its line.

use crate::support::folds::{FRAME, rect};
use crate::support::wait;
use rune::Runtime;
use rusty_slack::ui::State;

/// Drags `key` to `part` of the way down `onto` and holds it there.
fn hold(rt: &mut Runtime<State>, key: &str, onto: &str, part: f32) {
    wait(rt, "sections", |s| s.view_state().sections_editable);
    let (from, to) = (rect(rt, key), rect(rt, onto));
    let (x, y) = (from[0] + 60.0, from[1] + from[3] / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_move(x + 6.0, y + 6.0);
    rt.frame(FRAME);
    rt.pointer_move(x + 20.0, to[1] + to[3] * part);
    rt.frame(FRAME);
}

pub fn row(rt: &mut Runtime<State>) {
    hold(rt, "CDEMOFIRE", "section-TDEMO-LDEMOPROJ", 0.6);
}

pub fn section(rt: &mut Runtime<State>) {
    hold(
        rt,
        "section-header-LDEMOPROJ",
        "section-TDEMO-LDEMOCHAN",
        0.8,
    );
}
