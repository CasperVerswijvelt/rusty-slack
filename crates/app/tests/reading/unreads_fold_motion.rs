//! Folding a group of the Unreads view eases what follows, by click and by key.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{ViewBody, ViewStatus};
use std::sync::{Arc, PoisonError, RwLock};
use support::folds::{FRAME, biggest, press, ready, rect};
use support::{has_key, info, settle, step, wait};

/// Reduce Motion is one global switch: the test that turns it on runs alone.
static MOTION: RwLock<()> = RwLock::new(());

/// The same for a group of the Unreads view, by its header.
#[test]
fn folding_an_unreads_group_eases_what_follows_beneath_its_header() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = ready();
    rt.click("top-unreads");
    wait(&mut rt, "the unreads", |s| {
        let v = s.view_state().view.as_ref();
        v.is_some_and(|d| {
            let g = d.unreads();
            g.len() > 1 && g.iter().all(|g| g.state == ViewStatus::Ready)
        })
    });
    settle(&mut rt);
    let v = rt.state.view_state().view.clone().unwrap();
    let ids: Vec<&str> = v.unreads().iter().map(|g| g.channel.as_str()).collect();
    let head = format!("unread-header-{}", ids[0]);
    let body = format!("unread-body-{}", ids[0]);
    let next = format!("unread-header-{}", ids[1]);
    let (at, open) = (rect(&rt, &head)[1], rect(&rt, &next)[1]);
    // Left of the name: the caret. The click folds at once, core has no part in it.
    for (turns_back, frames) in [(false, 5), (true, 30), (false, 30)] {
        let start = rect(&rt, &next)[1];
        press(&mut rt, &head);
        let mut ys = Vec::new();
        for _ in 0..frames {
            step(&mut rt, FRAME);
            let n = rect(&rt, &next);
            // The group is one block only while it moves.
            if let Some(f) = info(&rt, &body) {
                let f = f.rect;
                assert!(n[1] >= f[1] + f[3] - 0.5, "drawn over: {f:?} {n:?}");
            }
            assert!((rect(&rt, &head)[1] - at).abs() < 0.5, "the header stays");
            ys.push(n[1]);
        }
        let end = ys[ys.len() - 1];
        assert!(biggest(start, &ys) < (open - at) * 0.35, "a jump: {ys:?}");
        if turns_back {
            assert!((end - open).abs() < 0.5, "opens again: {ys:?}");
        } else {
            assert!(end < start - 20.0, "it folds: {ys:?}");
        }
    }
}

/// At rest the Unreads list is its single rows, so its length is theirs, also after a group
/// folded and opened again.
#[test]
fn the_unreads_list_at_rest_is_the_sum_of_its_rows() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = ready();
    rt.click("top-unreads");
    wait(&mut rt, "the unreads", |s| {
        let v = s.view_state().view.as_ref();
        v.is_some_and(|d| {
            let g = d.unreads();
            g.len() > 1 && g.iter().all(|g| g.state == ViewStatus::Ready)
        })
    });
    settle(&mut rt);
    let rows = |rt: &Runtime<State>| {
        let of = |p: &str| {
            rt.elements()
                .into_iter()
                .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with(p)) && !e.exiting)
                .collect::<Vec<_>>()
        };
        assert!(of("unread-body-").is_empty(), "no block at rest");
        let list = rect(rt, "unread-rows");
        let all: Vec<_> = ["unread-header-", "unread-row-"]
            .iter()
            .flat_map(|p| of(p))
            .collect();
        let sum: f32 = all.iter().map(|e| e.rect[3]).sum();
        let last = all.iter().fold(0.0f32, |m, e| m.max(e.rect[1] + e.rect[3]));
        // The list's own bottom padding is all that follows the last row.
        let pad = list[1] + list[3] - last;
        assert!((list[3] - sum - pad).abs() < 1.0, "{list:?} {sum} {pad}");
        (of("unread-row-").len(), list[3], pad)
    };
    let start = rows(&rt);
    let v = rt.state.view_state().view.clone().unwrap();
    let head = format!("unread-header-{}", v.unreads()[0].channel);
    press(&mut rt, &head);
    settle(&mut rt);
    let shut = rows(&rt);
    assert!(shut.0 < start.0 && shut.1 < start.1, "{start:?} {shut:?}");
    assert!((shut.2 - start.2).abs() < 0.5);
    press(&mut rt, &head);
    settle(&mut rt);
    let again = rows(&rt);
    assert_eq!(again.0, start.0);
    assert!((again.1 - start.1).abs() < 0.5, "{start:?} {again:?}");
}

/// The Unreads view with five groups of `n` rows each, in a 1200x800 window.
fn long_unreads(n: usize) -> Runtime<State> {
    let mut rt = ready();
    rt.click("top-unreads");
    wait(&mut rt, "the unreads", |s| {
        let v = s.view_state().view.as_ref();
        v.is_some_and(|d| {
            let g = d.unreads();
            !g.is_empty() && g.iter().all(|g| g.state == ViewStatus::Ready)
        })
    });
    rt.state.edit_view(|v| {
        let data = Arc::make_mut(v.view.as_mut().unwrap());
        let ViewBody::Unreads(list) = &mut data.body else {
            panic!("not the unreads");
        };
        let groups = &mut list.groups;
        let base = groups[0].clone();
        *groups = (0..5)
            .map(|g| {
                let mut group = base.clone();
                group.channel = format!("CFOLD{g}");
                group.rows = (0..n)
                    .map(|r| {
                        let mut row = (*base.rows[0]).clone();
                        row.ts = format!("{}.{r:06}", 1_700_000_000 + g);
                        Arc::new(row)
                    })
                    .collect();
                group
            })
            .collect();
    });
    rt.invalidate();
    settle(&mut rt);
    rt
}

