//! Folding a picture or an uploaded image eases the row's height on `Motion::row_growth`: no row
//! jumps, a list at its bottom stays there, rows below keep their place, and Reduce Motion folds
//! at once. The thread pane folds the same way.

mod support;
use rune::{Env, Runtime, Tx};
use rusty_slack::ui::{self, State};
use support::{demo_runtime, demo_state, info, settle, step, wait};

const LIST: &str = "message-list";

fn rect(rt: &Runtime<State>, k: &str) -> [f32; 4] {
    info(rt, k).unwrap_or_else(|| panic!("{k} not shown")).rect
}

fn open(rt: &mut Runtime<State>, channel: &str) {
    rt.click(channel);
    wait(rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some(channel)
    });
    // Core keeps answering a little after a channel opens: wait until the rows stop changing.
    let (mut quiet, mut last) = (0, 0);
    while quiet < 8 {
        std::thread::sleep(std::time::Duration::from_millis(25));
        rt.update(|s, tx: &mut Tx| s.wake_refresh(tx, false));
        let n = rt.state.view_state().messages.len();
        quiet = if n == last { quiet + 1 } else { 0 };
        last = n;
    }
    rt.settle_all();
    settle(rt);
}

/// Presses `caret` and returns each 1/60 s frame's [top of the row above, top of the row below,
/// bottom of the row, height of the row], from the press to well after it settles.
fn fold(
    rt: &mut Runtime<State>,
    caret: &str,
    row: &str,
    above: &str,
    below: Option<&str>,
) -> Vec<[f32; 4]> {
    let r = rect(rt, caret);
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    let at = |rt: &Runtime<State>| {
        let me = rect(rt, row);
        [
            rect(rt, above)[1],
            below.map_or(0.0, |b| rect(rt, b)[1]),
            me[1] + me[3],
            me[3],
        ]
    };
    rt.frame(0.0);
    let mut frames = vec![at(rt)];
    for _ in 0..40 {
        step(rt, 1.0 / 60.0);
        frames.push(at(rt));
    }
    frames
}

/// The row shrinks (or grows) by `delta` through frames in between; the row above never moves
/// more than a third of it in one frame; with a row below it keeps its place (a list at its
/// bottom: the row's own bottom does).
fn assert_eases(f: &[[f32; 4]], delta: f32, what: &str) {
    let (first, last) = (f[0], f[f.len() - 1]);
    assert!(
        (last[3] - first[3] + delta).abs() < 1.0 && delta.abs() > 20.0,
        "{what}: the height ends {delta} away: {first:?} to {last:?}"
    );
    assert!(
        f.iter()
            .all(|r| (r[1] - first[1]).abs() < 0.5 && (r[2] - first[2]).abs() < 0.5),
        "{what}: the row below and the row's bottom stay: {f:?}"
    );
    let biggest = f
        .windows(2)
        .map(|w| (w[1][0] - w[0][0]).abs())
        .fold(0.0, f32::max);
    assert!(
        biggest < delta.abs() * 0.35,
        "{what}: the row above jumps {biggest}: {f:?}"
    );
    let mid = f
        .iter()
        .filter(|r| (r[3] - first[3]).abs() > 1.0 && (r[3] - last[3]).abs() > 1.0)
        .count();
    assert!(mid >= 4, "{what}: the height eases over frames: {f:?}");
}

fn assert_instant(f: &[[f32; 4]], h0: f32, what: &str) {
    let last = f[f.len() - 1];
    assert!(h0 - last[3] > 20.0, "{what}: it folds");
    assert!(
        f.iter().all(|r| (r[3] - last[3]).abs() < 0.5),
        "{what}: the height is final at the first frame: {f:?}"
    );
}

fn ts_before(rt: &Runtime<State>, ts: &str) -> String {
    let m = &rt.state.view_state().messages;
    m[m.iter().position(|r| r.ts == ts).unwrap() - 1].ts.clone()
}

/// The GIF message is the last row of #links, in a list at its bottom.
fn gif(rt: &mut Runtime<State>) -> (String, String, String) {
    open(rt, "CDEMOLNK");
    let ts = rt.state.view_state().messages.last().unwrap().ts.clone();
    let above = ts_before(rt, &ts);
    let caret = format!("fold-pic-{ts}-a1");
    (ts, above, caret)
}

