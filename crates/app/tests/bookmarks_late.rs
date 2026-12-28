//! A channel's bookmarks can land after its messages, or all be removed: the bar takes its room
//! from (or gives it back to) the top of the list and the rows stay where they are on screen. Its
//! own test binary: the demo hold is process wide.

mod support;
use rune::{Env, ImageCache, Runtime, Tx};
use rusty_slack::ui::{self, State};
use slack_core::{BookmarkKind, BookmarkRow, Command};
use std::sync::Arc;
use std::time::{Duration, Instant};
use support::{demo_runtime, demo_state, hover, info, message_rows, settle, step};

const LIST: &str = "message-list";

fn wake(rt: &mut Runtime<State>) {
    std::thread::sleep(Duration::from_millis(10));
    rt.update(|s, tx: &mut Tx| s.wake_refresh(tx, false));
}

/// Lets the held bookmarks land.
fn release() {
    slack_core::set_demo_hold(false);
}

/// #general with its messages drawn and still, its bookmarks held back.
fn open_general(scrolled: bool) -> Runtime<State> {
    open_in(demo_runtime(), scrolled)
}

fn open_in(mut rt: Runtime<State>, scrolled: bool) -> Runtime<State> {
    slack_core::set_demo_hold(true);
    rt.click("CDEMOGEN");
    let mut quiet = 0;
    let mut last = (0, String::new());
    let deadline = Instant::now() + Duration::from_secs(20);
    while quiet < 8 {
        assert!(Instant::now() < deadline, "the channel never loaded");
        wake(&mut rt);
        let v = rt.state.view_state();
        let now = (
            v.messages.len(),
            v.messages.first().map(|r| r.ts.clone()).unwrap_or_default(),
        );
        let open = v.selected.as_deref() == Some("CDEMOGEN") && now.0 > 0;
        quiet = if open && now == last { quiet + 1 } else { 0 };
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
    assert!(
        rt.state.view_state().bookmarks.is_empty(),
        "the bookmarks landed too early for this test"
    );
    rt
}

/// The rows wholly inside the list, as (ts, y).
fn rows(rt: &Runtime<State>, from_y: f32) -> Vec<(String, f32)> {
    let l = info(rt, LIST).unwrap().rect;
    message_rows(rt)
        .into_iter()
        .filter(|(_, r)| r[1] >= from_y && r[1] + r[3] <= l[1] + l[3])
        .map(|(ts, r)| (ts, r[1]))
        .collect()
}

fn late_bar_keeps_the_rows(scrolled: bool) {
    let mut rt = open_general(scrolled);
    let list = info(&rt, LIST).unwrap().rect;
    // Rows under where the bar will be are covered by it.
    let before = rows(&rt, list[1] + 44.0);
    assert!(before.len() > 2);
    release();
    let deadline = Instant::now() + Duration::from_secs(20);
    while rt.state.view_state().bookmarks.is_empty() {
        assert!(Instant::now() < deadline, "the bookmarks never landed");
        wake(&mut rt);
    }
    let check = |rt: &Runtime<State>, when: &str| {
        for (ts, y) in &before {
            let now = info(rt, ts).map(|e| e.rect[1]);
            assert!(
                now.is_some_and(|n| (n - y).abs() < 0.5),
                "{when}: row {ts} was at {y}, now at {now:?}"
            );
        }
    };
    for i in 0..30 {
        step(&mut rt, 1.0 / 60.0);
        check(&rt, &format!("frame {i}"));
    }
    let after = info(&rt, LIST).unwrap().rect;
    println!(
        "scrolled={scrolled} list {} to {}, row {} stays at {}",
        list[1], after[1], before[0].0, before[0].1
    );
    assert!(
        (after[1] - list[1] - 44.0).abs() < 0.5,
        "the bar takes its height from the list's top"
    );
}

/// A window too narrow for both panes: the thread covers the channel while the bar lands.
fn late_bar_under_a_covering_thread_keeps_the_rows() {
    let mut rt = Runtime::new(demo_state(), ui::view, (700.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let mut rt = open_in(rt, false);
    let list = info(&rt, LIST).unwrap().rect;
    let before = rows(&rt, list[1] + 44.0);
    let (ts, _) = before.last().unwrap().clone();
    hover(&mut rt, &ts);
    press(&mut rt, &format!("reply-{ts}"));
    // The bar has to land while the thread covers the channel.
    wake_until(&mut rt, "the thread opens", |rt| {
        rt.state.view_state().thread.is_some()
    });
    release();
    let deadline = Instant::now() + Duration::from_secs(20);
    while rt.state.view_state().bookmarks.is_empty() {
        assert!(Instant::now() < deadline, "the bookmarks never landed");
        wake(&mut rt);
    }
    assert!(rt.state.view_state().thread.is_some());
    settle(&mut rt);
    press(&mut rt, "thread-close");
    while rt.state.view_state().thread.is_some() {
        assert!(Instant::now() < deadline, "the thread never closed");
        wake(&mut rt);
    }
    settle(&mut rt);
    for (ts, y) in &before {
        let now = info(&rt, ts).map(|e| e.rect[1]);
        assert!(
            now.is_some_and(|n| (n - y).abs() < 0.5),
            "under a thread: row {ts} was at {y}, now at {now:?}"
        );
    }
}

/// A channel that turns out to have none keeps no room for a bar.
fn no_bookmarks_leaves_no_gap() {
    let mut rt = open_general(false);
    let top = info(&rt, LIST).unwrap().rect[1];
    // `shell_settled` waits for the pictures too, which need somewhere to decode.
    rt.state.set_image_cache(ImageCache::new(Arc::new(|| {})));
    rt.click("CDEMOFIRE");
    release();
    // Every load of the open has ended and is in the view, the bookmarks among them.
    wake_until(&mut rt, "#fire and its loads", |rt| {
        rt.state.view_state().selected.as_deref() == Some("CDEMOFIRE") && rt.state.shell_settled()
    });
    settle(&mut rt);
    assert_eq!(rt.state.view_state().selected.as_deref(), Some("CDEMOFIRE"));
    assert!(rt.state.view_state().bookmarks.is_empty());
    assert!(info(&rt, "bookmarks-bar").is_none());
    assert_eq!(info(&rt, LIST).unwrap().rect[1], top);
}

/// #general with a bar `Core` does not have (its own has not landed), so the next wake-up takes
/// it away, then `from_end` points above the newest message.
fn with_bar(from_end: f64) -> Runtime<State> {
    let mut rt = open_general(false);
    rt.state.edit_view(|v| {
        v.bookmarks = Arc::new(vec![bookmark()]);
    });
    rt.invalidate();
    rt.settle_all();
    settle(&mut rt);
    if from_end > 0.0 {
        let to = rt.scroll_max_f64(LIST).unwrap().1 - from_end;
        rt.update(|_, tx| tx.scroll_to_instant(LIST, 0.0, to as f32));
        rt.settle_all();
        settle(&mut rt);
    }
    rt
}

fn wake_until(rt: &mut Runtime<State>, what: &str, done: impl Fn(&Runtime<State>) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !done(rt) {
        assert!(Instant::now() < deadline, "never: {what}");
        wake(rt);
    }
}

fn scrolled_away(rt: &Runtime<State>) -> usize {
    let away = |c: &&Command| matches!(c, Command::ScrolledAway { .. });
    rt.state.sent_reads().iter().filter(away).count()
}

/// The last bookmark gone (someone else removed it), `from_end` points above the newest message.
fn a_removed_bar_keeps_the_rows(from_end: f64) {
    let mut rt = with_bar(from_end);
    let list = info(&rt, LIST).unwrap().rect;
    let before = rows(&rt, list[1]);
    assert!(before.len() > 2);
    let away = scrolled_away(&rt);
    wake(&mut rt);
    assert!(rt.state.view_state().bookmarks.is_empty());
    for i in 0..30 {
        step(&mut rt, 1.0 / 60.0);
        for (ts, y) in &before {
            let now = info(&rt, ts).map(|e| e.rect[1]);
            assert!(
                now.is_some_and(|n| (n - y).abs() < 0.5),
                "{from_end} from the end, frame {i}: row {ts} was at {y}, now at {now:?}"
            );
        }
    }
    let after = info(&rt, LIST).unwrap().rect;
    println!(
        "removed, {from_end} from the end: list {} to {}, row {} stays at {}",
        list[1], after[1], before[0].0, before[0].1
    );
    assert!((list[1] - after[1] - 44.0).abs() < 0.5);
    assert_eq!(scrolled_away(&rt), away, "{from_end} from the end");
    if from_end == 0.0 {
        the_next_message_is_followed(&mut rt);
    }
}

fn the_next_message_is_followed(rt: &mut Runtime<State>) {
    let newest = |rt: &Runtime<State>| rt.state.view_state().messages.last().unwrap().ts.clone();
    let old = newest(rt);
    // The demo's rhythm: one step in five is a message in the open channel.
    for _ in 0..10 {
        rt.state.demo_tick();
    }
    wake_until(rt, "a new message", |rt| newest(rt) != old);
    settle(rt);
    let (offset, max) = (
        rt.scroll_offset_f64(LIST).unwrap().1,
        rt.scroll_max_f64(LIST).unwrap().1,
    );
    assert!(max - offset < 1.0, "not followed: {offset} of {max}");
    assert!(info(rt, &newest(rt)).is_some());
}

/// The bar comes (`from_end` 600 with no bar) or goes in the wake-up that also adds or removes
/// the "Pinned" line of the first row in sight: the rows under it stay.
fn a_bar_and_a_pin_line_together_keep_the_rows(comes: bool, from_end: f64, pins: bool) {
    let mut rt = if comes {
        open_general(true)
    } else {
        with_bar(from_end)
    };
    // Rows above that mount for the first time would move the list by their estimates' error.
    let home = rt.scroll_offset_f64(LIST).unwrap().1;
    for back in [300.0, 600.0, 900.0, 600.0, 300.0, 0.0] {
        rt.update(|_, tx| tx.scroll_to_instant(LIST, 0.0, (home - back) as f32));
        rt.settle_all();
        settle(&mut rt);
    }
    let list = info(&rt, LIST).unwrap().rect;
    let mut v = rt.state.view_state().clone();
    let first = (v.messages.iter())
        .position(|m| info(&rt, m.key()).is_some_and(|i| i.rect[1] + i.rect[3] > list[1] + 1.0))
        .expect("a row in sight");
    let row = Arc::make_mut(&mut v.messages[first]);
    // The other way round first, with the bar as it is.
    row.pinned_by = (!pins).then(|| "Pinned".into());
    let before_bar = v.clone();
    rt.update(|s, tx: &mut Tx| s.wake_with(before_bar, tx));
    settle(&mut rt);
    let top = list[1] + if comes { 44.0 } else { 0.0 };
    let before: Vec<_> = (rows(&rt, top).into_iter())
        .filter(|(ts, _)| *ts > v.messages[first].ts)
        .collect();
    assert!(before.len() > 1);
    Arc::make_mut(&mut v.messages[first]).pinned_by = pins.then(|| "Pinned".into());
    v.bookmarks = Arc::new(if comes { vec![bookmark()] } else { Vec::new() });
    rt.update(|s, tx: &mut Tx| s.wake_with(v, tx));
    settle(&mut rt);
    let after = info(&rt, LIST).unwrap().rect;
    assert!((after[1] - list[1]).abs() > 40.0, "the bar came or went");
    for (ts, y) in &before {
        let now = info(&rt, ts).map(|e| e.rect[1]);
        assert!(
            now.is_some_and(|n| (n - y).abs() < 0.5),
            "comes={comes} pins={pins} {from_end}: row {ts} was at {y}, now at {now:?}"
        );
    }
}

fn bookmark() -> BookmarkRow {
    BookmarkRow {
        id: "B".into(),
        title: "Roadmap".into(),
        link: None,
        icon: None,
        kind: BookmarkKind::Other,
        children: Vec::new(),
        editable: false,
    }
}

/// A day jump landing in the same wake-up as the bar goes where it goes.
fn a_day_jump_with_a_late_bar_lands_on_its_day() {
    let mut rt = open_general(false);
    let chip = rt
        .elements()
        .into_iter()
        .filter_map(|e| e.key.clone())
        .find(|k| k.starts_with("jump-day-"))
        .expect("a day chip");
    press(&mut rt, &chip);
    settle(&mut rt);
    press(&mut rt, "day-jump-beginning");
    release();
    // Both answers are in before the UI wakes.
    std::thread::sleep(Duration::from_millis(3500));
    wake(&mut rt);
    assert!(!rt.state.view_state().bookmarks.is_empty());
    settle(&mut rt);
    let offset = rt.scroll_offset_f64(LIST).unwrap().1;
    println!("day jump with the bar: offset {offset}");
    assert!(offset.abs() < 0.5, "the beginning is at {offset}");
}

/// A press that does not settle first (a list scrolled away from its end would glide home).
fn press(rt: &mut Runtime<State>, key: &str) {
    let r = info(rt, key)
        .unwrap_or_else(|| panic!("{key} not shown"))
        .rect;
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
}

#[test]
fn a_late_bookmarks_bar_keeps_the_rows_in_place() {
    late_bar_keeps_the_rows(false);
    late_bar_keeps_the_rows(true);
    late_bar_under_a_covering_thread_keeps_the_rows();
    no_bookmarks_leaves_no_gap();
    for from_end in [0.0, 20.0, 600.0] {
        a_removed_bar_keeps_the_rows(from_end);
    }
    for pins in [true, false] {
        a_bar_and_a_pin_line_together_keep_the_rows(true, 600.0, pins);
        for from_end in [20.0, 600.0] {
            a_bar_and_a_pin_line_together_keep_the_rows(false, from_end, pins);
        }
    }
    a_day_jump_with_a_late_bar_lands_on_its_day();
}
