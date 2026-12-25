//! Clips: the position while a video starts, waits undrawn or is scrolled away, and the wakes
//! that move it. Headless, with a fake player in place of the platform's.

use crate::clip_rig;
use crate::support;
use clip_rig::*;
use rune::{PlayerState, Runtime};
use rusty_slack::ui::{ClipPhase, Pane, State};
use std::time::Duration;
use support::{info, settle};

/// Whether a wake of the position's pace is armed.
fn ticking(rt: &Runtime<State>) -> bool {
    rt.next_wake()
        .is_some_and(|d| d <= Duration::from_millis(100))
}

#[test]
fn no_wake_is_armed_when_paused_or_ended() {
    let (mut rt, players) = rig();
    settle(&mut rt);
    assert!(!ticking(&rt));
    let video = play(&mut rt, VIDEO);
    assert!(ticking(&rt));
    rt.state.pause_clip();
    settle(&mut rt);
    assert!(!ticking(&rt), "paused");
    rt.state.toggle_clip(Pane::Channel, &video);
    settle(&mut rt);
    assert!(!ticking(&rt), "not moving yet");
    moves(&mut rt, &players, 0);
    assert!(ticking(&rt));
    player(&players, 0).borrow_mut().state = PlayerState::Ended;
    settle(&mut rt);
    assert!(!ticking(&rt), "ended");
}

#[test]
fn an_undrawn_video_ends_at_its_duration() {
    let (mut rt, players) = rig();
    let video = play(&mut rt, VIDEO);
    // Started, then scrolled away: the fake's time stands still, as such a video's does.
    run(&mut rt, 1.0);
    rt.state.next_clip_speed(Pane::Channel, &video);
    rt.state.next_clip_speed(Pane::Channel, &video);
    let at = view(&rt, Pane::Channel, &video).position;
    run(&mut rt, 2.0);
    let moved = view(&rt, Pane::Channel, &video).position - at;
    assert!((moved - 4.0).abs() < 0.3, "double speed: {moved}");
    run(&mut rt, 4.0);
    let ended = view(&rt, Pane::Channel, &video);
    assert_eq!((ended.phase, ended.position), (ClipPhase::Idle, 0.0));
    assert_eq!(ended.speed, 2.0);
    assert_stopped(&rt, &players, &video);
}

/// Rune makes a video's player only for an element that draws it: one scrolled away when its
/// file lands waits there, and plays once it is back.
#[test]
fn a_video_loaded_undrawn_waits_and_plays_when_drawn() {
    let (mut rt, players) = rig();
    UNDRAWN.set(true);
    let video = key(&rt, Pane::Channel, VIDEO);
    rt.state.seek_clip(Pane::Channel, &video, 4.0);
    play(&mut rt, VIDEO);
    // Longer than the clip.
    run(&mut rt, 15.0);
    let waiting = view(&rt, Pane::Channel, &video);
    assert_eq!((waiting.phase, waiting.position), (ClipPhase::Playing, 4.0));
    assert!(!player(&players, 0).borrow().dropped);
    assert!(!ticking(&rt), "nothing to redraw");
    // Drawn: the player loaded and says so, but its time stands still while it starts.
    player(&players, 0).borrow_mut().state = PlayerState::Playing;
    redraw(&mut rt);
    run(&mut rt, 2.0);
    assert_eq!(view(&rt, Pane::Channel, &video).position, 4.0);
    assert!(!ticking(&rt), "not started");
    moves(&mut rt, &players, 0);
    assert!(ticking(&rt));
    run(&mut rt, 1.0);
    let at = view(&rt, Pane::Channel, &video).position;
    assert!(at > 4.5, "{at}");
}

