//! The preview of a video clip: playing it, its poster and what becomes of both.

use super::clip_rig::{self, Players, player};
use super::video::{BIG, sign_out, within};
use super::*;
use rune::PlayerState;

const CANT: &str = "Can't play this here";

/// The demo's #help-desk, filming on a fake camera with fake players.
fn watching() -> (tempfile::TempDir, Runtime<State>, Players, PathBuf) {
    let (tmp, dir) = scratch();
    let (mut rt, players) = clip_rig::rig();
    set_recording(&mut rt.state, Box::new(FakeDevices::default()), &dir);
    ready(&mut rt);
    (tmp, rt, players, dir)
}

/// A video, stopped: its preview shows.
fn shoot(rt: &mut Runtime<State>) {
    click(rt, VIDEO);
    run(rt, 1.5, 0.05);
    click(rt, STOP);
}

fn name(rt: &Runtime<State>, key: &str) -> String {
    info(rt, key).unwrap().accessible_name.unwrap_or_default()
}

#[test]
fn the_video_preview_plays_and_pauses() {
    let (_tmp, mut rt, players, dir) = watching();
    shoot(&mut rt);
    // The poster: one player that never plays.
    assert_eq!(players.borrow().len(), 1);
    let poster = player(&players, 0);
    assert_eq!(poster.borrow().kind, slack_core::ClipKind::Video);
    assert_eq!(poster.borrow().path, files(&dir, "mov")[0]);
    assert!(has_key(&rt, BIN) && !has_key(&rt, SEEK) && !has_key(&rt, PLAY));
    assert!(within(&rt, BIG, PREVIEW) && within(&rt, BIN, PREVIEW));
    let [_, _, w, h] = info(&rt, PREVIEW).unwrap().rect;
    assert!((w / h - 16.0 / 9.0).abs() < 0.02, "{w} x {h}");
    click(&mut rt, BIG);
    assert_eq!(players.borrow().len(), 2);
    let playing = player(&players, 1);
    assert_eq!(playing.borrow().kind, slack_core::ClipKind::Video);
    assert_eq!(playing.borrow().calls, ["play"]);
    assert_eq!(name(&rt, PLAY), "Pause video clip");
    assert!(!has_key(&rt, BIG) && has_key(&rt, SEEK));
    assert!(within(&rt, BIN, PREVIEW));
    click(&mut rt, "record-sound");
    assert!(playing.borrow().muted);
    click(&mut rt, PLAY);
    assert_eq!(playing.borrow().calls.last().unwrap(), "pause");
    assert_eq!(name(&rt, PLAY), "Play video clip");
    // The end brings the big button back.
    click(&mut rt, PLAY);
    playing.borrow_mut().state = PlayerState::Ended;
    clip_rig::redraw(&mut rt);
    assert!(playing.borrow().dropped && !poster.borrow().dropped);
    assert!(has_key(&rt, BIG) && !has_key(&rt, SEEK));
    assert_eq!(players.borrow().len(), 2);
}

#[test]
fn removing_it_frees_the_player_and_deletes_both_files() {
    let (_tmp, mut rt, players, dir) = watching();
    shoot(&mut rt);
    click(&mut rt, BIG);
    click(&mut rt, BIN);
    for n in 0..2 {
        let made = player(&players, n);
        assert!(made.borrow().dropped && made.borrow().file_at_drop, "{n}");
    }
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
    // Signing out takes the poster too.
    let (_tmp, mut rt, players, dir) = watching();
    shoot(&mut rt);
    sign_out(&mut rt);
    assert!(player(&players, 0).borrow().file_at_drop);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
}

#[test]
fn a_video_that_cannot_play_can_still_be_removed() {
    let (_tmp, mut rt, players, dir) = watching();
    shoot(&mut rt);
    tab_to(&mut rt, BIG);
    enter(&mut rt);
    player(&players, 1).borrow_mut().state = PlayerState::Failed(String::new());
    clip_rig::redraw(&mut rt);
    assert!(has_text(&rt, CANT));
    assert!(!has_key(&rt, BIG) && !has_key(&rt, PLAY) && !has_key(&rt, SEEK));
    assert!(player(&players, 0).borrow().dropped, "no poster of it");
    assert_eq!(focused_key(&rt).as_deref(), Some(PREVIEW), "not the bin");
    click(&mut rt, BIN);
    assert!(!has_text(&rt, CANT));
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
}

