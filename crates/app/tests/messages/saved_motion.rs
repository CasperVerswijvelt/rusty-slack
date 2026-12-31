//! Saving or unsaving a message eases: its row height (and the rows below) on one curve, never a
//! jump. It arrives in a wake-up commit from core, like a realtime event, and must still play.
//! Opening a channel stays instant.

use crate::support;
use rune::{PresentedOutcome, Runtime, Tx};
use rusty_slack::ui::{State, theme::SAVED_LABEL_H};
use std::time::{Duration, Instant};
use support::{demo_runtime, hover, info, settle, step, wait};

const LIST: &str = "message-list";

fn rect(rt: &Runtime<State>, k: &str) -> [f32; 4] {
    info(rt, k).unwrap_or_else(|| panic!("{k} not shown")).rect
}

fn saved(rt: &Runtime<State>, ts: &str) -> bool {
    rt.state
        .view_state()
        .messages
        .iter()
        .any(|m| m.ts == ts && m.saved)
}

/// Wakes the UI as core does, until message `ts` has `want` as its saved state.
fn wake_until_saved(rt: &mut Runtime<State>, ts: &str, want: bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while saved(rt, ts) != want {
        assert!(Instant::now() < deadline, "core never answered");
        std::thread::sleep(Duration::from_millis(10));
        rt.update(|s, tx: &mut Tx| s.wake_refresh(tx, false));
    }
}

/// A row in the middle of #general, not saved, with a row below it, and its place.
fn open_general() -> (Runtime<State>, String, String) {
    let (rt, ts, _, below) = open_general_at(false);
    (rt, ts, below)
}

/// As `open_general`, with the row above too, the list at its bottom or scrolled up a page.
fn open_general_at(scrolled: bool) -> (Runtime<State>, String, String, String) {
    open_general_in(demo_runtime(), scrolled)
}

fn open_general_in(
    mut rt: Runtime<State>,
    scrolled: bool,
) -> (Runtime<State>, String, String, String) {
    rt.click("CDEMOGEN");
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOGEN")
    });
    // Core keeps answering a little after a channel opens: wait until the rows stop changing, then
    // let the list stop moving (rows measure as they mount) before a row is picked.
    let mut quiet = 0;
    let mut last = (0, String::new());
    while quiet < 8 {
        std::thread::sleep(Duration::from_millis(25));
        rt.update(|s, tx: &mut Tx| s.wake_refresh(tx, false));
        let m = &rt.state.view_state().messages;
        let now = (m.len(), m.first().map(|r| r.ts.clone()).unwrap_or_default());
        quiet = if now == last { quiet + 1 } else { 0 };
        last = now;
    }
    rt.settle_all();
    settle(&mut rt);
    if scrolled {
        let to = rt.scroll_max_f64(LIST).unwrap().1 - 600.0;
        rt.update(|_, tx| tx.scroll_to_instant(LIST, 0.0, to as f32));
        rt.settle_all();
        settle(&mut rt);
    }
    let all: Vec<String> = rt
        .state
        .view_state()
        .messages
        .iter()
        .map(|m| m.ts.clone())
        .collect();
    let list = rect(&rt, "message-list");
    let seen = |ts: &String| {
        info(&rt, ts).is_some_and(|e| {
            e.rect[1] > list[1] + 60.0 && e.rect[1] + e.rect[3] < list[1] + list[3] - 150.0
        })
    };
    // A visible, unsaved row with a visible row right after it.
    let rows: Vec<String> = (1..all.len() - 1)
        .filter(|&i| {
            !saved(&rt, &all[i]) && seen(&all[i - 1]) && seen(&all[i]) && seen(&all[i + 1])
        })
        .map(|i| all[i].clone())
        .collect();
    let i = rows.len() / 2;
    let at = all.iter().position(|t| *t == rows[i]).unwrap();
    (
        rt,
        rows[i].clone(),
        all[at - 1].clone(),
        all[at + 1].clone(),
    )
}

/// Presses the toolbar's save button of `ts` and lets core answer in wake-up commits.
fn toggle(rt: &mut Runtime<State>, ts: &str, want: bool) {
    hover(rt, ts);
    // No `rt.click`: it settles first, and a list scrolled away from its end then glides home.
    let r = rect(rt, &format!("save-{ts}"));
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
    wake_until_saved(rt, ts, want);
}

