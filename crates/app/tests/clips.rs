//! Clips: the player's state, what stops it, and the controls in the message. Headless, on the
//! demo's clips in #help-desk, with a fake player in place of the platform's.

mod clip_rig;
mod support;
use clip_rig::*;
use rune::{Key, Mods, PlayerState, Runtime};
use rusty_slack::ui::{self, ClipPhase, Pane, State};
use slack_core::{ClipKey, ClipKind, ClipLoadState, Command, Status};
use std::sync::Arc;
use std::time::Duration;
use support::{count, focused_key, has_key, info, press, settle, wait};

#[test]
fn nothing_loads_before_play() {
    let (mut rt, players) = rig();
    settle(&mut rt);
    assert_eq!(loads(&rt), 0);
    assert!(players.borrow().is_empty());
    assert!(rt.state.view_state().clip_load.is_none());
    let key = key(&rt, Pane::Channel, VIDEO);
    let idle = view(&rt, Pane::Channel, &key);
    assert_eq!((idle.phase, idle.position), (ClipPhase::Idle, 0.0));
}

#[test]
fn play_unmutes_and_a_video_and_a_sound_get_their_kind() {
    let (mut rt, players) = rig();
    let video = key(&rt, Pane::Channel, VIDEO);
    rt.state.toggle_clip(Pane::Channel, &video);
    assert_eq!(view(&rt, Pane::Channel, &video).phase, ClipPhase::Loading);
    wait(&mut rt, "the clip", |s| {
        s.clip_view(Pane::Channel, &video).phase == ClipPhase::Playing
    });
    let made = player(&players, 0);
    assert_eq!(made.borrow().kind, ClipKind::Video);
    assert!(!made.borrow().muted);
    assert_eq!(made.borrow().calls, ["play"]);
    play(&mut rt, MP3);
    assert_eq!(player(&players, 1).borrow().kind, ClipKind::Audio);
}

#[test]
fn starting_another_clip_pauses_the_first() {
    let (mut rt, players) = rig();
    let video = play(&mut rt, VIDEO);
    run(&mut rt, 2.0);
    let at = view(&rt, Pane::Channel, &video).position;
    assert!(at > 2.0, "{at}");
    play(&mut rt, VOICE);
    assert_stopped(&rt, &players, &video);
    let first = view(&rt, Pane::Channel, &video);
    assert_eq!(first.phase, ClipPhase::Idle);
    assert!((first.position - at).abs() < 0.2, "{}", first.position);
    // It resumes there.
    play(&mut rt, VIDEO);
    let seek = format!("seek {:.0}", first.position);
    assert_eq!(player(&players, 2).borrow().calls, [seek.as_str(), "play"]);
}

#[test]
fn pause_seek_step_speed_and_sound() {
    let (mut rt, players) = rig();
    let video = play(&mut rt, VIDEO);
    let made = player(&players, 0);
    let pane = Pane::Channel;
    rt.state.toggle_clip(pane, &video);
    assert_eq!(view(&rt, pane, &video).phase, ClipPhase::Paused);
    rt.state.toggle_clip(pane, &video);
    assert_eq!(view(&rt, pane, &video).phase, ClipPhase::Playing);
    assert_eq!(made.borrow().calls, ["play", "pause", "play"]);
    rt.state.seek_clip(pane, &video, 99.0);
    assert_eq!(view(&rt, pane, &video).position, 10.0, "the row's length");
    rt.state.seek_clip(pane, &video, -4.0);
    assert_eq!(view(&rt, pane, &video).position, 0.0);
    rt.state.step_clip(pane, &video, true);
    assert_eq!(view(&rt, pane, &video).position, 5.0);
    rt.state.step_clip(pane, &video, false);
    assert_eq!(view(&rt, pane, &video).position, 0.0);
    for speed in [1.5, 2.0, 1.0] {
        rt.state.next_clip_speed(pane, &video);
        assert_eq!(view(&rt, pane, &video).speed, speed);
        assert_eq!(f64::from(made.borrow().rate), speed);
    }
    rt.state.toggle_clip_sound(pane, &video);
    assert!(made.borrow().muted && view(&rt, pane, &video).muted);
    // A clip that is not playing keeps what it is told, and loads nothing.
    let voice = key(&rt, pane, VOICE);
    rt.state.seek_clip(pane, &voice, 3.0);
    rt.state.next_clip_speed(pane, &voice);
    let idle = view(&rt, pane, &voice);
    assert_eq!((idle.position, idle.speed), (3.0, 1.5));
    assert_eq!(loads(&rt), 1);
}

