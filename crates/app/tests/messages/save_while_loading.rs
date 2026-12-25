//! A message saved while its channel still loads: when the save and the bookmarks bar land in one
//! commit, the list stays at its bottom. The demo latency is process wide: nextest gives each test its own process.

use crate::support;
use rune::{Runtime, Tx};
use rusty_slack::ui::State;
use std::time::{Duration, Instant};
use support::{demo_runtime, hover, info, settle, step};

const LIST: &str = "message-list";
// The first frames after the channel shows take real time: on a busy machine the bar must not
// land during them.
const LATENCY: Duration = Duration::from_secs(5);

fn wake(rt: &mut Runtime<State>) {
    std::thread::sleep(Duration::from_millis(10));
    rt.update(|s, tx: &mut Tx| s.wake_refresh(tx, false));
}

/// How far the list is from its end.
fn from_end(rt: &Runtime<State>) -> f64 {
    rt.scroll_max_f64(LIST).unwrap().1 - rt.scroll_offset_f64(LIST).unwrap().1
}

#[test]
fn a_save_that_lands_with_the_late_bar_leaves_the_list_at_its_bottom() {
    slack_core::set_demo_latency(LATENCY);
    let mut rt = demo_runtime();
    rt.click("CDEMOGEN");
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        assert!(Instant::now() < deadline, "the channel never showed");
        wake(&mut rt);
        let v = rt.state.view_state();
        if v.selected.as_deref() == Some("CDEMOGEN") && v.last_own_ts.is_some() {
            break;
        }
    }
    settle(&mut rt);
    let v = rt.state.view_state();
    assert!(v.bookmarks.is_empty(), "the bar landed too early");
    let other = v.messages.iter().rev().nth(1).unwrap().ts.clone();
    hover(&mut rt, &other);
    let r = info(&rt, &format!("save-{other}")).unwrap().rect;
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
    // The UI wakes once, with the save and the bar both answered.
    std::thread::sleep(LATENCY * 2);
    wake(&mut rt);
    let v = rt.state.view_state();
    assert!(!v.bookmarks.is_empty(), "the bar never landed");
    assert!(v.messages.iter().any(|m| m.ts == other && m.saved));
    let frames: Vec<f64> = (0..30)
        .map(|_| {
            step(&mut rt, 1.0 / 60.0);
            from_end(&rt)
        })
        .collect();
    assert!(
        frames.iter().all(|d| d.abs() < 0.5),
        "the list leaves its end: {frames:?}"
    );
}