/// A visible row of #design with one image file, with a visible row above and below it.
fn upload(rt: &mut Runtime<State>, up: f32) -> (String, String, String, String) {
    open(rt, "CDEMODSN");
    if up > 0.0 {
        let to = rt.scroll_max_f64(LIST).unwrap().1 as f32 - up;
        rt.update(|_, tx| tx.scroll_to_instant(LIST, 0.0, to));
        rt.settle_all();
        settle(rt);
    }
    let all: Vec<_> = rt.state.view_state().messages.clone();
    let list = rect(rt, LIST);
    // The image row is taller than most of the list: it only needs to be mounted with its caret
    // in view, and the rows around it mounted.
    let seen = |ts: &String| info(rt, ts).is_some();
    let i = (1..all.len() - 1)
        .rev()
        .find(|&i| {
            let mut imgs = all[i].files.iter().filter(|f| f.preview.is_some());
            let Some(f) = imgs.next().filter(|_| imgs.next().is_none()) else {
                return false;
            };
            let at = info(rt, &format!("fold-file-{}-f{}", all[i].ts, f.id)).map(|e| e.rect[1]);
            at.is_some_and(|y| y > list[1] && y < list[1] + list[3] - 40.0)
                && [i - 1, i, i + 1].iter().all(|&j| seen(&all[j].ts))
        })
        .unwrap_or_else(|| panic!("a visible image row in {} rows", all.len()));
    let file = all[i].files.iter().find(|f| f.preview.is_some()).unwrap();
    (
        all[i].ts.clone(),
        all[i - 1].ts.clone(),
        all[i + 1].ts.clone(),
        format!("fold-file-{}-f{}", all[i].ts, file.id),
    )
}

#[test]
fn folding_eases_the_row_moves_no_row_in_one_frame_and_is_instant_when_reduced() {
    // A picture at the end of a list at its bottom: the bottom stays, the rows above ease.
    let mut rt = demo_runtime();
    let (ts, above, caret) = gif(&mut rt);
    let h0 = rect(&rt, &ts)[3];
    let f = fold(&mut rt, &caret, &ts, &above, None);
    let image = h0 - f[f.len() - 1][3];
    assert_eases(&f, image, "picture folds");
    let f = fold(&mut rt, &caret, &ts, &above, None);
    assert_eases(&f, -image, "picture unfolds");

    // An uploaded image in the middle of a list at its bottom (a window tall enough to show its
    // caret there), and of one scrolled up.
    for scrolled in [false, true] {
        let mut rt = if scrolled {
            demo_runtime()
        } else {
            let mut rt = Runtime::new(
                demo_state(),
                ui::view,
                (1200.0, 1500.0),
                Env::new(true, 1.0),
            );
            rt.frame(0.0);
            rt.frame(1.0 / 60.0);
            rt
        };
        let (ts, above, below, caret) = upload(&mut rt, if scrolled { 900.0 } else { 0.0 });
        let h0 = rect(&rt, &ts)[3];
        let f = fold(&mut rt, &caret, &ts, &above, Some(&below));
        let image = h0 - f[f.len() - 1][3];
        let what = format!("upload folds, scrolled {scrolled}");
        let (first, last) = (f[0], f[f.len() - 1]);
        assert!(image > 20.0, "{what}: it folds");
        assert!(
            f.iter().all(|r| (r[1] - first[1]).abs() < 0.5),
            "{what}: the row below stays"
        );
        let biggest = f
            .windows(2)
            .map(|w| (w[1][0] - w[0][0]).abs())
            .fold(0.0, f32::max);
        assert!(
            biggest < image * 0.35,
            "{what}: the row above jumps {biggest}"
        );
        assert!(
            (last[0] - first[0] - image).abs() < 1.0,
            "{what}: the row above ends {image} lower"
        );
    }

    // Reduce Motion is one global switch: this runs last in the same test.
    let mut rt = demo_runtime();
    rt.set_system_reduced_motion(true);
    rt.frame(1.0 / 60.0);
    let (ts, above, caret) = gif(&mut rt);
    let h0 = rect(&rt, &ts)[3];
    let f = fold(&mut rt, &caret, &ts, &above, None);
    assert_instant(&f, h0, "picture");
}
