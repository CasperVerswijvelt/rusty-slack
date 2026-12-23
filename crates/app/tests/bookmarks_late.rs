//! A channel's bookmarks can land after its messages: the bar takes its room from the top of the
//! list and the rows stay where they are on screen. Its own test binary: the demo latency is
//! process wide.

mod support;
use rune::{Env, Runtime, Tx};
use rusty_slack::ui::{self, State};
use std::time::{Duration, Instant};
use support::{demo_runtime, demo_state, hover, info, message_rows, settle, step};

const LIST: &str = "message-list";

fn wake(rt: &mut Runtime<State>) {
    std::thread::sleep(Duration::from_millis(10));
    rt.update(|s, tx: &mut Tx| s.wake_refresh(tx, false));
}

/// #general with its messages drawn and still, its bookmarks not yet landed.
fn open_general(scrolled: bool) -> Runtime<State> {
    open_in(demo_runtime(), scrolled)
}

fn open_in(mut rt: Runtime<State>, scrolled: bool) -> Runtime<State> {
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
    rt.click("CDEMOFIRE");
    // Longer than the demo takes to answer.
    let until = Instant::now() + Duration::from_millis(3500);
    while Instant::now() < until {
        wake(&mut rt);
    }
    settle(&mut rt);
    assert_eq!(rt.state.view_state().selected.as_deref(), Some("CDEMOFIRE"));
    assert!(rt.state.view_state().bookmarks.is_empty());
    assert!(info(&rt, "bookmarks-bar").is_none());
    assert_eq!(info(&rt, LIST).unwrap().rect[1], top);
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
    slack_core::set_demo_latency(Duration::from_millis(3000));
    late_bar_keeps_the_rows(false);
    late_bar_keeps_the_rows(true);
    late_bar_under_a_covering_thread_keeps_the_rows();
    no_bookmarks_leaves_no_gap();
}
