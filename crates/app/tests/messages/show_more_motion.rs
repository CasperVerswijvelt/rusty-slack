//! "Show more" and "Show less" of an attachment's long text ease the row's height as folding a
//! picture does: no row jumps, a second press turns back
//! from where it is, and Reduce Motion
//! lands at once.

use crate::support;
use rune::{Env, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{AttachmentKind, AttachmentRow, Span, TextStyle};
use std::sync::Arc;
use support::{demo_state, info, settle, step};

const LIST: &str = "message-list";

fn long_card() -> AttachmentRow {
    AttachmentRow {
        id: 1,
        kind: AttachmentKind::Bot,
        bar_color: None,
        pretext: Vec::new(),
        service: None,
        author: None,
        title: None,
        text: vec![Span::Text {
            text: ["line"; 12].join("\n"),
            style: TextStyle::default(),
        }],
        text_long: true,
        fields: Vec::new(),
        image: None,
        thumb: None,
        footer: None,
        footer_icon: None,
        time_label: None,
        can_hide: false,
        forward: None,
        blocks: Vec::new(),
        picture: None,
    }
}

/// The demo with a long attachment on the message `back` places before the last, in a window
/// with room for it: the row's key, the row below's and the toggle's.
fn runtime(back: usize) -> (Runtime<State>, String, String, String) {
    let mut state = demo_state();
    let (mut ts, mut below) = (String::new(), String::new());
    state.edit_view(|v| {
        let i = v.messages.len() - 1 - back;
        ts = v.messages[i].ts.clone();
        below = v.messages[i + 1].ts.clone();
        Arc::make_mut(&mut v.messages[i]).attachments = vec![long_card()];
    });
    let mut rt = Runtime::new(state, ui::view, (1200.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    settle(&mut rt);
    let toggle = format!("show-more-{ts}-1");
    (rt, ts, below, toggle)
}

fn rect(rt: &Runtime<State>, k: &str) -> [f32; 4] {
    info(rt, k).unwrap_or_else(|| panic!("{k} not shown")).rect
}

/// Presses `toggle` and returns [row top, row height, row below's top] before the press and at
/// each 1/60 s frame after it.
fn press(
    rt: &mut Runtime<State>,
    toggle: &str,
    row: &str,
    below: &str,
    frames: usize,
) -> Vec<[f32; 3]> {
    let r = rect(rt, toggle);
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    let at = |rt: &Runtime<State>| {
        let me = rect(rt, row);
        [me[1], me[3], rect(rt, below)[1]]
    };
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

/// No value moves more than a third of `delta` in one frame.
fn assert_no_jump(f: &[[f32; 3]], delta: f32, what: &str) {
    for i in 0..3 {
        let biggest = f
            .windows(2)
            .map(|w| (w[1][i] - w[0][i]).abs())
            .fold(0.0, f32::max);
        assert!(biggest < delta * 0.35, "{what}: {i} jumps {biggest}: {f:?}");
    }
}

/// The height ends `by` away through frames in between. `kept` is what must not move: the row
/// below (a list at its bottom) or the row's top (a scrolled one).
fn assert_eases(f: &[[f32; 3]], by: f32, kept: usize, what: &str) {
    let (first, last) = (f[0], f[f.len() - 1]);
    assert!(
        (last[1] - first[1] - by).abs() < 1.0,
        "{what}: ends {by} away: {f:?}"
    );
    assert_no_jump(f, by.abs(), what);
    assert!(
        f.iter().all(|r| (r[kept] - first[kept]).abs() < 0.5),
        "{what}: {kept} stays: {f:?}"
    );
    let mid = f
        .iter()
        .filter(|r| (r[1] - first[1]).abs() > 1.0 && (r[1] - last[1]).abs() > 1.0)
        .count();
    assert!(mid >= 4, "{what}: eases over frames: {f:?}");
}

#[test]
fn show_more_eases_the_row_turns_back_and_is_instant_when_reduced() {
    // At the bottom the row below stays; scrolled up, the row's top does.
    for (back, kept) in [(1, 2), (6, 0)] {
        let what = format!("{back} back");
        let (mut rt, ts, below, toggle) = runtime(back);
        if kept == 0 {
            let max = rt.scroll_max_f64(LIST).unwrap().1 as f32;
            rt.update(|_, tx| tx.scroll_to_instant(LIST, 0.0, max - 40.0));
            rt.settle_all();
            settle(&mut rt);
        }
        let h0 = rect(&rt, &ts)[3];
        let f = press(&mut rt, &toggle, &ts, &below, 30);
        let grown = f[f.len() - 1][1] - h0;
        assert!(grown > 60.0, "{what}: it opens: {f:?}");
        assert_eases(&f, grown, kept, &format!("{what} more"));
        let f = press(&mut rt, &toggle, &ts, &below, 30);
        assert_eases(&f, -grown, kept, &format!("{what} less"));

        // Turned back midway: on from where it is, to where it started. Closing, as an opening
        // row has not reached its button yet.
        press(&mut rt, &toggle, &ts, &below, 30);
        let mut f = press(&mut rt, &toggle, &ts, &below, 4);
        let turned = f[f.len() - 1][1];
        assert!(
            turned > h0 + 1.0 && turned < h0 + grown - 1.0,
            "{what}: midway: {f:?}"
        );
        f.extend(press(&mut rt, &toggle, &ts, &below, 30));
        assert_no_jump(&f, grown, &format!("{what} reversed"));
        let h1 = h0 + grown;
        assert!((f[f.len() - 1][1] - h1).abs() < 1.0, "{what}: back: {f:?}");
    }

    // Reduce Motion is one global switch: this runs last in the same test.
    let (mut rt, ts, below, toggle) = runtime(1);
    rt.set_system_reduced_motion(true);
    rt.frame(1.0 / 60.0);
    let h0 = rect(&rt, &ts)[3];
    let f = press(&mut rt, &toggle, &ts, &below, 10);
    let last = f[f.len() - 1];
    assert!(last[1] - h0 > 60.0, "it opens");
    assert!(
        f[1..].iter().all(|r| (r[1] - last[1]).abs() < 0.5),
        "final at the first frame: {f:?}"
    );
}