/// Plays the frames after a toggle: the row's height passes strictly between `from` and `to`,
/// with `pinned` the rows below keep their place (the list is at its bottom), then settles on `to`.
fn plays(rt: &mut Runtime<State>, ts: &str, below: &str, from: f32, to: f32, pinned: bool) {
    let y0 = rect(rt, below)[1];
    rt.frame(0.0);
    let (lo, hi) = (from.min(to), from.max(to));
    let mut mid = false;
    for _ in 0..4 {
        rt.frame(0.05);
        let (h, y) = (rect(rt, ts)[3], rect(rt, below)[1]);
        mid |= h > lo + 0.5 && h < hi - 0.5;
        if pinned {
            assert!(
                (y - y0).abs() < 0.5,
                "the rows below do not jump: {y} against {y0}"
            );
        }
    }
    assert!(mid, "the height passes between its start and end");
    settle(rt);
    assert!((rect(rt, ts)[3] - to).abs() < 0.5, "ends exact");
    assert!((rect(rt, below)[1] - y0).abs() < 0.5, "stays pinned");
}

#[test]
fn saving_eases_the_row_height_and_keeps_the_list_pinned() {
    let (mut rt, ts, below) = open_general();
    let h0 = rect(&rt, &ts)[3];
    toggle(&mut rt, &ts, true);
    plays(&mut rt, &ts, &below, h0, h0 + SAVED_LABEL_H, true);
    assert!(info(&rt, &format!("saved-label-{ts}")).is_some());
    toggle(&mut rt, &ts, false);
    plays(&mut rt, &ts, &below, h0 + SAVED_LABEL_H, h0, true);
}

#[test]
fn opening_a_channel_with_saved_rows_is_instant() {
    let mut rt = demo_runtime();
    // Every demo channel: the first frame after opening has the heights it ends with.
    let ids: Vec<String> = rt
        .state
        .view_state()
        .sections
        .iter()
        .flat_map(|s| s.rows.iter().map(|r| r.id.clone()))
        .take(6)
        .collect();
    for id in ids {
        rt.click(&id);
        // Idle first: pins load after the history, and their line is not the saved one.
        rt.state
            .settle_cores(support::scaled(Duration::from_secs(20)));
        rt.state.refresh();
        support::wait_state(&mut rt.state, "the channel", |s| {
            s.view_state().selected.as_deref() == Some(&id) && !s.view_state().messages.is_empty()
        });
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        let first = heights(&rt);
        settle(&mut rt);
        let last = heights(&rt);
        let common: Vec<_> = first
            .iter()
            .filter(|h| last.iter().any(|l| l.0 == h.0))
            .collect();
        assert!(common.len() > 2);
        for h in common {
            assert!(last.contains(h), "{id}: {h:?} settles into place at once");
        }
    }
}

fn heights(rt: &Runtime<State>) -> Vec<(String, i32)> {
    let ids: Vec<String> = rt
        .state
        .view_state()
        .messages
        .iter()
        .map(|m| m.ts.clone())
        .collect();
    ids.into_iter()
        .filter_map(|ts| info(rt, &ts).map(|e| (ts, e.rect[3].round() as i32)))
        .collect()
}

/// A message that arrives, and older ones that load above, leave the rows already there alone:
/// only a saved toggle eases a row's height.
#[test]
fn arriving_and_older_rows_land_at_once() {
    let (mut rt, _, _) = open_general();
    let rows = rt.state.view_state().messages.clone();
    for (cut_end, name) in [(true, "a new message"), (false, "older history")] {
        rt.state.edit_view(|v| {
            if cut_end {
                v.messages.pop();
            } else {
                v.messages.drain(..3);
            }
        });
        rt.invalidate();
        settle(&mut rt);
        rt.state.edit_view(|v| v.messages = rows.clone());
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        let first = heights(&rt);
        settle(&mut rt);
        let last = heights(&rt);
        // The arriving row itself keeps the list's own arrival; the rows already there stay put.
        let arrived = rows.last().map(|m| m.ts.as_str());
        let common: Vec<_> = first
            .iter()
            .filter(|h| Some(h.0.as_str()) != arrived && last.iter().any(|l| l.0 == h.0))
            .collect();
        assert!(common.len() > 2);
        for h in common {
            assert!(last.contains(h), "{name}: {h:?} lands at once");
        }
    }
}

