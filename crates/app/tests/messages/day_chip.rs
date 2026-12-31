//! The sticky day chip: the hand-over between two days follows the scroll offset exactly, and
//! two chips of one day never show. Headless, on demo data.

use crate::compact::pick;
use crate::support;
use rune::{Env, Key, Mods, Runtime};
use rusty_slack::ui::{self, State, theme::MIN_WINDOW};
use slack_core::{ListItem, MessageLayout, SendState, list_items};
use std::sync::Arc;
use support::{
    click, demo_runtime, demo_runtime_keys, demo_state, has_key, hover, info, message_rows,
    overlap_points, pointer_away, press, settle, step, topmost_in, wait,
};

const LIST: &str = "message-list";

/// A chip row as drawn: its key and rect (x, y, w, h) in window points.
struct Chip {
    key: String,
    rect: [f32; 4],
}

fn rect_of(rt: &Runtime<State>, key: &str) -> Option<[f32; 4]> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .map(|e| e.rect)
}

/// The chip rows among `els`, top first.
fn chips_of(els: &[rune::ElementInfo]) -> Vec<Chip> {
    let mut out: Vec<Chip> = els
        .iter()
        .filter_map(|e| {
            let key = e.key.clone()?;
            (key.starts_with("day-") && key != "day-line").then_some(Chip { key, rect: e.rect })
        })
        .collect();
    out.sort_by(|a, b| a.rect[1].total_cmp(&b.rect[1]));
    out
}

/// The mounted chip rows, top first.
fn chips(rt: &Runtime<State>) -> Vec<Chip> {
    let els: Vec<_> = rt.elements().into_iter().filter(|e| !e.exiting).collect();
    chips_of(&els)
}

fn scroll_to(rt: &mut Runtime<State>, y: f32) {
    rt.update(|_, tx| tx.scroll_to_y(LIST, y));
    step(rt, 1.0 / 60.0);
    step(rt, 1.0 / 60.0);
}

fn opened() -> Runtime<State> {
    let mut rt = demo_runtime();
    rt.state.open_channel("CDEMOFIRE");
    wait(&mut rt, "messages", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOFIRE")
            && s.view_state().messages.len() > 20
    });
    settle(&mut rt);
    rt
}

#[test]
fn chips_hand_over_with_the_scroll_and_never_double() {
    let mut rt = opened();
    let list = rect_of(&rt, LIST).expect("the list");
    let top = list[1];
    // The stuck row's place and a row's height, read where a day sits mid-way.
    let row_h = chips(&rt).first().expect("a chip").rect[3];
    let mut inset = None;
    let (mut before, mut touching, mut half, mut after) = (0, 0, 0, 0);
    let mut y = 0.0;
    while y < 40000.0 {
        scroll_to(&mut rt, y);
        let cs = chips(&rt);
        // Coarse in the middle of a day, fine while a hand-over is near: the next chip is
        // within the stuck row's height and the slack where it only touches (about 45).
        // Further out a step ends at 50, so no hand-over is skipped.
        let gap = cs
            .iter()
            .skip(1)
            .map(|c| c.rect[1] - top)
            .fold(f32::MAX, f32::min);
        y += if gap < 56.0 {
            6.0
        } else {
            (gap - 50.0).clamp(6.0, 150.0).floor()
        };
        // No two chips for the same day, none on top of another.
        for w in cs.windows(2) {
            assert_ne!(w[0].key, w[1].key);
            assert!(
                w[0].rect[1] + w[0].rect[3] <= w[1].rect[1] + 0.5,
                "chips overlap at {y}: {:?} {:?}",
                w[0].rect,
                w[1].rect
            );
        }
        // Chips are only above the viewport's bottom and never draw over the header.
        for c in &cs {
            if c.rect[1] + c.rect[3] > top {
                assert!(c.rect[1] >= top - row_h, "{:?}", c.rect);
            }
        }
        let Some(a) = cs
            .iter()
            .find(|c| c.rect[1] <= top + 8.0 && c.rect[1] + c.rect[3] > top)
        else {
            continue;
        };
        let stick = *inset.get_or_insert(a.rect[1] - top);
        let next = cs.iter().find(|c| c.rect[1] > a.rect[1] + 0.5);
        let a_top = a.rect[1] - top;
        match next {
            // The next day is far: this chip holds its place exactly.
            Some(b) if b.rect[1] - top >= stick + row_h => {
                assert!(
                    (a_top - stick).abs() < 0.5,
                    "stuck at {y}: {a_top} vs {stick}"
                );
                if b.rect[1] - top - stick - row_h < 6.5 {
                    touching += 1;
                } else {
                    before += 1;
                }
            }
            // The next chip pushes it up: its bottom meets the next top.
            Some(b) => {
                let bottom = a.rect[1] + a.rect[3];
                assert!(
                    // Half a point is one pixel of rounding at 1x.
                    (bottom - b.rect[1]).abs() <= 0.5,
                    "pushed at {y}: {bottom} vs {}",
                    b.rect[1]
                );
                if b.rect[1] - top > stick {
                    half += 1;
                } else {
                    after += 1;
                }
            }
            None => {}
        }
    }
    assert!(
        before > 0 && touching > 0 && half > 0 && after > 0,
        "{before} {touching} {half} {after}"
    );
}

