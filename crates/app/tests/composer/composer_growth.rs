//! The composer grows upward: while its height animates, its bottom edge stays where it is
//! (only the top edge moves). Sampled frame by frame, headless, on demo data.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use support::{demo_runtime, info, press, settle, step, type_text};

fn bottom(rt: &Runtime<State>, key: &str) -> f32 {
    let r = info(rt, key)
        .unwrap_or_else(|| panic!("{key} not shown"))
        .rect;
    r[1] + r[3]
}

fn top(rt: &Runtime<State>, key: &str) -> f32 {
    info(rt, key).unwrap().rect[1]
}

/// The message list runs behind the composer, so rows scroll under the box.
#[test]
fn the_list_extends_behind_the_composer() {
    let mut rt = demo_runtime();
    settle(&mut rt);
    let list = info(&rt, "message-list").expect("list").rect;
    let box_top = top(&rt, "composer");
    assert!(
        list[1] + list[3] > box_top + 10.0,
        "list bottom {} is under the box top {box_top}",
        list[1] + list[3]
    );
}

/// Frames of a second-line growth: the bottom edge of the box never moves, and the top edge
/// only rises.
#[test]
fn composer_stays_anchored_to_the_bottom_while_it_grows() {
    let mut rt = demo_runtime();
    type_text(&mut rt, "one");
    settle(&mut rt);
    let rest = bottom(&rt, "composer");
    let rest_top = top(&rt, "composer");
    press(&mut rt, Key::Enter, Mods::SHIFT);
    type_text(&mut rt, "two");
    let mut tops = vec![];
    let mut bottoms = vec![];
    for _ in 0..30 {
        step(&mut rt, 1.0 / 60.0);
        bottoms.push(bottom(&rt, "composer"));
        tops.push(top(&rt, "composer"));
    }
    settle(&mut rt);
    assert!(top(&rt, "composer") < rest_top - 5.0, "it grew");
    assert!(
        tops.iter().any(|t| *t > top(&rt, "composer") + 1.0),
        "the growth is eased, not instant: {tops:?}"
    );
    assert!(
        bottoms.iter().all(|b| (b - rest).abs() < 0.5),
        "the bottom stays at {rest}: {bottoms:?}"
    );
    assert!(
        tops.windows(2).all(|w| w[1] <= w[0] + 0.5),
        "the top only rises: {tops:?}"
    );
}

/// Presses Aa, so the formatting strip folds, and steps `frames` of it.
fn fold_strip(rt: &mut Runtime<State>, frames: usize) {
    let r = info(rt, "composer-aa").expect("Aa").rect;
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    for _ in 0..frames {
        step(rt, 1.0 / 60.0);
    }
}

/// Shift+Enter while the strip folds: the box and the line in it move on from where they are,
/// no frame a line's height away, and the bottom stays.
#[test]
fn a_line_added_while_the_strip_folds_eases() {
    for way in ["closing", "opening"] {
        let mut rt = demo_runtime();
        type_text(&mut rt, "one");
        settle(&mut rt);
        if way == "opening" {
            fold_strip(&mut rt, 0);
            settle(&mut rt);
        }
        let rest = bottom(&rt, "composer");
        let sample = |rt: &Runtime<State>| {
            let line = info(rt, "composer-input").unwrap().rect;
            [
                top(rt, "composer"),
                bottom(rt, "composer"),
                line[1],
                line[3],
            ]
        };
        let mut f = vec![sample(&rt)];
        fold_strip(&mut rt, 0);
        f.push(sample(&rt));
        for _ in 0..4 {
            step(&mut rt, 1.0 / 60.0);
            f.push(sample(&rt));
        }
        press(&mut rt, Key::Enter, Mods::SHIFT);
        f.push(sample(&rt));
        for _ in 0..30 {
            step(&mut rt, 1.0 / 60.0);
            f.push(sample(&rt));
        }
        let largest = |i: usize| {
            f.windows(2)
                .map(|w| (w[1][i] - w[0][i]).abs())
                .fold(0.0, f32::max)
        };
        assert!(f.iter().all(|r| (r[1] - rest).abs() < 0.5), "{way}: {f:?}");
        assert!(largest(0) < 14.0 && largest(2) < 14.0, "{way}: {f:?}");
    }
}