/// Toggles a row in the middle of the list and returns each 1/60 s frame's top of the row above,
/// of the row below and the row's height, from the commit to well after it settles.
fn trace(scrolled: bool, save: bool) -> Vec<[f32; 3]> {
    let (mut rt, ts, above, below) = open_general_at(scrolled);
    if !save {
        toggle(&mut rt, &ts, true);
        rt.settle_all();
    }
    toggle(&mut rt, &ts, save);
    let at = |rt: &Runtime<State>| [rect(rt, &above)[1], rect(rt, &below)[1], rect(rt, &ts)[3]];
    let mut frames = vec![at(&rt)];
    for _ in 0..30 {
        step(&mut rt, 1.0 / 60.0);
        frames.push(at(&rt));
    }
    frames
}

/// Saving or unsaving moves no row in one jump, in a list at its bottom and in one scrolled up:
/// the row below keeps its place and the row above eases by the line's height. A row sitting beside
/// the list's growth stack inside the viewport made Rune take a shrink's new extent whole at a
/// pinned end, so the rows above jumped down.
#[test]
fn toggling_moves_no_row_in_one_frame() {
    for (scrolled, save) in [(false, true), (false, false), (true, true), (true, false)] {
        let what = format!("scrolled {scrolled}, save {save}");
        let f = trace(scrolled, save);
        let (first, last) = (f[0], f[f.len() - 1]);
        let moved = if save { -SAVED_LABEL_H } else { SAVED_LABEL_H };
        assert!(
            (last[0] - first[0] - moved).abs() < 0.5,
            "{what}: the row above ends {moved} away: {first:?} to {last:?}"
        );
        assert!(
            f.iter().all(|r| (r[1] - first[1]).abs() < 0.5),
            "{what}: the row below stays: {f:?}"
        );
        let step = |i: usize| f.windows(2).map(move |w| (w[1][i] - w[0][i]).abs());
        let biggest = step(0).fold(0.0, f32::max);
        assert!(
            biggest < SAVED_LABEL_H * 0.35,
            "{what}: the row above jumps {biggest} px in a frame: {f:?}"
        );
        let mid = f
            .iter()
            .filter(|r| (r[0] - first[0]).abs() > 1.0 && (r[0] - last[0]).abs() > 1.0);
        assert!(
            mid.count() >= 4,
            "{what}: the row above eases over frames: {f:?}"
        );
    }
}

/// A reply of the open thread, from its rows.
fn reply_saved(rt: &Runtime<State>, ts: &str) -> bool {
    let thread = rt.state.view_state().thread.as_ref().expect("a thread");
    thread.rows.iter().any(|m| m.ts == ts && m.saved)
}

/// Frames of a reply toggled in a long thread at its bottom: the top of the row above, of the row
/// below and the reply's height, from the commit to well after it settles.
fn reply_trace(save: bool) -> Vec<[f32; 3]> {
    let mut rt = demo_runtime();
    rt.set_viewport((1400.0, 800.0), 1.0);
    rt.click("CDEMOGEN");
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOGEN")
    });
    settle(&mut rt);
    let root = rt
        .state
        .view_state()
        .messages
        .iter()
        .max_by_key(|m| m.reply_count)
        .expect("a thread root")
        .ts
        .clone();
    rt.click(&format!("replies-{root}"));
    wait(&mut rt, "the thread", |s| {
        s.view_state()
            .thread
            .as_ref()
            .is_some_and(|t| t.rows.len() > 3)
    });
    // A window short enough that the thread's replies overflow and the list rests at its bottom.
    rt.set_viewport((1400.0, 470.0), 1.0);
    rt.settle_all();
    settle(&mut rt);
    let rows: Vec<String> = rt
        .state
        .view_state()
        .thread
        .as_ref()
        .unwrap()
        .rows
        .iter()
        .map(|m| m.ts.clone())
        .collect();
    let key = |ts: &str| format!("thread-{ts}");
    let list = rect(&rt, &format!("thread-list-{root}"));
    // The second to last reply, wholly in view, with the row above it mounted.
    let i = rows.len() - 2;
    let e = rect(&rt, &key(&rows[i]));
    assert!(
        e[1] > list[1] && e[1] + e[3] < list[1] + list[3],
        "the reply shows: {e:?} in {list:?}"
    );
    assert!(rows.len() > 3 && info(&rt, &key(&rows[i - 1])).is_some());
    let (above, ts, below) = (key(&rows[i - 1]), rows[i].clone(), key(&rows[i + 1]));
    let toggle = |rt: &mut Runtime<State>, want: bool| {
        hover(rt, &key(&ts));
        let r = rect(rt, &format!("thread-save-{ts}"));
        let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
        let deadline = Instant::now() + Duration::from_secs(20);
        while reply_saved(rt, &ts) != want {
            assert!(Instant::now() < deadline, "core never answered");
            std::thread::sleep(Duration::from_millis(10));
            rt.update(|s, tx: &mut Tx| s.wake_refresh(tx, false));
        }
    };
    if !save {
        toggle(&mut rt, true);
        rt.settle_all();
    }
    toggle(&mut rt, save);
    let at = |rt: &Runtime<State>| {
        [
            rect(rt, &above)[1],
            rect(rt, &below)[1],
            rect(rt, &key(&ts))[3],
        ]
    };
    let mut frames = vec![at(&rt)];
    for _ in 0..30 {
        step(&mut rt, 1.0 / 60.0);
        frames.push(at(&rt));
    }
    frames
}