/// Message key (without the pane prefix) to its day: the chip row key and the words it says.
type DayOf = std::collections::HashMap<String, (String, String)>;

fn days_of(rows: &[std::sync::Arc<slack_core::MessageRow>], today: chrono::NaiveDate) -> DayOf {
    let mut day_of = DayOf::new();
    let mut current = (String::new(), String::new());
    for it in &list_items(rows) {
        match it {
            ListItem::Day { day, .. } => {
                current = (
                    format!("day-{day}"),
                    it.chip_label(today).unwrap_or_default(),
                )
            }
            ListItem::Message(r) => {
                day_of.insert(rows[*r].ts.clone(), current.clone());
            }
        }
    }
    day_of
}

/// The chip stuck under the header of `els` and the day of the first message that shows below
/// it must agree, in key and in the words drawn. False when no chip is stuck.
fn check_stuck(els: &[rune::ElementInfo], top: f32, day_of: &DayOf, pane: &str) -> bool {
    let chip_prefix = format!("{pane}day-");
    let stuck = els
        .iter()
        .filter(|e| {
            e.key
                .as_deref()
                .is_some_and(|k| k.starts_with(&chip_prefix) && k != "day-line")
        })
        .filter(|e| e.rect[1] <= top + 8.0 && e.rect[1] + e.rect[3] > top)
        .max_by(|a, b| a.rect[1].total_cmp(&b.rect[1]));
    // The message the line below the chip falls on (none while a chip row is there).
    let first = els
        .iter()
        .filter_map(|e| {
            let key = e.key.as_deref()?.strip_prefix(pane)?;
            Some((e.rect, day_of.get(key)?))
        })
        .find(|(r, _)| r[1] <= top + 40.0 && r[1] + r[3] > top + 40.0);
    let (Some((_, (key, label))), Some(stuck)) = (first, stuck) else {
        return false;
    };
    assert_eq!(stuck.key.as_deref(), Some(format!("{pane}{key}").as_str()));
    let r = stuck.rect;
    let drawn = els.iter().any(|e| {
        e.text.as_deref() == Some(label.as_str())
            && e.rect[1] >= r[1]
            && e.rect[1] + e.rect[3] <= r[1] + r[3] + 0.5
    });
    assert!(drawn, "chip {:?} does not say {label:?}", stuck.key);
    true
}

fn utc_today() -> chrono::NaiveDate {
    slack_core::today_in(chrono_tz::Tz::UTC)
}

#[test]
fn the_stuck_chip_is_the_day_of_the_top_message() {
    // Taken as the app takes its own, so midnight cannot come between.
    let today = utc_today();
    let mut rt = opened();
    let top = rect_of(&rt, LIST).expect("the list")[1];
    let day_of = days_of(&rt.state.view_state().messages, today);
    let (mut y, mut checked) = (0.0, 0);
    // All of the loaded history, so a day handed over wrongly anywhere shows.
    while y < 40000.0 {
        scroll_to(&mut rt, y);
        y += 53.0;
        let els: Vec<_> = rt.elements().into_iter().filter(|e| !e.exiting).collect();
        checked += usize::from(check_stuck(&els, top, &day_of, ""));
    }
    assert!(checked > 40, "{checked}");
}

