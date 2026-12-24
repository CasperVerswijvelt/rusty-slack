//! Going back to a channel that was open before is instant: no row moves after its first drawn
//! frame, though the two channels differ in what stands above (the bookmarks bar) and below (the
//! height of a draft) their lists.

mod support;
use rune::{Key, Mods, Runtime, Tx};
use rusty_slack::ui::State;
use std::collections::HashMap;
use std::time::{Duration, Instant};
use support::{demo_runtime, info, message_rows, press, settle, step, type_text};

const LIST: &str = "message-list";
/// Has bookmarks.
const GENERAL: &str = "CDEMOGEN";
/// Has none.
const FIREHOSE: &str = "CDEMOFIRE";

fn wake(rt: &mut Runtime<State>) {
    rt.update(|s, tx: &mut Tx| s.wake_refresh(tx, false));
}

/// Opens `id` and waits until its rows stop changing and moving.
fn open(rt: &mut Runtime<State>, id: &str) {
    rt.click(id);
    let deadline = Instant::now() + Duration::from_secs(20);
    let (mut quiet, mut last) = (0, (0, 0));
    while quiet < 8 {
        assert!(Instant::now() < deadline, "{id} never loaded");
        std::thread::sleep(Duration::from_millis(10));
        wake(rt);
        let v = rt.state.view_state();
        let now = (v.messages.len(), v.bookmarks.len());
        let open = v.selected.as_deref() == Some(id) && now.0 > 0;
        quiet = if open && now == last { quiet + 1 } else { 0 };
        last = now;
    }
    rt.settle_all();
    settle(rt);
}

/// Opens `id`, open before, a frame at a time: every row stays where it was first drawn.
fn switch_back(rt: &mut Runtime<State>, id: &str) {
    rt.click(id);
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut first = HashMap::new();
    let mut frames = 0;
    while frames < 30 {
        assert!(Instant::now() < deadline, "{id} never opened");
        wake(rt);
        step(rt, 1.0 / 60.0);
        if rt.state.view_state().selected.as_deref() != Some(id) {
            std::thread::sleep(Duration::from_millis(3));
            continue;
        }
        for (ts, r) in message_rows(rt) {
            let y = *first.entry(ts.clone()).or_insert(r[1]);
            assert!(
                (y - r[1]).abs() < 0.5,
                "{id}, frame {frames}: row {ts} moved from {y} to {}",
                r[1]
            );
        }
        frames += 1;
    }
    assert!(!first.is_empty(), "{id} drew no rows");
}

#[test]
fn going_back_to_a_channel_moves_no_row() {
    let mut rt = demo_runtime();
    open(&mut rt, GENERAL);
    assert!(!rt.state.view_state().bookmarks.is_empty());
    open(&mut rt, FIREHOSE);
    assert!(rt.state.view_state().bookmarks.is_empty());
    switch_back(&mut rt, GENERAL);
    settle(&mut rt);
    switch_back(&mut rt, FIREHOSE);

    // A draft of several lines in one of the two.
    open(&mut rt, FIREHOSE);
    let low = info(&rt, LIST).unwrap().rect[3];
    rt.click("composer");
    rt.settle_all();
    for _ in 0..3 {
        type_text(&mut rt, "line");
        press(&mut rt, Key::Enter, Mods::SHIFT);
    }
    settle(&mut rt);
    assert!(
        info(&rt, LIST).unwrap().rect[3] < low - 40.0,
        "a tall draft"
    );
    open(&mut rt, GENERAL);
    switch_back(&mut rt, FIREHOSE);
    settle(&mut rt);
    // Back to a list left scrolled up.
    open(&mut rt, GENERAL);
    let to = rt.scroll_max_f64(LIST).unwrap().1 - 600.0;
    rt.update(|_, tx| tx.scroll_to_instant(LIST, 0.0, to as f32));
    settle(&mut rt);
    open(&mut rt, FIREHOSE);
    switch_back(&mut rt, GENERAL);
}
