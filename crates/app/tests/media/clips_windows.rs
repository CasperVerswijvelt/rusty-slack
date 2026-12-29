//! A clip with a second window on the same state: the bar is its own window's, and the other
//! window's turns leave the clip alone.

use crate::clip_rig::*;
use crate::support;
use rune::CloseResponse;
use rusty_slack::ui::{ClipPhase, Pane};
use std::time::{Duration, Instant};
use support::windows::{self, in_window, is_open};
use support::{has_key, settle};

#[test]
fn a_clip_stays_with_the_window_it_was_started_in() {
    let mut rt = windows::launch();
    let players = fake_players(&mut rt.state);
    open(&mut rt, HELP_DESK);
    let second = windows::open(&mut rt, HELP_DESK);

    // Away in the first window: its bar is there, and only there.
    let video = play(&mut rt, VIDEO);
    let other = other_channel(&rt);
    open(&mut rt, &other);
    redraw(&mut rt);
    assert!(has_key(&rt, "clip-bar"));
    in_window(&mut rt, &second, |w| {
        redraw(w);
        assert!(!has_key(w, "clip-bar"));
    });
    settle(&mut rt);
    assert!(rt.state.clip_bar().is_some());
    assert_eq!(view(&rt, Pane::CHANNEL, &video).phase, ClipPhase::Playing);
    assert!(!player(&players, 0).borrow().dropped);

    // One started in the second takes its place, with no bar anywhere.
    in_window(&mut rt, &second, |w| {
        windows::click_above(w, &format!("clip-big-{VIDEO}"));
    });
    let since = Instant::now();
    while players.borrow().len() < 2 {
        assert!(since.elapsed() < Duration::from_secs(20), "no player");
        rt.state.refresh();
        settle(&mut rt);
        // Its own window makes it.
        in_window(&mut rt, &second, redraw);
    }
    assert!(player(&players, 0).borrow().dropped);
    redraw(&mut rt);
    assert!(rt.state.clip_bar().is_none());

    // The main window closes: it plays on. It goes with its own window.
    assert_eq!(rt.request_close(), CloseResponse::Close);
    settle(&mut rt);
    assert!(rt.state.is_window_closed() && is_open(&rt, &second));
    assert!(!player(&players, 1).borrow().dropped);
    assert!(rt.request_close_window(&second));
    settle(&mut rt);
    assert!(player(&players, 1).borrow().dropped);
}