#[test]
fn the_thread_chip_names_the_day_of_its_rows() {
    let today = utc_today();
    let mut rt = demo_runtime_keys();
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
        .find(|m| m.reply_count > 0)
        .expect("a thread root")
        .ts
        .clone();
    rt.click(&format!("replies-{root}"));
    wait(&mut rt, "the thread", |s| {
        s.view_state()
            .thread
            .as_ref()
            .is_some_and(|t| t.rows.len() > 1)
    });
    settle(&mut rt);
    let rows = rt.state.view_state().thread.as_ref().unwrap().rows.clone();
    let day_of = days_of(&rows, today);
    let els: Vec<_> = rt.elements().into_iter().filter(|e| !e.exiting).collect();
    let top = els
        .iter()
        .find(|e| e.key.as_deref() == Some("thread-rows"))
        .expect("the thread list")
        .rect[1];
    assert!(
        check_stuck(&els, top, &day_of, "thread-"),
        "no chip under the thread header"
    );
    // A thread chip is a label, not the jump button.
    assert!(!els.iter().any(|e| {
        e.key
            .as_deref()
            .is_some_and(|k| k.starts_with("jump-thread-"))
    }));

    // A window short enough that the replies scroll under the chip: it stays stuck there, over
    // the day of the row below it, all the way down.
    rt.set_viewport((1400.0, 470.0), 1.0);
    rt.settle_all();
    settle(&mut rt);
    let list = list_key_of(&rt, &root);
    let max = rt.scroll_max_f64(&list).expect("the thread scrolls").1 as f32;
    assert!(max > 40.0, "{max}");
    let top = rect_of(&rt, &list).expect("the thread list")[1];
    let (mut y, mut checked) = (0.0, 0);
    while y <= max {
        rt.update(|_, tx| tx.scroll_to_y(&list, y));
        step(&mut rt, 1.0 / 60.0);
        step(&mut rt, 1.0 / 60.0);
        let els: Vec<_> = rt.elements().into_iter().filter(|e| !e.exiting).collect();
        checked += usize::from(check_stuck(&els, top, &day_of, "thread-"));
        y += 13.0;
    }
    assert!(checked > 3, "{checked} of {max}");
}

/// The stuck chip of a thread is opaque: a press on it does not reach the name under it.
#[test]
fn a_press_on_the_thread_chip_does_not_open_who_is_under_it() {
    let mut rt = demo_runtime_keys();
    rt.click("CDEMOGEN");
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOGEN")
    });
    settle(&mut rt);
    let messages = &rt.state.view_state().messages;
    let root = messages.iter().find(|m| m.reply_count > 0);
    let root = root.expect("a thread root").ts.clone();
    rt.click(&format!("replies-{root}"));
    wait(&mut rt, "the thread", |s| {
        let thread = s.view_state().thread.as_ref();
        thread.is_some_and(|t| t.rows.len() > 1)
    });
    rt.set_viewport((1400.0, 470.0), 1.0);
    rt.settle_all();
    settle(&mut rt);
    let list = list_key_of(&rt, &root);
    let max = rt.scroll_max_f64(&list).expect("the thread scrolls").1 as f32;
    // Scrolls until an author's name is under the pill.
    let under = |rt: &Runtime<State>| {
        let pill = rt.elements().into_iter().find(|e| {
            !e.exiting
                && e.key
                    .as_deref()
                    .is_some_and(|k| k.starts_with("pill-thread-day-"))
        })?;
        rt.elements().into_iter().find_map(|e| {
            let name = e.key.as_deref()?.starts_with("author-thread-");
            let (x, y) = *overlap_points(pill.rect, e.visible).get(14)?;
            (name && !e.exiting).then_some((x, y))
        })
    };
    let mut y = 0.0;
    let at = loop {
        assert!(y <= max, "no name ever came under the chip");
        rt.update(|_, tx| tx.scroll_to_y(&list, y));
        settle(&mut rt);
        if let Some(at) = under(&rt) {
            break at;
        }
        y += 3.0;
    };
    click_at(&mut rt, [at.0, at.1, 0.0, 0.0]);
    assert!(
        rt.state.view_state().profile.is_none(),
        "the hidden name took the press"
    );
}

fn list_key_of(rt: &Runtime<State>, root: &str) -> String {
    let key = format!("thread-list-{root}");
    assert!(has_key(rt, &key), "no {key}");
    key
}

/// Room a chip row leaves between its pill and its own bottom edge.
const ROW_BELOW_PILL: f32 = 2.75;