#[test]
fn pausing_while_loading_gives_up() {
    let (mut rt, players) = rig();
    let video = key(&rt, Pane::Channel, VIDEO);
    rt.state.toggle_clip(Pane::Channel, &video);
    rt.state.pause_clip();
    assert_eq!(view(&rt, Pane::Channel, &video).phase, ClipPhase::Idle);
    assert_eq!(cancels(&rt, &video), 1);
    assert!(players.borrow().is_empty());
}

#[test]
fn channel_switch_stops_and_frees() {
    let (mut rt, players) = rig();
    let video = play(&mut rt, VIDEO);
    run(&mut rt, 2.0);
    let other = other_channel(&rt);
    open(&mut rt, &other);
    assert_stopped(&rt, &players, &video);
    open(&mut rt, HELP_DESK);
    assert_eq!(view(&rt, Pane::Channel, &video).position, 0.0, "forgotten");
}

#[test]
fn opening_a_view_stops() {
    let (mut rt, players) = rig();
    let video = play(&mut rt, VIDEO);
    rt.click("rail-tile-Files");
    wait(&mut rt, "files", |s| s.view_state().view.is_some());
    assert_stopped(&rt, &players, &video);
}

#[test]
fn new_message_stops_the_channels_clip() {
    let (mut rt, players) = rig();
    let video = play(&mut rt, VIDEO);
    press(&mut rt, Key::Command('n'), Mods::CMD);
    assert!(has_key(&rt, "new-message-header"));
    assert_stopped(&rt, &players, &video);
}

#[test]
fn workspace_switch_stops() {
    let (mut rt, players) = rig();
    let video = play(&mut rt, VIDEO);
    run(&mut rt, 2.0);
    let (teams, active) = rt.state.workspace_teams();
    rt.click(&format!("workspace-tile-{}", teams[1 - active]));
    settle(&mut rt);
    assert_eq!(rt.state.workspace_teams().1, 1 - active);
    assert_stopped(&rt, &players, &video);
    rt.click(&format!("workspace-tile-{}", teams[active]));
    settle(&mut rt);
    let back = view(&rt, Pane::Channel, &video);
    assert!(
        back.position > 1.0,
        "the same channel: the position is kept"
    );
}

#[test]
fn closing_the_thread_stops_its_clip() {
    let (mut rt, players) = rig();
    open_thread(&mut rt);
    let reply = play_in(&mut rt, Pane::Thread, REPLY);
    publish(&mut rt, |v| v.thread = None);
    assert_stopped(&rt, &players, &reply);
}

#[test]
fn a_channel_clip_outlives_the_thread() {
    let (mut rt, players) = rig();
    open_thread(&mut rt);
    let video = play(&mut rt, VIDEO);
    // The root shows in the thread too: only the pane pressed plays.
    assert_eq!(view(&rt, Pane::Thread, &video).phase, ClipPhase::Idle);
    publish(&mut rt, |v| v.thread = None);
    assert!(!player(&players, 0).borrow().dropped);
    assert_eq!(view(&rt, Pane::Channel, &video).phase, ClipPhase::Playing);
}

#[test]
fn deleting_the_message_stops() {
    let (mut rt, players) = rig();
    let video = play(&mut rt, VIDEO);
    publish(&mut rt, |v| v.messages.retain(|m| m.ts != video.ts));
    assert_stopped(&rt, &players, &video);
}