/// Scrolls so that the top of `key` is `above` px over the top of the Unreads list, and gives
/// that top.
fn scroll_past(rt: &mut Runtime<State>, key: &str, above: f32) -> f32 {
    // Unscrolled (the arrows scroll), the rows start at the viewport's top.
    rt.update(|_, tx| tx.scroll_to_y("unread-rows", 0.0));
    settle(rt);
    let top = rect(rt, "unread-rows")[1];
    // Down a step at a time until it is drawn, then to its exact place.
    let by = |rt: &mut Runtime<State>, y: f32| {
        rt.update(|_, tx| tx.scroll_by_f64("unread-rows", None, Some(f64::from(y))));
        settle(rt);
    };
    for _ in 0..40 {
        if info(rt, key).is_some_and(|i| i.rect[1] < top + 600.0) {
            break;
        }
        by(rt, 300.0);
    }
    let d = rect(rt, key)[1] - top + above;
    by(rt, d);
    top
}

/// The top of `key` in each of 30 frames, `None` while it is not drawn.
fn tops(rt: &mut Runtime<State>, key: &str) -> Vec<Option<f32>> {
    (0..30)
        .map(|_| {
            step(rt, FRAME);
            info(rt, key).map(|i| i.rect[1])
        })
        .collect()
}

/// Left on a group whose header is scrolled off brings the folded header back into view.
#[test]
fn folding_by_key_brings_the_header_into_view() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let head = "unread-header-CFOLD2";
    for rows in [14, 30] {
        for above in [60.0, 200.0, 400.0, 700.0] {
            let mut rt = long_unreads(rows);
            for _ in 0..2 {
                support::press(&mut rt, Key::Down, Mods::NONE);
            }
            let top = scroll_past(&mut rt, head, above);
            support::press(&mut rt, Key::Left, Mods::NONE);
            let ys = tops(&mut rt, head);
            let end = ys[29];
            assert!(
                end.is_some_and(|y| y >= top - 0.5 && y < 780.0),
                "{rows} rows, {above} above: {ys:?}"
            );
            // The block gives way to nothing after 250 ms: the header holds still through it.
            for w in ys[14..].windows(2) {
                let d = (w[1].unwrap() - w[0].unwrap()).abs();
                assert!(d < 8.0, "{rows} rows, {above} above: a jump {ys:?}");
            }
        }
    }
}

/// A click in the middle and at the end of a scrolled list: the hand-over between single rows
/// and one block moves nothing by itself.
#[test]
fn folding_in_a_scrolled_unreads_list_never_jumps() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    for (group, above) in [(2, -100.0), (4, -300.0)] {
        // Eight rows: the last header still shows with the list at its end.
        let mut rt = long_unreads(8);
        let head = format!("unread-header-CFOLD{group}");
        let row = format!("unread-row-CFOLD{group}-{}.000000", 1_700_000_000 + group);
        let top = scroll_past(&mut rt, &head, above);
        if group == 4 {
            rt.update(|_, tx| tx.scroll_by_f64("unread-rows", None, Some(1.0e6)));
            settle(&mut rt);
        }
        for turn in ["folds", "opens"] {
            let mut last = rect(&rt, &head)[1];
            let start = last;
            assert!(start > top && start < 750.0, "the header shows: {start}");
            press(&mut rt, &head);
            let ys = tops(&mut rt, &head);
            let mut most = 0.0f32;
            for y in &ys {
                let y = y.unwrap_or_else(|| panic!("{turn} {group}: lost {ys:?}"));
                most = most.max((y - last).abs());
                last = y;
            }
            // In the middle the header stays; at the end it glides as the list shrinks.
            let bound = if group == 2 { 0.5 } else { 130.0 };
            assert!(most < bound, "{turn} {group} from {start}: {most} {ys:?}");
            settle(&mut rt);
            assert_eq!(has_key(&rt, &row), turn == "opens", "{turn} {group}");
        }
    }
}

/// Two clicks before the first frame is shown leave an open group as it was.
#[test]
fn a_second_click_before_the_first_frame_is_shown_changes_nothing() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = long_unreads(3);
    let (head, next) = ("unread-header-CFOLD0", "unread-header-CFOLD1");
    let open = rect(&rt, next)[1];
    press(&mut rt, head);
    press(&mut rt, head);
    assert!((rect(&rt, next)[1] - open).abs() < 0.5, "snapped shut");
    let ys = tops(&mut rt, next);
    assert!(
        ys.iter().all(|y| (y.unwrap() - open).abs() < 0.5),
        "it moves: {ys:?}"
    );
    assert!(!has_key(&rt, "unread-body-CFOLD0"));
}

#[test]
fn reduce_motion_folds_an_unreads_group_at_once() {
    let _motion = MOTION.write().unwrap_or_else(PoisonError::into_inner);
    let mut rt = long_unreads(3);
    rt.set_system_reduced_motion(true);
    rt.frame(FRAME);
    let next = "unread-header-CFOLD1";
    let open = rect(&rt, next)[1];
    press(&mut rt, "unread-header-CFOLD0");
    rt.frame(FRAME);
    // The rows fade out in place (a fade keeps its time), then what follows is there at once.
    let mut last = open;
    let moves = tops(&mut rt, next)
        .into_iter()
        .filter(|y| {
            assert!(!has_key(&rt, "unread-body-CFOLD0"));
            let moved = (y.unwrap() - last).abs() > 0.5;
            last = y.unwrap();
            moved
        })
        .count();
    assert!(moves == 1 && open - last > 20.0, "{moves} {open} {last}");
    rt.set_system_reduced_motion(false);
    rt.frame(FRAME);
}