#[test]
fn repeated_up_keeps_the_focused_row_clear_of_the_chip() {
    let mut rt = demo_runtime_keys();
    rt.state.open_channel("CDEMOFIRE");
    wait(&mut rt, "messages", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOFIRE")
            && s.view_state().messages.len() > 20
    });
    settle(&mut rt);
    let top = rect_of(&rt, LIST).expect("the list")[1];
    // Shift+Up in the empty composer focuses the newest message, then each Up the one before.
    press(&mut rt, Key::Up, Mods::SHIFT);
    for n in 0..60 {
        let ts = rt
            .state
            .focused_message()
            .expect("a focused message")
            .to_string();
        settle(&mut rt);
        let r = rect_of(&rt, &ts).unwrap_or_else(|| panic!("focused row {ts} not drawn at {n}"));
        // Every chip row above the row: its pill must end before the row starts.
        let cover = chips(&rt)
            .iter()
            .filter(|c| c.rect[1] <= r[1])
            .map(|c| c.rect[1] + c.rect[3] - ROW_BELOW_PILL)
            .fold(top, f32::max);
        assert!(
            r[1] >= cover - 0.5,
            "focused row {ts} under a chip at step {n}: top {} vs chip bottom {cover}",
            r[1]
        );
        press(&mut rt, Key::Up, Mods::NONE);
    }
}

/// Scrolls until a message starts just under the stuck chip and hovers it. Returns its ts, the
/// chip's pill and the toolbar.
fn hover_under_the_chip(rt: &mut Runtime<State>) -> (String, [f32; 4], [f32; 4]) {
    let top = rect_of(rt, LIST).expect("the list")[1];
    let is_ts = |k: &str| k.chars().all(|c| c.is_ascii_digit() || c == '.') && k.contains('.');
    let mut found = None;
    let mut y = 300.0;
    while found.is_none() && y < 3000.0 {
        scroll_to(rt, y);
        y += 7.0;
        found = rt
            .elements()
            .into_iter()
            .filter(|e| !e.exiting)
            .filter_map(|e| Some((e.key.filter(|k| is_ts(k))?, e.rect)))
            .find(|(_, r)| r[1] >= top + 34.0 && r[1] <= top + 46.0 && r[3] > 40.0);
    }
    let (ts, row) = found.expect("a message right under the chip");
    rt.pointer_move(row[0] + 4.0, row[1] + row[3] / 2.0);
    settle(rt);
    let pill = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .find(|e| {
            e.key.as_deref().is_some_and(|k| k.starts_with("jump-day-")) && e.rect[1] < top + 40.0
        })
        .expect("the stuck chip")
        .rect;
    let bar = info(rt, &format!("actions-{ts}"))
        .expect("the toolbar")
        .rect;
    (ts, pill, bar)
}

fn under_chip_runtime(size: (f32, f32)) -> Runtime<State> {
    let mut rt = Runtime::new(demo_state(), ui::view, size, Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    rt.state.open_channel("CDEMOFIRE");
    wait(&mut rt, "messages", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOFIRE")
            && s.view_state().messages.len() > 20
    });
    settle(&mut rt);
    rt
}

fn overlaps(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
}