#[test]
fn removing_the_file_stops() {
    let (mut rt, players) = rig();
    let video = play(&mut rt, VIDEO);
    publish(&mut rt, |v| {
        let row = v.messages.iter_mut().find(|m| m.ts == video.ts).unwrap();
        Arc::make_mut(row).files.clear();
    });
    assert_stopped(&rt, &players, &video);
}

#[test]
fn rows_that_are_still_loading_keep_it_playing() {
    let (mut rt, players) = rig();
    play(&mut rt, VIDEO);
    // As in a jump: the rows around the target are not there yet.
    publish(&mut rt, |v| {
        v.messages.clear();
        v.has_newer = true;
    });
    assert!(!player(&players, 0).borrow().dropped);
}

#[test]
fn sign_out_stops() {
    let (mut rt, players) = rig();
    let video = play(&mut rt, VIDEO);
    let (teams, active) = rt.state.workspace_teams();
    rt.click(&format!("workspace-tile-{}", teams[active]));
    settle(&mut rt);
    rt.click("workspace-menu-signout");
    settle(&mut rt);
    rt.click("sign-out-confirm-signout");
    assert_stopped(&rt, &players, &video);
    // Before the sign-out itself.
    let sent = rt.state.sent_commands();
    let at = |c: Command| sent.iter().position(|s| *s == c).unwrap();
    assert!(at(Command::CancelClip(video)) < at(Command::SignOut));
}

#[test]
fn a_session_that_ends_stops() {
    let (mut rt, players) = rig();
    let video = play(&mut rt, VIDEO);
    publish(&mut rt, |v| v.status = Status::SignedOut { by_user: false });
    assert_stopped(&rt, &players, &video);
}

#[test]
fn closing_the_window_stops() {
    let (mut rt, players) = rig();
    let video = play(&mut rt, VIDEO);
    rt.state.window_closed();
    assert_stopped(&rt, &players, &video);
}

#[test]
fn quitting_stops() {
    let (mut rt, players) = rig();
    let video = play(&mut rt, VIDEO);
    rt.update(ui::on_quit);
    assert_stopped(&rt, &players, &video);
}

#[test]
fn a_load_that_ends_after_a_switch_stays_silent() {
    let (mut rt, players) = rig();
    let video = key(&rt, Pane::Channel, VIDEO);
    rt.state.toggle_clip(Pane::Channel, &video);
    let other = other_channel(&rt);
    open(&mut rt, &other);
    assert_eq!(cancels(&rt, &video), 1);
    answer(&mut rt, &video, ClipLoadState::Ready("late.mp4".into()));
    run(&mut rt, 0.5);
    assert!(players.borrow().is_empty());
}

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
    assert!(ticking(&rt));
    player(&players, 0).borrow_mut().state = PlayerState::Ended;
    settle(&mut rt);
    assert!(!ticking(&rt), "ended");
}

