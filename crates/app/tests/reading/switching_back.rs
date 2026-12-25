//! Going back to a channel that was open before is instant: no row moves after its first drawn
//! frame, though the two channels differ in what stands above (the bookmarks bar) and below (the
//! height of a draft) their lists.

use crate::support;
use rune::{Key, Mods, Runtime, Tx};
use rusty_slack::ui::State;
use std::collections::HashMap;
use std::time::{Duration, Instant};
use support::folds::answered;
use support::{demo_runtime, info, message_rows, press, settle, step, type_text};

const LIST: &str = "message-list";
/// A channel of the demo and how many bookmarks it has.
const GENERAL: (&str, usize) = ("CDEMOGEN", 4);
const FIREHOSE: (&str, usize) = ("CDEMOFIRE", 0);
/// Both channels have more messages than one page of history, which core loads.
const PAGE: usize = 100;

fn wake(rt: &mut Runtime<State>) {
    rt.update(|s, tx: &mut Tx| s.wake_refresh(tx, false));
}

/// Opens a channel and waits for its bookmarks and its page of messages.
fn open(rt: &mut Runtime<State>, (id, bookmarks): (&str, usize)) {
    rt.click(id);
    answered(rt, id, |s| {
        let v = s.view_state();
        v.selected.as_deref() == Some(id)
            && v.bookmarks.len() == bookmarks
            && v.messages.len() >= PAGE
    });
    rt.settle_all();
    settle(rt);
}

/// Opens `id`, open before, a frame at a time: every row stays where it was first drawn.
fn switch_back(rt: &mut Runtime<State>, (id, _): (&str, usize)) {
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
    open(&mut rt, FIREHOSE);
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