fn click_at(rt: &mut Runtime<State>, r: [f32; 4]) {
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_down(x, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(x, y);
    settle(rt);
}

/// In a narrow pane (a thread open, or a small window) the toolbar of the row under the stuck
/// chip drops below the chip: both can be hovered and clicked.
#[test]
fn a_narrow_pane_drops_the_toolbar_below_the_stuck_chip() {
    for (size, thread) in [(MIN_WINDOW, false), ((1200.0, 800.0), true)] {
        let mut rt = under_chip_runtime(size);
        if thread {
            let ts = rt.state.view_state().messages.iter().rev().nth(1);
            let ts = ts.expect("a message").ts.clone();
            hover(&mut rt, &ts);
            click(&mut rt, &format!("reply-{ts}"));
            wait(&mut rt, "the thread", |s| s.view_state().thread.is_some());
        }
        let (ts, pill, bar) = hover_under_the_chip(&mut rt);
        assert!(!overlaps(bar, pill), "{size:?}: {bar:?} over {pill:?}");
        let react = info(&rt, &format!("react-{ts}")).expect("React").rect;
        assert!(!overlaps(react, pill), "{size:?}: React under the chip");
        // Down the row to the button, as a hand does.
        let (x, y) = (react[0] + react[2] / 2.0, react[1] + react[3] / 2.0);
        rt.pointer_move(x, y);
        settle(&mut rt);
        assert!(
            topmost_in(&rt, x, y, &format!("react-{ts}")),
            "{size:?}: React cannot be hovered"
        );
        click_at(&mut rt, react);
        assert!(
            has_key(&rt, "emoji-picker"),
            "{size:?}: React took no click"
        );
        press(&mut rt, Key::Escape, Mods::NONE);
        settle(&mut rt);
        let (_, pill, _) = hover_under_the_chip(&mut rt);
        click_at(&mut rt, pill);
        assert!(has_key(&rt, "day-menu"), "{size:?}: the chip took no click");
    }
}

/// A row hovered while the pane is wide reports nothing: narrowed, it has to take that up.
#[test]
fn a_toolbar_hovered_wide_drops_below_the_chip_once_the_pane_narrows() {
    let mut rt = under_chip_runtime((1200.0, 800.0));
    let (ts, _, _) = hover_under_the_chip(&mut rt);
    rt.set_viewport(MIN_WINDOW, 1.0);
    settle(&mut rt);
    let top = rect_of(&rt, LIST).expect("the list")[1];
    // The same row back under the chip, the pointer not moved.
    rt.update(|_, tx| tx.scroll_into_view(ts.clone()));
    settle(&mut rt);
    let mut y = 300.0;
    let under = |r: [f32; 4]| r[1] >= top + 34.0 && r[1] <= top + 46.0;
    while !rect_of(&rt, &ts).is_some_and(under) {
        assert!(y < 3000.0, "the row never came under the chip");
        scroll_to(&mut rt, y);
        y += 7.0;
    }
    settle(&mut rt);
    let pill = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .find(|e| {
            e.key.as_deref().is_some_and(|k| k.starts_with("jump-day-")) && e.rect[1] < top + 40.0
        })
        .expect("the stuck chip")
        .rect;
    let bar = info(&rt, &format!("actions-{ts}"))
        .expect("the toolbar")
        .rect;
    assert!(!overlaps(bar, pill), "{bar:?} over {pill:?}");
}

/// Where a stuck pill starts below what of the list is in sight.
const PILL_BELOW_TOP: f32 = 5.25;

/// The stuck or pushed chips at the top of the list: every day pill on screen there.
fn top_pills(rt: &Runtime<State>, top: f32) -> Vec<[f32; 4]> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter(|e| {
            e.key
                .as_deref()
                .is_some_and(|k| k.starts_with("jump-day-") || k.starts_with("pill-thread-day-"))
                && e.rect[1] < top + 100.0
        })
        .map(|e| e.rect)
        .collect()
}

/// Scrolls until `visible` points of the row of `ts` show below the list's top.
fn leave_in_sight(rt: &mut Runtime<State>, ts: &str, top: f32, visible: f32) {
    for _ in 0..6 {
        let row = rect_of(rt, ts).expect("the row");
        let by = row[1] + row[3] - (top + visible);
        if by.abs() < 0.5 {
            return;
        }
        let y = rt.scroll_offset_f64(LIST).expect("a list").1 as f32;
        scroll_to(rt, y + by);
        settle(rt);
    }
    panic!("{ts} never at {visible}: {:?}", rect_of(rt, ts));
}

/// Moves the pointer in small steps, a frame each.
fn travel(rt: &mut Runtime<State>, from: (f32, f32), to: (f32, f32)) {
    for i in 1..=16 {
        let t = i as f32 / 16.0;
        rt.pointer_move(from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t);
        step(rt, 1.0 / 60.0);
    }
}

