//! Showing and hiding the formatting strip (Aa) eases it as a sidebar section folds: the box
//! grows and shrinks with its bottom edge in place, the messages above keep to its top edge, a
//! second press turns back from where it is, and Reduce Motion lands at once.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use support::{demo_runtime, has_key, info, press as key, settle, step};

const LIST: &str = "message-list";

fn rect(rt: &Runtime<State>, k: &str) -> [f32; 4] {
    info(rt, k).unwrap_or_else(|| panic!("{k} not shown")).rect
}

/// Presses `aa` and returns [box top, box bottom, the top of row `row`] before the press and at
/// each 1/60 s frame after it.
fn press(rt: &mut Runtime<State>, aa: &str, row: &str, frames: usize) -> Vec<[f32; 3]> {
    let at = |rt: &Runtime<State>| {
        let b = rect(rt, "composer");
        [b[1], b[1] + b[3], rect(rt, row)[1]]
    };
    let r = rect(rt, aa);
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    let mut out = vec![at(rt)];
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    out.push(at(rt));
    for _ in 0..frames {
        step(rt, 1.0 / 60.0);
        out.push(at(rt));
    }
    out
}

/// The box's top moves `by` down through frames in between, its bottom stays, and the row moves
/// with the top (a list at its bottom) or not at all (a scrolled one).
fn assert_eases(f: &[[f32; 3]], by: f32, scrolled: bool, what: &str) {
    let (first, last) = (f[0], f[f.len() - 1]);
    assert!(
        (last[0] - first[0] - by).abs() < 1.0,
        "{what}: the top ends {by} away: {f:?}"
    );
    assert_steady(f, by.abs(), scrolled, what);
    let mid = f
        .iter()
        .filter(|r| (r[0] - first[0]).abs() > 1.0 && (r[0] - last[0]).abs() > 1.0)
        .count();
    assert!(mid >= 4, "{what}: eases over frames: {f:?}");
}

fn assert_steady(f: &[[f32; 3]], delta: f32, scrolled: bool, what: &str) {
    let first = f[0];
    for w in f.windows(2) {
        assert!(
            (w[1][0] - w[0][0]).abs() < delta * 0.35,
            "{what}: the top jumps: {f:?}"
        );
    }
    for r in f {
        assert!(
            (r[1] - first[1]).abs() < 0.5,
            "{what}: the bottom stays: {f:?}"
        );
        let want = if scrolled {
            first[2]
        } else {
            first[2] + r[0] - first[0]
        };
        assert!(
            (r[2] - want).abs() < 1.0,
            "{what}: the row is off {}: {f:?}",
            r[2] - want
        );
    }
}

#[test]
fn the_formatting_strip_eases_turns_back_and_is_instant_when_reduced() {
    for scrolled in [false, true] {
        let what = format!("scrolled {scrolled}");
        let mut rt = demo_runtime();
        settle(&mut rt);
        if scrolled {
            let max = rt.scroll_max_f64(LIST).unwrap().1 as f32;
            rt.update(|_, tx| tx.scroll_to_instant(LIST, 0.0, max - 200.0));
            rt.settle_all();
            settle(&mut rt);
        }
        let msgs = &rt.state.view_state().messages;
        let row = msgs
            .iter()
            .rev()
            .map(|m| m.ts.clone())
            .find(|ts| {
                let y = info(&rt, ts).map(|e| e.rect[1]);
                y.is_some_and(|y| y < rect(&rt, "composer")[1] - 100.0)
            })
            .expect("a row in view");
        let top = rect(&rt, "composer")[1];

        let f = press(&mut rt, "composer-aa", &row, 30);
        let strip = f[f.len() - 1][0] - top;
        assert!(strip > 30.0, "{what}: it hides: {f:?}");
        assert_eases(&f, strip, scrolled, &format!("{what} hide"));
        assert!(!has_key(&rt, "strip"), "{what}: the hidden strip is gone");
        let f = press(&mut rt, "composer-aa", &row, 30);
        assert_eases(&f, -strip, scrolled, &format!("{what} show"));

        // Turned back midway, from each end: on from where it is, to where it started.
        for way in ["hide", "show"] {
            let start = rect(&rt, "composer")[1];
            let mut f = press(&mut rt, "composer-aa", &row, 4);
            let turned = (f[f.len() - 1][0] - start).abs();
            assert!(
                turned > 1.0 && turned < strip - 1.0,
                "{what}: {way} midway: {f:?}"
            );
            f.extend(press(&mut rt, "composer-aa", &row, 30));
            assert_steady(&f, strip, scrolled, &format!("{what} {way} reversed"));
            assert!(
                (f[f.len() - 1][0] - start).abs() < 1.0,
                "{what}: {way}: back: {f:?}"
            );
            // To the other end.
            press(&mut rt, "composer-aa", &row, 30);
        }
    }

    // An edit box's own strip: its row follows, with no jump.
    let mut rt = demo_runtime();
    settle(&mut rt);
    key(&mut rt, Key::Up, Mods::NONE);
    settle(&mut rt);
    let ts = rt.state.view_state().messages.iter().map(|m| m.ts.clone());
    let row = ts
        .rev()
        .find(|ts| {
            let input = info(&rt, "edit-input").map(|e| e.rect[1]);
            let r = info(&rt, ts).map(|e| e.rect);
            input
                .zip(r)
                .is_some_and(|(y, r)| y > r[1] && y < r[1] + r[3])
        })
        .expect("the edited row");
    let height = |rt: &Runtime<State>| rect(rt, &row)[3];
    for way in ["hide", "show"] {
        let r = rect(&rt, "edit-aa");
        let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        let mut h = vec![height(&rt)];
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        h.push(height(&rt));
        for _ in 0..40 {
            step(&mut rt, 1.0 / 60.0);
            h.push(height(&rt));
        }
        let by = h[h.len() - 1] - h[0];
        assert!(by.abs() > 30.0, "edit {way}: it changes: {h:?}");
        let jumps = h.windows(2).any(|w| (w[1] - w[0]).abs() > by.abs() * 0.35);
        assert!(!jumps, "edit {way}: no jump: {h:?}");
        let mid = h
            .iter()
            .filter(|v| (**v - h[0]).abs() > 1.0 && (**v - h[h.len() - 1]).abs() > 1.0)
            .count();
        assert!(mid >= 4, "edit {way}: eases over frames: {h:?}");
    }

    // Reduce Motion is one global switch: this runs last in the same test.
    let mut rt = demo_runtime();
    settle(&mut rt);
    rt.set_system_reduced_motion(true);
    rt.frame(1.0 / 60.0);
    let row = rt.state.view_state().messages.last().unwrap().ts.clone();
    for way in ["hide", "show"] {
        let f = press(&mut rt, "composer-aa", &row, 10);
        let last = f[f.len() - 1];
        assert!((last[0] - f[0][0]).abs() > 30.0, "{way}: it changes");
        // One frame on at the latest (a fold that mounts turns after it).
        assert!(
            f[2..].iter().all(|r| (r[0] - last[0]).abs() < 0.5),
            "{way}: at once: {f:?}"
        );
    }
}
