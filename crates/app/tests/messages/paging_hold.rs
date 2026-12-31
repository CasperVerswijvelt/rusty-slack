//! An older page landing over what is being read leaves it where it is, in every frame.

use crate::support;
use std::time::Duration;
use support::*;

const CHANNEL: &str = "CDEMODSN";

/// The bottom edge of every message row in the list's view: what is read in a row stays by its
/// bottom, as the first one may lose its author header when older messages join it.
fn bottoms(rt: &rune::Runtime<rusty_slack::ui::State>) -> Vec<(String, f32)> {
    let list = info(rt, "message-list").expect("the list").rect;
    message_rows(rt)
        .into_iter()
        .filter(|(_, r)| r[1] + r[3] > list[1] && r[1] < list[1] + list[3])
        .map(|(ts, r)| (ts, r[1] + r[3]))
        .collect()
}

#[test]
fn an_older_page_lands_without_moving_what_is_read() {
    let mut rt = launch(demo_state(), true);
    wait_synced(&mut rt);
    rt.click(CHANNEL);
    wait(&mut rt, "the channel", |s| {
        let v = s.view_state();
        v.selected.as_deref() == Some(CHANNEL) && v.messages.len() >= 100
    });
    // The first page to land joins a day, the second also takes a header off the old first row.
    for page in 0..2 {
        let loaded = rt.state.view_state().messages.len();
        // Up to the top, which asks for the page. Nothing wakes the view until below.
        for _ in 0..110 {
            rt.wheel(700.0, 300.0, 700.0);
            step(&mut rt, 1.0 / 60.0);
        }
        let held = bottoms(&rt);
        assert!(!held.is_empty());
        rt.state.settle_cores(Duration::from_secs(30));
        rt.update(|s, tx| s.wake_refresh(tx, false));
        assert!(
            rt.state.view_state().messages.len() > loaded,
            "no page {page}"
        );
        for frame in 0..30 {
            step(&mut rt, 1.0 / 60.0);
            let now = bottoms(&rt);
            for (ts, y) in &held {
                let at = now.iter().find(|(t, _)| t == ts).map(|(_, y)| *y);
                assert!(
                    at.is_some_and(|at| (at - y).abs() <= 1.0),
                    "page {page} frame {frame}: {ts} from {y} to {at:?}"
                );
            }
        }
    }
}
