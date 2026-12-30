//! A clip with a second window on the same state: the clip and its bar are the window's it was
//! started in, and the other window's turns leave them alone.

use crate::clip_rig::*;
use crate::support;
use rune::CloseResponse;
use rusty_slack::ui::{ClipPhase, Pane};
use std::time::{Duration, Instant};
use support::windows::{self, in_window, is_open};
use support::{has_key, settle, wait};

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

    // One started in the second takes its place, and the first bar goes.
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

    // Out of sight in its own window: the bar is there, and leads back.
    in_window(&mut rt, &second, |w| {
        w.wheel(400.0, 300.0, -20_000.0);
        settle(w);
        assert!(has_key(w, "clip-bar"));
    });
    assert!(!has_key(&rt, "clip-bar") && !player(&players, 1).borrow().dropped);
    in_window(&mut rt, &second, |w| {
        w.update(|s, _| s.go_to_clip_message());
    });
    wait(&mut rt, "its message", |s| {
        s.view_state().extra[HELP_DESK].highlight.is_some()
    });
    in_window(&mut rt, &second, |w| {
        settle(w);
        assert!(!has_key(w, "clip-bar"));
    });

    // The main window closes: it plays on. It goes with its own window.
    assert_eq!(rt.request_close(), CloseResponse::Close);
    settle(&mut rt);
    assert!(rt.state.is_window_closed() && is_open(&rt, &second));
    assert!(!player(&players, 1).borrow().dropped);
    assert!(rt.request_close_window(&second));
    settle(&mut rt);
    assert!(player(&players, 1).borrow().dropped);
}
