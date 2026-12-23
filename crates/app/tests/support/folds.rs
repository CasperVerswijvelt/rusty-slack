//! What the fold tests share: the demo's Projects section and a click on a header.

use super::{demo_runtime_keys, info, wait};
use rune::{Runtime, Tx};
use rusty_slack::ui::State;
use std::time::{Duration, Instant};

pub const PROJECTS: &str = "LDEMOPROJ";

pub const HEADER: &str = "section-header-LDEMOPROJ";

/// The section after Projects.
pub const NEXT: &str = "section-header-LDEMOCHAN";

pub const FRAME: f64 = 1.0 / 60.0;

/// Projects rows that are not unread, mentioned or open: a shut section has none of them.
pub const HIDDEN: &str = "CDEMODSN";

pub fn rect(rt: &Runtime<State>, k: &str) -> [f32; 4] {
    info(rt, k).unwrap_or_else(|| panic!("{k} not shown")).rect
}

pub fn ready() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    wait(&mut rt, "sections", |s| s.view_state().sections_editable);
    rt
}

/// Presses `key` and lets core answer in a wake-up commit, as in the app: no time passes.
pub fn press(rt: &mut Runtime<State>, key: &str) {
    let r = rect(rt, key);
    let (x, y) = (r[0] + 40.0, r[1] + r[3] / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
}

pub fn collapsed(rt: &Runtime<State>, id: &str) -> bool {
    let v = rt.state.view_state();
    v.sections.iter().any(|s| s.id == id && s.collapsed)
}

pub fn click(rt: &mut Runtime<State>) {
    click_section(rt, PROJECTS);
}

pub fn click_section(rt: &mut Runtime<State>, id: &str) {
    let was = collapsed(rt, id);
    press(rt, &format!("section-header-{id}"));
    let deadline = Instant::now() + Duration::from_secs(20);
    while collapsed(rt, id) == was {
        assert!(Instant::now() < deadline, "core never answered");
        std::thread::sleep(Duration::from_millis(10));
        rt.update(|s, tx: &mut Tx| {
            // As in the app, where a commit no input caused lands unless it asks to animate.
            tx.instant();
            s.wake_refresh(tx, false)
        });
        // A frame per wake-up: one that lands must not land the next one's animation.
        rt.frame(0.0);
    }
    rt.frame(0.0);
}

/// The biggest move between two frames, the start included.
pub fn biggest(start: f32, f: &[f32]) -> f32 {
    let mut last = start;
    f.iter().fold(0.0, |m, &y| {
        let d = (y - last).abs();
        last = y;
        m.max(d)
    })
}

pub fn in_a11y(rt: &Runtime<State>, k: &str) -> bool {
    rt.accessibility_json()
        .to_string()
        .contains(&format!("\"{k}\""))
}

/// Wake-up commits, as the app's, until `done`.
pub fn answered(rt: &mut Runtime<State>, what: &str, done: impl Fn(&State) -> bool) {
    answered_with(rt, what, |_| {}, done);
}

/// [`answered`], with `before` run on the state before each wake-up: what a test fakes in the
/// view lasts only until the next one, also one that brings no answer yet.
pub fn answered_with(
    rt: &mut Runtime<State>,
    what: &str,
    before: impl Fn(&mut State),
    done: impl Fn(&State) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !done(&rt.state) {
        assert!(Instant::now() < deadline, "core never answered: {what}");
        std::thread::sleep(Duration::from_millis(10));
        rt.update(|s, tx: &mut Tx| {
            before(s);
            tx.instant();
            s.wake_refresh(tx, false)
        });
        rt.frame(0.0);
    }
    rt.frame(0.0);
}