#[test]
fn an_undrawn_video_ends_at_its_duration() {
    let (mut rt, players) = rig();
    let video = play(&mut rt, VIDEO);
    // The fake's time stands still, as an undrawn video's does.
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
    // Drawn: the player loaded and says so.
    player(&players, 0).borrow_mut().state = PlayerState::Playing;
    redraw(&mut rt);
    assert!(ticking(&rt));
    run(&mut rt, 1.0);
    let at = view(&rt, Pane::Channel, &video).position;
    assert!(at > 4.5, "{at}");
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
    wait(&mut rt, "the clip", |s| {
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

#[test]
fn play_at_the_end_starts_over() {
    let (mut rt, players) = rig();
    let pane = Pane::Channel;
    let video = play(&mut rt, VIDEO);
    rt.state.toggle_clip(pane, &video);
    rt.state.seek_clip(pane, &video, 10.0);
    rt.state.toggle_clip(pane, &video);
    run(&mut rt, 0.2);
    let again = view(&rt, pane, &video);
    assert_eq!(again.phase, ClipPhase::Playing);
    assert!(again.position < 1.0, "{}", again.position);
    assert!(!player(&players, 0).borrow().dropped);
    // One that is not playing, sought to its end.
    let voice = key(&rt, pane, VOICE);
    rt.state.seek_clip(pane, &voice, 9.0);
    play(&mut rt, VOICE);
    assert_eq!(view(&rt, pane, &voice).position, 0.0);
}

#[test]
fn a_drag_to_the_end_does_not_end_the_clip_until_let_go() {
    let (mut rt, players) = tall();
    let pane = Pane::Channel;
    let video = play(&mut rt, VIDEO);
    let r = rect(&rt, &format!("clip-seek-{VIDEO}"));
    let y = r[1] + r[3] / 2.0;
    rt.pointer_move(r[0] + r[2] / 2.0, y);
    rt.pointer_down(r[0] + r[2] / 2.0, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_move(r[0] + r[2] + 20.0, y);
    run(&mut rt, 0.5);
    let held = view(&rt, pane, &video);
    assert_eq!((held.phase, held.position), (ClipPhase::Playing, 10.0));
    assert!(has_key(&rt, &format!("clip-seek-{VIDEO}")));
    assert_eq!(
        player(&players, 0).borrow().calls.last().unwrap(),
        "seek 10"
    );
    assert!(player(&players, 0).borrow().calls.contains(&"pause".into()));
    // Back again: it plays on.
    rt.pointer_move(r[0] + r[2] / 2.0, y);
    run(&mut rt, 0.2);
    let calls = player(&players, 0).borrow().calls.clone();
    assert_eq!(&calls[calls.len() - 2..], ["play", "seek 5"]);
    rt.pointer_move(r[0] + r[2] + 20.0, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(r[0] + r[2] + 20.0, y);
    run(&mut rt, 0.2);
    let ended = view(&rt, pane, &video);
    assert_eq!((ended.phase, ended.position), (ClipPhase::Idle, 0.0));
    assert!(player(&players, 0).borrow().dropped);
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
fn pressing_the_ring_stops_the_load() {
    let (mut rt, players) = tall();
    let pane = Pane::Channel;
    let video = key(&rt, pane, VIDEO);
    for (file, ring) in [(VIDEO, "clip-big"), (VOICE, "clip-play")] {
        let key = key(&rt, pane, file);
        rt.state.toggle_clip(pane, &key);
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        let ring = format!("{ring}-{file}");
        let name = info(&rt, &ring).unwrap().accessible_name.unwrap();
        assert!(name.starts_with("Stop loading "), "{name}");
        rt.click(&ring);
        rt.frame(1.0 / 60.0);
        assert_eq!(view(&rt, pane, &key).phase, ClipPhase::Idle);
        assert_eq!(cancels(&rt, &key), 1);
    }
    // A press on the video is not one on the ring.
    rt.state.toggle_clip(pane, &video);
    rt.state.toggle_clip(pane, &video);
    assert_eq!(view(&rt, pane, &video).phase, ClipPhase::Loading);
    assert!(players.borrow().is_empty());
}

#[test]
fn focus_goes_to_download_when_a_clip_cannot_play() {
    let (mut rt, players) = tall();
    for (file, part) in [(VIDEO, "clip-sound"), (VOICE, "clip-speed")] {
        play(&mut rt, file);
        let control = format!("{part}-{file}");
        rt.update(move |_, tx| tx.focus(control, true));
        settle(&mut rt);
        let made = players.borrow().last().unwrap().clone();
        made.borrow_mut().state = PlayerState::Failed(String::new());
        settle(&mut rt);
        assert_eq!(focused_key(&rt), Some(format!("download-{file}")));
    }
    // Over the cap: the ring had it.
    let mp3 = key(&rt, Pane::Channel, MP3);
    rt.update(|_, tx| tx.focus(format!("clip-play-{MP3}"), true));
    settle(&mut rt);
    rt.state.toggle_clip(Pane::Channel, &mp3);
    answer(&mut rt, &mp3, ClipLoadState::TooLarge);
    settle(&mut rt);
    assert_eq!(focused_key(&rt), Some(format!("download-{MP3}")));
    // Without the focus on it, nothing takes it.
    let camera = play(&mut rt, CAMERA);
    rt.update(|_, tx| tx.blur());
    settle(&mut rt);
    let made = players.borrow().last().unwrap().clone();
    made.borrow_mut().state = PlayerState::Failed(String::new());
    settle(&mut rt);
    assert_eq!(view(&rt, Pane::Channel, &camera).phase, ClipPhase::CantPlay);
    assert_eq!(focused_key(&rt), None);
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

#[test]
fn an_ended_sound_goes_back_to_its_start() {
    let (mut rt, players) = rig();
    let voice = play(&mut rt, VOICE);
    let made = player(&players, 0);
    made.borrow_mut().time = 4.0;
    run(&mut rt, 0.2);
    assert_eq!(view(&rt, Pane::Channel, &voice).position, 4.0);
    made.borrow_mut().state = PlayerState::Ended;
    run(&mut rt, 0.1);
    let ended = view(&rt, Pane::Channel, &voice);
    assert_eq!((ended.phase, ended.position), (ClipPhase::Idle, 0.0));
    assert_stopped(&rt, &players, &voice);
}

#[test]
fn a_failed_player_shows_cant_play() {
    let (mut rt, players) = rig();
    let video = play(&mut rt, VIDEO);
    player(&players, 0).borrow_mut().state = PlayerState::Failed(String::new());
    run(&mut rt, 0.1);
    assert_eq!(view(&rt, Pane::Channel, &video).phase, ClipPhase::CantPlay);
    assert_stopped(&rt, &players, &video);
    rt.state.toggle_clip(Pane::Channel, &video);
    assert_eq!(loads(&rt), 1, "not tried again");
    let other = other_channel(&rt);
    open(&mut rt, &other);
    open(&mut rt, HELP_DESK);
    assert_eq!(view(&rt, Pane::Channel, &video).phase, ClipPhase::Idle);
}

#[test]
fn a_clip_over_the_cap_shows_cant_play() {
    let (mut rt, players) = rig();
    let video = key(&rt, Pane::Channel, VIDEO);
    rt.state.toggle_clip(Pane::Channel, &video);
    answer(&mut rt, &video, ClipLoadState::TooLarge);
    assert_eq!(view(&rt, Pane::Channel, &video).phase, ClipPhase::CantPlay);
    assert!(players.borrow().is_empty());
}

#[test]
fn play_after_a_failed_load_retries() {
    let (mut rt, players) = rig();
    let video = key(&rt, Pane::Channel, VIDEO);
    rt.state.toggle_clip(Pane::Channel, &video);
    answer(&mut rt, &video, ClipLoadState::Failed);
    assert_eq!(view(&rt, Pane::Channel, &video).phase, ClipPhase::Idle);
    let text = "Couldn't load the clip".to_string();
    assert_eq!(
        count(&rt, |c| *c == Command::ShowToast { text: text.clone() }),
        1
    );
    // The failure still shows in the view: it is the last load's, not this one's.
    rt.state.toggle_clip(Pane::Channel, &video);
    let stale = rt.state.view_state().clone();
    rt.state.publish_view(Arc::new(stale));
    assert_eq!(view(&rt, Pane::Channel, &video).phase, ClipPhase::Loading);
    wait(&mut rt, "the clip", |s| {
        s.clip_view(Pane::Channel, &video).phase == ClipPhase::Playing
    });
    assert_eq!(loads(&rt), 2);
    assert_eq!(players.borrow().len(), 1);
}

/// A press at `from` of the element's width, moved to `to` and let go.
fn drag(rt: &mut Runtime<State>, k: &str, from: f32, to: f32) {
    let r = rect(rt, k);
    let (a, b, y) = (r[0] + r[2] * from, r[0] + r[2] * to, r[1] + r[3] / 2.0);
    rt.pointer_move(a, y);
    rt.pointer_down(a, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_move(b, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(b, y);
    rt.frame(1.0 / 60.0);
}

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 0.25, "{a} is not {b}");
}

#[test]
fn seek_by_key_and_click() {
    let (mut rt, players) = tall();
    let pane = Pane::Channel;
    // A voice clip's waveform, 9 s: nothing needs to play.
    let voice = key(&rt, pane, VOICE);
    let bar = format!("clip-seek-{VOICE}");
    drag(&mut rt, &bar, 0.5, 0.5);
    near(view(&rt, pane, &voice).position, 4.5);
    press(&mut rt, Key::Right, Mods::NONE);
    near(view(&rt, pane, &voice).position, 9.0);
    press(&mut rt, Key::Left, Mods::NONE);
    near(view(&rt, pane, &voice).position, 4.0);
    drag(&mut rt, &bar, 0.2, 0.8);
    near(view(&rt, pane, &voice).position, 7.2);
    assert_eq!(loads(&rt), 0);
    // An audio file's position bar, 12 s.
    let mp3 = key(&rt, pane, MP3);
    drag(&mut rt, &format!("clip-seek-{MP3}"), 0.5, 0.5);
    near(view(&rt, pane, &mp3).position, 6.0);
    // The bar over a playing video, 10 s.
    let video = play(&mut rt, VIDEO);
    drag(&mut rt, &format!("clip-seek-{VIDEO}"), 0.5, 0.5);
    near(view(&rt, pane, &video).position, 5.0);
    assert_eq!(player(&players, 0).borrow().calls.last().unwrap(), "seek 5");
    press(&mut rt, Key::Left, Mods::NONE);
    near(view(&rt, pane, &video).position, 0.0);
    // No length: the bar is disabled and sends nothing.
    let camera = play(&mut rt, CAMERA);
    let bar = format!("clip-seek-{CAMERA}");
    assert!(info(&rt, &bar).expect("a bar").disabled);
    drag(&mut rt, &bar, 0.5, 0.8);
    press(&mut rt, Key::Right, Mods::NONE);
    // Only the clock moves it.
    let at = view(&rt, pane, &camera).position;
    assert!(at < 1.5, "{at}");
    assert_eq!(player(&players, 1).borrow().calls, ["play"]);
}

#[test]
fn every_control_has_a_name() {
    let (mut rt, players) = tall();
    let pane = Pane::Channel;
    let video_box = format!("preview-{VIDEO}");
    assert_eq!(
        controls(&rt, &video_box),
        ["Download", "Play bench-run.mp4"]
    );
    let video = key(&rt, pane, VIDEO);
    rt.state.toggle_clip(pane, &video);
    rt.invalidate();
    rt.frame(1.0 / 60.0);
    assert_eq!(view(&rt, pane, &video).phase, ClipPhase::Loading);
    assert_eq!(
        controls(&rt, &video_box),
        ["Download", "Stop loading bench-run.mp4"]
    );
    wait(&mut rt, "the clip", |s| {
        s.clip_view(pane, &video).phase == ClipPhase::Playing
    });
    let mut playing = [
        "Download",
        "Open large, bench-run.mp4",
        "Pause bench-run.mp4",
        "Position, 0:00 of 0:10, bench-run.mp4",
        "Turn sound off, bench-run.mp4",
    ];
    assert_eq!(controls(&rt, &video_box), playing);
    assert!(!info(&rt, &format!("clip-large-{VIDEO}")).unwrap().disabled);
    rt.click(&format!("clip-sound-{VIDEO}"));
    rt.click(&format!("clip-play-{VIDEO}"));
    rt.state.seek_clip(pane, &video, 0.0);
    redraw(&mut rt);
    playing[2] = "Play bench-run.mp4";
    playing[4] = "Turn sound on, bench-run.mp4";
    let mut paused = playing.to_vec();
    paused.sort();
    assert_eq!(controls(&rt, &video_box), paused);
    player(&players, 0).borrow_mut().state = PlayerState::Failed(String::new());
    rt.state.toggle_clip(pane, &video);
    run(&mut rt, 0.2);
    redraw(&mut rt);
    assert_eq!(controls(&rt, &video_box), ["Download", "Open"]);
    let voice = format!("file-{VOICE}");
    assert_eq!(
        controls(&rt, &voice),
        [
            "Download",
            "Play audio_message.m4a",
            "Position, 0:00 of 0:09, audio_message.m4a",
            "Speed 1x, audio_message.m4a",
        ]
    );
    rt.click(&format!("clip-speed-{VOICE}"));
    redraw(&mut rt);
    assert!(controls(&rt, &voice).contains(&"Speed 1.5x, audio_message.m4a".to_string()));
}

#[test]
fn a_portrait_video_has_room_for_its_controls() {
    let (mut rt, players) = tall();
    play(&mut rt, PORTRAIT);
    redraw(&mut rt);
    let inside = |rt: &Runtime<State>, k: &str| {
        let [x, y, w, h] = rect(rt, &format!("preview-{PORTRAIT}"));
        let r = rect(rt, k);
        assert!(r[0] >= x && r[0] + r[2] <= x + w, "{k}: {r:?}");
        assert!(r[1] >= y && r[1] + r[3] <= y + h, "{k}: {r:?}");
    };
    let bar = format!("clip-seek-{PORTRAIT}");
    let track = rect(&rt, &bar)[2];
    assert!(track >= 60.0, "{track}");
    inside(&rt, &format!("clip-large-{PORTRAIT}"));
    player(&players, 0).borrow_mut().state = PlayerState::Failed(String::new());
    run(&mut rt, 0.2);
    redraw(&mut rt);
    inside(&rt, &format!("download-{PORTRAIT}"));
    inside(&rt, &format!("open-{PORTRAIT}"));
}

#[test]
fn folding_a_playing_video_pauses_it() {
    let (mut rt, players) = tall();
    let video = play(&mut rt, VIDEO);
    let caret = format!("fold-file-{}-files-{VIDEO}", video.ts);
    rt.click(&caret);
    settle(&mut rt);
    assert_eq!(view(&rt, Pane::Channel, &video).phase, ClipPhase::Paused);
    assert!(!has_key(&rt, &format!("preview-{VIDEO}")), "folded");
    let made = player(&players, 0);
    assert_eq!(made.borrow().calls, ["play", "pause"]);
    rt.click(&caret);
    settle(&mut rt);
    assert!(has_key(&rt, &format!("preview-{VIDEO}")));
    assert_eq!(view(&rt, Pane::Channel, &video).phase, ClipPhase::Paused);
}

/// The height of the message row of clip `key`, in the phase it is in now.
fn height(rt: &mut Runtime<State>, key: &ClipKey, phase: ClipPhase) -> f32 {
    assert_eq!(view(rt, Pane::Channel, key).phase, phase);
    rect(rt, &key.ts)[3]
}

/// Guards scroll jumping: a row that grew on play would move the list.
#[test]
fn the_row_keeps_its_height_in_every_phase() {
    let (mut rt, players) = tall();
    let pane = Pane::Channel;
    for file in [VIDEO, CAMERA, VOICE, MP3] {
        let key = key(&rt, pane, file);
        let idle = height(&mut rt, &key, ClipPhase::Idle);
        rt.state.toggle_clip(pane, &key);
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        let loading = height(&mut rt, &key, ClipPhase::Loading);
        wait(&mut rt, "the clip", |s| {
            s.clip_view(pane, &key).phase == ClipPhase::Playing
        });
        // A length the player tells, where Slack gave none.
        let made = players.borrow().last().unwrap().clone();
        made.borrow_mut().duration = Some(12.0);
        made.borrow_mut().time = 3.0;
        run(&mut rt, 0.2);
        redraw(&mut rt);
        let playing = height(&mut rt, &key, ClipPhase::Playing);
        rt.state.toggle_clip(pane, &key);
        redraw(&mut rt);
        let paused = height(&mut rt, &key, ClipPhase::Paused);
        assert_eq!([loading, playing, paused], [idle; 3], "{file}");
        // A sound that cannot play has the file card's look, which is taller.
        if file == VIDEO || file == CAMERA {
            made.borrow_mut().state = PlayerState::Failed(String::new());
            run(&mut rt, 0.2);
            redraw(&mut rt);
            assert_eq!(height(&mut rt, &key, ClipPhase::CantPlay), idle, "{file}");
        }
    }
}