/// The player holds its time after a seek, for up to seconds.
#[test]
fn a_video_seeked_near_its_end_is_not_ended_before_it_moves() {
    let (mut rt, players) = rig();
    let pane = Pane::Channel;
    let video = play(&mut rt, VIDEO);
    for to in [9.8, 10.0] {
        rt.state.seek_clip(pane, &video, to);
        run(&mut rt, 3.0);
        let waiting = view(&rt, pane, &video);
        assert_eq!((waiting.phase, waiting.position), (ClipPhase::Playing, to));
        assert!(!player(&players, 0).borrow().dropped);
        assert!(!ticking(&rt), "nothing to redraw");
    }
    // Landing on a frame just before the target is not a start either.
    player(&players, 0).borrow_mut().time = 9.97;
    redraw(&mut rt);
    run(&mut rt, 1.0);
    assert_eq!(view(&rt, pane, &video).position, 9.97);
    assert!(!ticking(&rt));
    // A real end still ends it.
    player(&players, 0).borrow_mut().state = PlayerState::Ended;
    settle(&mut rt);
    assert_eq!(view(&rt, pane, &video).phase, ClipPhase::Idle);
}

/// A drawn video's player takes a moment to start.
#[test]
fn the_position_waits_while_the_player_starts() {
    let (mut rt, players) = rig();
    UNDRAWN.set(true);
    let video = play(&mut rt, VIDEO);
    run(&mut rt, 1.0);
    assert_eq!(view(&rt, Pane::Channel, &video).position, 0.0);
    // A time that moved is a start too.
    player(&players, 0).borrow_mut().time = 0.5;
    rt.invalidate();
    rt.frame(1.0 / 60.0);
    assert_eq!(view(&rt, Pane::Channel, &video).position, 0.5);
    run(&mut rt, 1.0);
    let at = view(&rt, Pane::Channel, &video).position;
    assert!(at > 1.0, "{at}");
}

/// The platform's player on the demo's video, headless: it opens only for an element that
/// draws it.
#[cfg(target_os = "macos")]
#[test]
fn a_real_video_waits_until_it_is_drawn() {
    let state = State::demo(None, false, chrono_tz::Tz::UTC, None);
    let mut rt = start(state, (1200.0, 500.0));
    let video = key(&rt, Pane::Channel, VIDEO);
    let r = rect(&rt, &format!("preview-{VIDEO}"));
    assert!(r[1] + r[3] < 0.0, "out of sight: {r:?}");
    rt.state.toggle_clip(Pane::Channel, &video);
    support::wait(&mut rt, "the clip", |s| {
        s.clip_view(Pane::Channel, &video).phase == ClipPhase::Playing
    });
    run(&mut rt, 12.0);
    let waiting = view(&rt, Pane::Channel, &video);
    assert_eq!((waiting.phase, waiting.position), (ClipPhase::Playing, 0.0));
    rt.set_viewport((1200.0, 1800.0), 1.0);
    run(&mut rt, 2.0);
    let at = view(&rt, Pane::Channel, &video).position;
    assert!(at > 0.5, "{at}");
}

/// A drawn video's time moves at every displayed frame.
#[test]
fn the_position_is_redrawn_once_a_tick() {
    let (mut rt, players) = tall();
    play(&mut rt, VIDEO);
    run(&mut rt, 0.5);
    let bar = format!(
        "{}/",
        info(&rt, &format!("clip-seek-{VIDEO}")).unwrap().path
    );
    let drawn = |rt: &Runtime<State>| -> Vec<[f32; 4]> {
        let all = rt.elements().into_iter();
        all.filter(|e| e.path.starts_with(&bar))
            .map(|e| e.rect)
            .collect()
    };
    let (mut last, mut redraws) = (drawn(&rt), 0);
    for _ in 0..60 {
        player(&players, 0).borrow_mut().time += 1.0 / 60.0;
        support::step(&mut rt, 1.0 / 60.0);
        let now = drawn(&rt);
        redraws += usize::from(now != last);
        last = now;
    }
    assert!((5..=11).contains(&redraws), "{redraws}");
}

#[test]
fn a_video_drawn_again_shows_the_players_position() {
    let (mut rt, players) = rig();
    let video = play(&mut rt, VIDEO);
    run(&mut rt, 3.0);
    player(&players, 0).borrow_mut().time = 1.5;
    assert_eq!(view(&rt, Pane::Channel, &video).position, 1.5);
    run(&mut rt, 0.2);
    let at = view(&rt, Pane::Channel, &video).position;
    assert!((1.5..2.0).contains(&at), "{at}");
}
