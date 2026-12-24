//! A drag, held: a row over a custom section, a header, a workspace tile and a tab row with
//! their lines.

use crate::navigation;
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

/// Presses `key` `x` points in, drags it to `part` of the way down `onto` and holds it there,
/// `dx` further right so the preview stands beside the list.
fn hold_at(rt: &mut Runtime<State>, key: &str, onto: &str, part: f32, x: f32, dx: f32) {
    let (from, to) = (rect(rt, key), rect(rt, onto));
    let (x, y) = (from[0] + x, from[1] + from[3] / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_move(x + 6.0, y + 6.0);
    rt.frame(FRAME);
    rt.pointer_move(x + dx, to[1] + to[3] * part);
    rt.frame(FRAME);
}

pub fn tile(rt: &mut Runtime<State>) {
    rt.update(|s, _| s.add_second_demo());
    wait(rt, "both workspaces", |s| s.workspace_teams().0.len() == 2);
    let first = "workspace-tile-TDEMO";
    hold_at(rt, first, "workspace-tile-TDEMO2", 0.8, 15.0, 14.0);
}

pub fn tab(rt: &mut Runtime<State>) {
    navigation::pane(rt);
    hold_at(rt, "nav-row-dms", "nav-row-later", 0.8, 30.0, 60.0);
}