/// From a fully visible row to one a few points in sight, mid day and last of its day: no chip
/// lies over a button, and the pointer gets from the row to the first button.
#[test]
fn a_row_scrolling_out_keeps_its_toolbar_clear_and_within_reach() {
    for layout in [MessageLayout::Clean, MessageLayout::Compact] {
        for size in [MIN_WINDOW, (1200.0, 800.0)] {
            let mut rt = under_chip_runtime(size);
            if layout == MessageLayout::Compact {
                pick(&mut rt, layout);
            }
            let rows = rt.state.view_state().messages.clone();
            // A row followed by another of its day, and the last of a day.
            let ends_day = |i: usize| rows.get(i + 1).is_some_and(|m| m.day.is_some());
            // Far enough from the end to scroll to the top of a tall window.
            let last = rows.len() - 20;
            let mid = (1..last).rev().find(|&i| !ends_day(i) && !ends_day(i + 1));
            let end = (1..last).rev().find(|&i| ends_day(i));
            for i in [
                mid.expect("a row mid day"),
                end.expect("a last row of a day"),
            ] {
                let ts = rows[i].ts.clone();
                rt.update(|_, tx| tx.scroll_into_view(ts.clone()));
                settle(&mut rt);
                // What covers the list's top (the unread bar) pushes the stuck chip down: rows
                // scroll out under its place.
                let list = rect_of(&rt, LIST).expect("the list")[1];
                let stuck = top_pills(&rt, list)
                    .iter()
                    .fold(f32::MAX, |y, p| y.min(p[1]));
                let top = stuck - PILL_BELOW_TOP;
                let height = rect_of(&rt, &ts).expect("the row")[3];
                for visible in [height + 80.0, height, 36.0, 24.0, 14.0, 6.0] {
                    let at = format!("{layout:?} {size:?} {ts} {visible} of {height}");
                    leave_in_sight(&mut rt, &ts, top, visible);
                    pointer_away(&mut rt);
                    settle(&mut rt);
                    let row = rect_of(&rt, &ts).expect("the row");
                    let pills = top_pills(&rt, top);
                    // A point of the row in sight that no pill covers, from the right.
                    let y = row[1] + row[3] - 2.0;
                    let mut x = row[0] + row[2] - 20.0;
                    while pills.iter().any(|p| overlaps([x, y, 1.0, 1.0], *p)) {
                        x -= 10.0;
                    }
                    rt.pointer_move(x, y);
                    settle(&mut rt);
                    let bar = info(&rt, &format!("actions-{ts}"));
                    let bar = bar.unwrap_or_else(|| panic!("{at}: no toolbar")).rect;
                    for p in &pills {
                        assert!(!overlaps(bar, *p), "{at}: {bar:?} under {p:?}");
                    }
                    let first = info(&rt, &format!("actions-{ts}"))
                        .map(|_| rt.elements())
                        .into_iter()
                        .flatten()
                        .filter(|e| !e.exiting)
                        .find(|e| {
                            e.key
                                .as_deref()
                                .is_some_and(|k| k.starts_with(&format!("quick-{ts}-")))
                        })
                        .expect("a quick reaction")
                        .rect;
                    let to = (first[0] + first[2] / 2.0, first[1] + first[3] / 2.0);
                    // In a wide pane of the clean layout no row reports where it is, so the
                    // toolbar of the top row keeps its place, part of it out of sight.
                    let wide = size != MIN_WINDOW;
                    if layout == MessageLayout::Clean && wide && first[1] < top {
                        continue;
                    }
                    // Down beside the pill and over to the button, as a hand does.
                    travel(&mut rt, (x, y), (x, to.1));
                    travel(&mut rt, (x, to.1), to);
                    settle(&mut rt);
                    let button = first_key(&rt, &ts);
                    assert!(takes_the_pointer(&rt, to, &button), "{at}: lost on the way");
                }
            }
        }
    }
}

/// A row without a toolbar (not yet sent) has no strip for the pointer to reach one.
#[test]
fn a_row_without_a_toolbar_has_no_strip_under_it() {
    let mut rt = under_chip_runtime(MIN_WINDOW);
    let rows = rt.state.view_state().messages.clone();
    let i = (1..rows.len() - 20)
        .rev()
        .find(|&i| rows[i + 1].day.is_none());
    let i = i.expect("a row mid day");
    let ts = rows[i].ts.clone();
    rt.update(|_, tx| tx.scroll_into_view(ts.clone()));
    settle(&mut rt);
    let list = rect_of(&rt, LIST).expect("the list")[1];
    let stuck = top_pills(&rt, list)
        .iter()
        .fold(f32::MAX, |y, p| y.min(p[1]));
    leave_in_sight(&mut rt, &ts, stuck - PILL_BELOW_TOP, 14.0);
    let row = rect_of(&rt, &ts).expect("the row");
    let at = (row[0] + 4.0, row[1] + row[3] - 2.0);
    let strip = format!("bridge-{ts}");
    rt.pointer_move(at.0, at.1);
    settle(&mut rt);
    assert!(has_key(&rt, &strip), "no strip under a sent row");
    pointer_away(&mut rt);
    settle(&mut rt);
    rt.state.edit_view(|v| {
        Arc::make_mut(&mut v.messages[i]).send_state = SendState::Pending;
    });
    rt.invalidate();
    settle(&mut rt);
    rt.pointer_move(at.0, at.1);
    settle(&mut rt);
    assert!(!has_key(&rt, &strip), "a strip without a toolbar");
}