/// A reply saved or unsaved in a long thread at its bottom moves no row in one jump, as in the
/// channel: the row below keeps its place and the row above eases by the line's height.
#[test]
fn toggling_a_reply_moves_no_row_in_one_frame() {
    for save in [true, false] {
        let f = reply_trace(save);
        let (first, last) = (f[0], f[f.len() - 1]);
        let moved = if save { -SAVED_LABEL_H } else { SAVED_LABEL_H };
        assert!(
            (last[0] - first[0] - moved).abs() < 0.5,
            "save {save}: the row above ends {moved} away: {first:?} to {last:?}"
        );
        assert!(
            f.iter().all(|r| (r[1] - first[1]).abs() < 0.5),
            "save {save}: the row below stays: {f:?}"
        );
        let biggest = f
            .windows(2)
            .map(|w| (w[1][0] - w[0][0]).abs())
            .fold(0.0, f32::max);
        assert!(
            biggest < SAVED_LABEL_H * 0.35,
            "save {save}: the row above jumps {biggest} px in a frame: {f:?}"
        );
    }
}

/// The saved list arrives after the channel is on screen (at a start, or a slow load): rows gain
/// their "Saved for later" line, and the newest row of a list at its end does not move.
#[test]
fn the_saved_list_arriving_leaves_the_newest_row_in_place() {
    let (mut rt, _, _) = open_general();
    rt.state.edit_view(|v| v.saved_arrived = false);
    rt.invalidate();
    settle(&mut rt);

    let mut view = rt.state.view_state().clone();
    let n = view.messages.len();
    for m in &mut view.messages[n - 4..n - 1] {
        std::sync::Arc::make_mut(m).saved = true;
    }
    view.saved_arrived = true;
    let newest = view.messages[n - 1].key().to_string();
    let was = rect(&rt, &newest);
    rt.update(|s, tx| s.wake_with(view, tx));
    for frame in 0..20 {
        step(&mut rt, 1.0 / 60.0);
        assert_eq!(rect(&rt, &newest), was, "frame {frame}");
    }
}

/// The saved list landing in one workspace, with another one shown before its frame is
/// presented, leaves no list of the first without motion.
#[test]
fn a_workspace_switch_during_the_saved_landing_keeps_the_list_animating() {
    let state = State::demo(None, false, chrono_tz::Tz::UTC, None);
    let (mut rt, ts, _, below) = open_general_in(support::launch(state, true), false);
    rt.state.edit_view(|v| v.saved_arrived = false);
    let mut view = rt.state.view_state().clone();
    view.saved_arrived = true;
    rt.update(|s, tx| s.wake_with(view, tx));
    rt.frame(1.0 / 60.0);
    let held = rt.core_mut().take_after_presented();
    rt.click("workspace-tile-TDEMO2");
    assert_eq!(rt.state.view_state().team_id, "TDEMO2");
    for id in held {
        rt.core_mut()
            .answer_after_presented(id, PresentedOutcome::Presented(None));
    }
    rt.click("workspace-tile-TDEMO");
    rt.settle_all();
    settle(&mut rt);
    let h0 = rect(&rt, &ts)[3];
    toggle(&mut rt, &ts, true);
    plays(&mut rt, &ts, &below, h0, h0 + SAVED_LABEL_H, true);
}
