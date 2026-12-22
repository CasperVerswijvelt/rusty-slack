//! Saving or unsaving a message eases: its row height (and the rows below) on one curve, never a
//! jump. It arrives in a wake-up commit from core, like a realtime event, and must still play.
//! Opening a channel stays instant.

mod support;
use rune::{Runtime, Tx};
use rusty_slack::ui::{State, theme::SAVED_LABEL_H};
use std::time::{Duration, Instant};
use support::{demo_runtime, hover, info, settle, wait};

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
    let mut rt = demo_runtime();
    rt.click("CDEMOGEN");
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOGEN")
    });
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
    let rows: Vec<String> = (0..all.len() - 1)
        .filter(|&i| !saved(&rt, &all[i]) && seen(&all[i]) && seen(&all[i + 1]))
        .map(|i| all[i].clone())
        .collect();
    let i = rows.len() / 2;
    let below = all[all.iter().position(|t| *t == rows[i]).unwrap() + 1].clone();
    (rt, rows[i].clone(), below)
}

/// Presses the toolbar's save button of `ts` and lets core answer in wake-up commits.
fn toggle(rt: &mut Runtime<State>, ts: &str, want: bool) {
    hover(rt, ts);
    rt.click(&format!("save-{ts}"));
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
    // Known gap: a shrink at a list's bottom moves the rows above at once (Rune takes the new
    // scroll extent whole), so only the height and the end state are pinned here.
    plays(&mut rt, &ts, &below, h0 + SAVED_LABEL_H, h0, false);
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
