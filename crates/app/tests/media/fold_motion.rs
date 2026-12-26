//! Folding a picture or an uploaded image eases the row's height on `Motion::row_growth`: no row
//! jumps and Reduce Motion folds at once. A scrolled list keeps the title row where it is (the
//! caret stays under the pointer, the rows below move); a list at its bottom stays there, rows
//! below keep their place. Channel and thread pane both.

use crate::support;
use rune::{Env, Key, Mods, Runtime, Tx};
use rusty_slack::ui::{self, State};
use slack_core::{FileRow, ImagePreview, MediaKey};
use std::sync::Arc;
use std::time::{Duration, Instant};
use support::{
    demo_runtime, demo_runtime_keys, demo_state, focused_key, info, press, settle, step, type_text,
    wait,
};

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
/// bottom of the row, height of the row, top of the caret], from the press to well after it
/// settles.
fn fold(
    rt: &mut Runtime<State>,
    caret: &str,
    row: &str,
    above: &str,
    below: Option<&str>,
) -> Vec<[f32; 5]> {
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
            rect(rt, caret)[1],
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
fn assert_eases(f: &[[f32; 5]], delta: f32, what: &str) {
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

/// What stays when the row shrinks by `image`: scrolled, the caret and the row above (the rows
/// below move up by `image`); at the bottom, the row below (the row above moves down).
fn assert_kept(f: &[[f32; 5]], image: f32, scrolled: bool, what: &str) {
    let (first, last) = (f[0], f[f.len() - 1]);
    let all = |i: usize| f.iter().all(|r| (r[i] - first[i]).abs() < 0.5);
    if scrolled {
        assert!(all(4), "{what}: the caret stays under the pointer: {f:?}");
        assert!(all(0), "{what}: the row above stays");
        assert!(
            (first[1] - last[1] - image).abs() < 1.0,
            "{what}: the row below ends {image} higher"
        );
    } else {
        assert!(all(1), "{what}: the row below stays");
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
}

fn big_image(id: &str) -> FileRow {
    FileRow {
        id: id.into(),
        alt: None,
        name: format!("{id}.png"),
        size_label: String::new(),
        kind_label: "PNG".into(),
        info: "PNG".into(),
        preview: Some(ImagePreview {
            key: MediaKey("demo:image-wide".into()),
            display_w: 300,
            display_h: 240,
        }),
        full: None,
        permalink: None,
        clip: None,
        text: None,
        pdf: false,
        downloadable: true,
        can_delete: false,
    }
}

/// #general's thread with an image on its root and first two replies, scrolled up (into its
/// middle, the first reply's caret near the top) or to its bottom:
/// [row key of the folded reply, the row above and below it, its caret].
fn thread_images(rt: &mut Runtime<State>, up: bool) -> (String, String, String, String) {
    rt.click("CDEMOGEN");
    wait(rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOGEN")
    });
    settle(rt);
    let root = rt
        .state
        .view_state()
        .messages
        .iter()
        .find(|m| m.reply_count > 0)
        .expect("a thread root")
        .ts
        .clone();
    rt.click(&format!("replies-{root}"));
    wait(rt, "the thread", |s| s.view_state().thread.is_some());
    settle(rt);
    rt.state.edit_view(|v| {
        let rows = &mut v.thread.as_mut().unwrap().rows;
        for (i, id) in [(0, "FR"), (1, "FA"), (2, "FB")] {
            Arc::make_mut(&mut rows[i]).files = vec![big_image(id)];
        }
    });
    rt.invalidate();
    settle(rt);
    let list = format!("thread-list-{root}");
    let rows = rt.state.view_state().thread.as_ref().unwrap().rows.clone();
    let key = |i: usize| format!("thread-{}", rows[i].ts);
    let caret = |i: usize| format!("fold-file-{}-files", rows[i].ts);
    let max = rt.scroll_max_f64(&list).unwrap().1 as f32;
    let scroll = |rt: &mut Runtime<State>, to: f32| {
        rt.update(|_, tx| tx.scroll_to_instant(list.as_str(), 0.0, to));
        rt.settle_all();
        settle(rt);
    };
    // Not to the very top: there the offset cannot go lower, which hides a list that moves.
    let i = if up {
        scroll(rt, 0.0);
        let to = rect(rt, &caret(1))[1] - rect(rt, &list)[1] - 40.0;
        assert!(to > 250.0 && to < max - 250.0, "mid-thread: {to} of {max}");
        scroll(rt, to);
        1
    } else {
        scroll(rt, max);
        2
    };
    (key(i), key(i - 1), key(i + 1), caret(i))
}

fn assert_instant(f: &[[f32; 5]], h0: f32, what: &str) {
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
            let Some(_) = imgs.next().filter(|_| imgs.next().is_none()) else {
                return false;
            };
            let at = info(rt, &format!("fold-file-{}-files", all[i].ts)).map(|e| e.rect[1]);
            at.is_some_and(|y| y > list[1] && y < list[1] + list[3] - 40.0)
                && [i - 1, i, i + 1].iter().all(|&j| seen(&all[j].ts))
        })
        .unwrap_or_else(|| panic!("a visible image row in {} rows", all.len()));
    (
        all[i].ts.clone(),
        all[i - 1].ts.clone(),
        all[i + 1].ts.clone(),
        format!("fold-file-{}-files", all[i].ts),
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
        // Scrolled, the row below starts above the composer box: a glide starts from where its
        // row was seen, which ends at the box's top edge.
        let (ts, above, below, caret) = upload(&mut rt, if scrolled { 860.0 } else { 0.0 });
        let h0 = rect(&rt, &ts)[3];
        let f = fold(&mut rt, &caret, &ts, &above, Some(&below));
        let image = h0 - f[f.len() - 1][3];
        let what = format!("upload folds, scrolled {scrolled}");
        assert!(image > 20.0, "{what}: it folds");
        assert_kept(&f, image, scrolled, &what);
    }

    // The same in the thread pane: scrolled up, the caret stays; at its bottom, the row below.
    for scrolled in [true, false] {
        let mut rt = demo_runtime();
        let (ts, above, below, caret) = thread_images(&mut rt, scrolled);
        let h0 = rect(&rt, &ts)[3];
        let f = fold(&mut rt, &caret, &ts, &above, Some(&below));
        let image = h0 - f[f.len() - 1][3];
        let what = format!("thread folds, scrolled {scrolled}");
        assert!(
            image > 20.0,
            "{what}: it folds: caret {:?} row {:?} list {:?} first {:?}",
            rect(&rt, &caret),
            rect(&rt, &ts),
            rect(&rt, "inspector-pane"),
            f[0]
        );
        assert_kept(&f, image, scrolled, &what);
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

/// A thread list that comes back during its exit fade reports no bottom again (nothing changed
/// for Rune): a fold in it must still know it is scrolled up and keep the title in place.
#[test]
fn a_thread_list_that_returns_mid_fade_stays_scrolled_up() {
    let mut rt = demo_runtime();
    let (ts, above, below, caret) = thread_images(&mut rt, true);
    let root = rt
        .state
        .view_state()
        .thread
        .as_ref()
        .unwrap()
        .root_ts
        .clone();
    for id in ["other".to_string(), root] {
        rt.state
            .edit_view(|v| v.thread.as_mut().unwrap().root_ts = id);
        rt.invalidate();
        step(&mut rt, 1.0 / 60.0);
    }
    settle(&mut rt);
    let h0 = rect(&rt, &ts)[3];
    let f = fold(&mut rt, &caret, &ts, &above, Some(&below));
    assert_kept(&f, h0 - f[f.len() - 1][3], true, "after a return mid-fade");
}

/// The thread's first message, which shares its list row with the "N replies" line, eases as
/// fast as any other.
#[test]
fn the_root_of_a_thread_eases_like_the_rest() {
    let mut rt = demo_runtime();
    thread_images(&mut rt, true);
    let rows = &rt.state.view_state().thread.as_ref().unwrap().rows;
    let (root, reply) = (rows[0].ts.clone(), format!("thread-{}", rows[1].ts));
    let list = format!("thread-list-{root}");
    rt.update(|_, tx| tx.scroll_to_instant(list.as_str(), 0.0, 0.0));
    rt.settle_all();
    settle(&mut rt);
    let (row, caret) = (format!("thread-{root}"), format!("fold-file-{root}-files"));
    let f = fold(&mut rt, &caret, &row, &row, Some(&reply));
    let (from, to) = (f[0][1], f[f.len() - 1][1]);
    assert!(from - to > 50.0, "the reply moves up: {from} to {to}");
    let mid = |r: &&[f32; 5]| from - r[1] > 1.0 && r[1] - to > 1.0;
    assert!(f.iter().filter(mid).count() >= 4, "it eases: {f:?}");
    assert!(
        f[20][1] - to < 2.0,
        "it is done in a third of a second: {f:?}"
    );
}

/// Scrolls the message list until row `k` starts `y` below its top. Rows that come into view on
/// the way take their real height, so one scroll can land beside it.
fn place(rt: &mut Runtime<State>, k: &str, y: f32) {
    let off = |rt: &Runtime<State>| rect(rt, k)[1] - rect(rt, LIST)[1] - y;
    for _ in 0..5 {
        let to = rt.scroll_offset_f64(LIST).unwrap().1 as f32 + off(rt);
        rt.update(|_, tx| tx.scroll_to_instant(LIST, 0.0, to));
        settle(rt);
        if off(rt).abs() < 1.0 {
            return;
        }
    }
    panic!("{k} is {} from {y}", off(rt));
}

/// `/collapse` sent in a thread, with the channel scrolled up: the message the channel shows
/// under a picture that starts above the list stays where it is while that picture eases away,
/// and so it does when `/expand` brings the picture back.
#[test]
fn collapse_in_a_thread_keeps_the_channels_place_and_eases() {
    let mut rt = demo_runtime();
    // As the real window: a commit no input caused lands at once unless it asks to ease.
    rt.core_mut().enable_motion_needs_cause();
    let (picture, _, below, _) = upload(&mut rt, 900.0);
    let bottom = rt.scroll_max_f64(LIST).unwrap().1 as f32;
    rt.update(|_, tx| tx.scroll_to_instant(LIST, 0.0, bottom));
    settle(&mut rt);
    let rows = &rt.state.view_state().messages;
    let root = rows.iter().rfind(|m| m.reply_count > 0).unwrap().ts.clone();
    rt.click(&format!("replies-{root}"));
    wait(&mut rt, "the thread", |s| s.view_state().thread.is_some());
    settle(&mut rt);
    assert!(focused_key(&rt).unwrap().contains("thread"));

    // Both times the picture starts above the list's top edge and `below` is the next row.
    for (command, folded, y) in [("/collapse ", true, 150.0), ("/expand ", false, 40.0)] {
        place(&mut rt, &below, y);
        assert!(rect(&rt, &picture)[1] < rect(&rt, LIST)[1] - 20.0);
        let (y0, h0) = (rect(&rt, &below)[1], rect(&rt, &picture)[3]);
        type_text(&mut rt, command);
        press(&mut rt, Key::Enter, Mods::NONE);
        let done = |s: &State| {
            let all = s.view_state().fold_all.as_ref();
            all.is_some_and(|a| a.folded == folded)
        };
        let deadline = Instant::now() + Duration::from_secs(20);
        while !done(&rt.state) {
            assert!(Instant::now() < deadline, "{command}: no answer");
            std::thread::sleep(Duration::from_millis(5));
            rt.update(|s, tx: &mut Tx| s.wake_refresh(tx, false));
        }
        rt.frame(0.0);
        let at = |rt: &Runtime<State>| [rect(rt, &below)[1], rect(rt, &picture)[3]];
        let mut f = vec![at(&rt)];
        for _ in 0..40 {
            step(&mut rt, 1.0 / 60.0);
            f.push(at(&rt));
        }
        let h1 = f[f.len() - 1][1];
        assert!((h1 - h0).abs() > 50.0, "{command}: {h0} to {h1}");
        assert!(
            f.iter().all(|r| (r[0] - y0).abs() < 1.0),
            "{command}: the message stays at {y0}: {f:?}"
        );
        let mid = |r: &&[f32; 2]| (r[1] - h0).abs() > 1.0 && (r[1] - h1).abs() > 1.0;
        assert!(f.iter().filter(mid).count() >= 4, "{command} eases: {f:?}");
    }
}

/// The pictures setting turned off and on behind Preferences, with the list scrolled up: as with
/// `/collapse`, the message under a picture that starts above the list stays while it eases.
#[test]
fn the_pictures_setting_keeps_the_place_and_eases_like_collapse() {
    let mut rt = demo_runtime_keys();
    let (picture, _, below, _) = upload(&mut rt, 900.0);
    // Real pointer events: `Runtime::click` moves this list on its own.
    let tap = |rt: &mut Runtime<State>, k: &str| {
        let r = rect(rt, k);
        let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
    };
    for (folded, y) in [(true, 150.0), (false, 40.0)] {
        place(&mut rt, &below, y);
        let (y0, h0) = (rect(&rt, &below)[1], rect(&rt, &picture)[3]);
        press(&mut rt, Key::Command(','), Mods::CMD);
        settle(&mut rt);
        if folded {
            tap(&mut rt, "prefs-nav-messages");
            settle(&mut rt);
        }
        rt.update(|_, tx| tx.scroll_into_view("prefs-show-media"));
        settle(&mut rt);
        tap(&mut rt, "prefs-show-media");
        let at = |rt: &Runtime<State>| [rect(rt, &below)[1], rect(rt, &picture)[3]];
        let mut f = vec![at(&rt)];
        for _ in 0..40 {
            step(&mut rt, 1.0 / 60.0);
            f.push(at(&rt));
        }
        let h1 = f[f.len() - 1][1];
        assert!((h1 - h0).abs() > 50.0, "{folded}: {h0} to {h1}");
        assert!(
            f.iter().all(|r| (r[0] - y0).abs() < 1.0),
            "{folded}: the message stays at {y0}: {f:?}"
        );
        let mid = |r: &&[f32; 2]| (r[1] - h0).abs() > 1.0 && (r[1] - h1).abs() > 1.0;
        assert!(f.iter().filter(mid).count() >= 4, "{folded} eases: {f:?}");
        press(&mut rt, Key::Escape, Mods::NONE);
        settle(&mut rt);
    }
}