/// Whether the pointer at `at` is on the element keyed `key`. A stuck chip's row lies over it
/// there, but only the pill takes the pointer, which the rects are checked for.
fn takes_the_pointer(rt: &Runtime<State>, at: (f32, f32), key: &str) -> bool {
    let host = info(rt, key).expect("the button").path;
    let mut under = rt
        .elements_at(at.0, at.1)
        .into_iter()
        .filter(|p| p.key.as_deref() != Some("chrome-border") && !p.path.contains("/day-"));
    under.next().is_some_and(|p| p.path.starts_with(&host))
}

/// The key of the first button of the toolbar of `ts`.
fn first_key(rt: &Runtime<State>, ts: &str) -> String {
    let prefix = format!("quick-{ts}-");
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.key)
        .find(|k| k.starts_with(&prefix))
        .expect("a quick reaction")
}

/// Where the chip is not across the toolbar, the toolbar stays where it always is.
#[test]
fn a_wide_pane_keeps_the_toolbar_up_beside_the_chip() {
    let mut rt = under_chip_runtime((1200.0, 800.0));
    let (ts, pill, bar) = hover_under_the_chip(&mut rt);
    assert!(pill[0] + pill[2] <= bar[0], "{pill:?} {bar:?}");
    let row = rect_of(&rt, &ts).expect("the row");
    assert!(bar[1] < row[1], "the toolbar dropped: {bar:?} {row:?}");
}

#[test]
fn a_short_day_from_its_own_line_shows_only_the_inline_chip() {
    let mut rt = opened();
    // At the very top of the history the first day's chip sits in its place, once.
    scroll_to(&mut rt, 0.0);
    let list = rect_of(&rt, LIST).expect("the list");
    let cs = chips(&rt);
    assert!(!cs.is_empty());
    let first = &cs[0];
    // Not displaced: the same place as laid out, at the top of the list.
    assert!(first.rect[1] >= list[1] - 0.5, "{:?}", first.rect);
    assert_eq!(cs.iter().filter(|c| c.key == first.key).count(), 1);
}

/// With the pointer on a message near the composer, its toolbar (which reaches up past the
/// row) never takes the composer's top edge: the composer is the topmost element there.
#[test]
fn the_toolbar_never_covers_the_composer() {
    for size in [MIN_WINDOW, (900.0, 700.0)] {
        let mut rt = Runtime::new(demo_state(), ui::view, size, Env::new(true, 1.0));
        rt.frame(0.0);
        rt.frame(1.0 / 60.0);
        rt.state.open_channel("CDEMOFIRE");
        wait(&mut rt, "messages", |s| {
            s.view_state().selected.as_deref() == Some("CDEMOFIRE")
                && s.view_state().messages.len() > 20
        });
        settle(&mut rt);
        let mut checked = 0;
        // Within a view height of the end: further up the latest pill lifts the toolbar.
        let [x, y, w, h] = rect_of(&rt, LIST).expect("the list");
        for _ in 0..36 {
            rt.wheel(x + w / 2.0, y + h / 2.0, 7.0);
            settle(&mut rt);
            let composer = rect_of(&rt, "composer").expect("the composer");
            // A row whose top is within the toolbar's reach above the composer.
            let Some((ts, row)) = message_rows(&rt)
                .into_iter()
                .find(|(_, r)| r[1] < composer[1] && r[1] > composer[1] - 22.0)
            else {
                continue;
            };
            rt.pointer_move(row[0] + row[2] / 2.0, row[1] + 4.0);
            settle(&mut rt);
            let Some(bar) = rect_of(&rt, &format!("actions-{ts}")) else {
                continue;
            };
            for (x, y) in overlap_points(bar, composer) {
                assert!(
                    topmost_in(&rt, x, y, "composer"),
                    "{size:?}: toolbar of {ts} over the composer at ({x}, {y})"
                );
                checked += 1;
            }
        }
        assert!(checked > 0, "{size:?}: no toolbar met the composer");
    }
}