#[test]
fn a_video_that_cannot_play_can_still_be_sent() {
    let (_tmp, mut rt, players, dir) = watching();
    shoot(&mut rt);
    player(&players, 0).borrow_mut().state = PlayerState::Failed(String::new());
    clip_rig::redraw(&mut rt);
    assert!(has_text(&rt, CANT));
    click(&mut rt, "composer-send");
    wait(&mut rt, "the outcome", |s| {
        !s.view_state().recordings_sent.is_empty()
    });
    settle(&mut rt);
    assert!(!has_key(&rt, PREVIEW));
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
}

#[test]
fn an_unplayable_video_makes_a_bounded_number_of_players() {
    let (_tmp, mut rt, players, _) = watching();
    shoot(&mut rt);
    player(&players, 0).borrow_mut().state = PlayerState::Failed(String::new());
    clip_rig::redraw(&mut rt);
    assert!(has_text(&rt, CANT) && has_key(&rt, BIN));
    let other = clip_rig::other_channel(&rt);
    for _ in 0..3 {
        clip_rig::redraw(&mut rt);
        clip_rig::open(&mut rt, &other);
        settle(&mut rt);
        clip_rig::open(&mut rt, clip_rig::HELP_DESK);
        settle(&mut rt);
    }
    assert!(has_text(&rt, CANT));
    assert_eq!(players.borrow().len(), 1);
}

#[test]
fn the_poster_goes_with_the_card() {
    let (_tmp, mut rt, players, _) = watching();
    shoot(&mut rt);
    let other = clip_rig::other_channel(&rt);
    clip_rig::open(&mut rt, &other);
    settle(&mut rt);
    assert!(player(&players, 0).borrow().dropped);
    clip_rig::open(&mut rt, clip_rig::HELP_DESK);
    settle(&mut rt);
    assert_eq!(players.borrow().len(), 2);
    assert!(!player(&players, 1).borrow().dropped);
}

#[test]
fn focus_follows_the_preview_play_button() {
    let (_tmp, mut rt, players, _) = watching();
    click(&mut rt, VIDEO);
    run(&mut rt, 1.0, 0.05);
    tab_to(&mut rt, STOP);
    enter(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some(BIG));
    enter(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some(PLAY));
    player(&players, 1).borrow_mut().state = PlayerState::Ended;
    clip_rig::redraw(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some(BIG));
}

/// The bin lies in the corner of a still video and in the bar of one that plays: it keeps the
/// keyboard's focus either way.
#[test]
fn the_focused_bin_stays_focused_when_playback_starts_and_ends() {
    let (_tmp, mut rt, players, _) = watching();
    shoot(&mut rt);
    // Still loading: the bin has the focus by the time it starts.
    clip_rig::UNDRAWN.set(true);
    click(&mut rt, BIG);
    tab_to(&mut rt, BIN);
    player(&players, 1).borrow_mut().state = PlayerState::Playing;
    clip_rig::redraw(&mut rt);
    assert!(has_key(&rt, SEEK), "playing");
    assert_eq!(focused_key(&rt).as_deref(), Some(BIN), "after the start");
    player(&players, 1).borrow_mut().state = PlayerState::Ended;
    clip_rig::redraw(&mut rt);
    assert!(!has_key(&rt, SEEK), "still again");
    assert_eq!(focused_key(&rt).as_deref(), Some(BIN), "after the end");
}

#[test]
fn the_frame_stays_while_sending() {
    let (_tmp, mut rt, players, _) = watching();
    shoot(&mut rt);
    click(&mut rt, BIG);
    // Nothing takes the outcome.
    rt.poll = None;
    click(&mut rt, "composer-send");
    rt.poll = Some(ui::poll);
    rt.invalidate();
    rt.frame(0.0);
    assert!(has_text(&rt, "Sending") && has_key(&rt, PREVIEW));
    assert!(disabled(&rt, BIG) && disabled(&rt, BIN));
    assert!(player(&players, 1).borrow().dropped, "playback stops");
    assert!(!player(&players, 0).borrow().dropped, "the poster stays");
    assert_eq!(players.borrow().len(), 2);
}

#[test]
fn a_sent_video_leaves_no_files() {
    let (_tmp, mut rt, players, dir) = watching();
    shoot(&mut rt);
    click(&mut rt, BIG);
    click(&mut rt, "composer-send");
    wait(&mut rt, "the outcome", |s| {
        !s.view_state().recordings_sent.is_empty()
    });
    settle(&mut rt);
    assert!(!has_key(&rt, PREVIEW));
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
    for n in 0..2 {
        let made = player(&players, n);
        assert!(made.borrow().dropped && made.borrow().file_at_drop, "{n}");
    }
}
