//! Clips: the player's state, what stops it, and the controls in the message. Headless, on the
//! demo's clips in #help-desk, with a fake player in place of the platform's.

use crate::clip_rig;
use crate::support;
use clip_rig::*;
use rune::{Key, Mods, PlayerState, Runtime};
use rusty_slack::ui::{self, ClipPhase, Pane, State};
use slack_core::clip::ClipSpeed;
use slack_core::{ClipKey, ClipKind, ClipLoadState, Command, Status};
use std::sync::Arc;
use support::{count, focused_key, has_key, info, press, settle, type_text, wait};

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
    // Let go, it plays again but has not moved: only the player's word ends it.
    run(&mut rt, 0.2);
    assert_eq!(player(&players, 0).borrow().calls.last().unwrap(), "play");
    assert_eq!(view(&rt, pane, &video).phase, ClipPhase::Playing);
    player(&players, 0).borrow_mut().state = PlayerState::Ended;
    run(&mut rt, 0.2);
    let ended = view(&rt, pane, &video);
    assert_eq!((ended.phase, ended.position), (ClipPhase::Idle, 0.0));
    assert!(player(&players, 0).borrow().dropped);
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
            "1x speed, audio_message.m4a",
            "Download",
            "Play audio_message.m4a",
            "Position, 0:00 of 0:09, audio_message.m4a",
        ]
    );
    rt.click(&format!("clip-speed-{VOICE}"));
    redraw(&mut rt);
    assert!(controls(&rt, &voice).contains(&"1.5x speed, audio_message.m4a".to_string()));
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

#[test]
fn collapse_pauses_a_playing_video() {
    let (mut rt, players) = tall();
    let video = play(&mut rt, VIDEO);
    rt.click("composer-input");
    type_text(&mut rt, "/collapse ");
    press(&mut rt, Key::Enter, Mods::NONE);
    wait(&mut rt, "the fold", |s| s.view_state().fold_all.is_some());
    settle(&mut rt);
    assert!(!has_key(&rt, &format!("preview-{VIDEO}")), "folded");
    assert_eq!(view(&rt, Pane::Channel, &video).phase, ClipPhase::Paused);
    assert_eq!(player(&players, 0).borrow().calls, ["play", "pause"]);
}

#[test]
fn turning_pictures_off_in_preferences_pauses_a_playing_video() {
    let (mut rt, players) = tall();
    let video = play(&mut rt, VIDEO);
    press(&mut rt, Key::Command(','), Mods::CMD);
    settle(&mut rt);
    rt.click("prefs-nav-messages");
    settle(&mut rt);
    rt.update(|_, tx| tx.scroll_into_view("prefs-show-media"));
    settle(&mut rt);
    rt.click("prefs-show-media");
    settle(&mut rt);
    assert!(!has_key(&rt, &format!("preview-{VIDEO}")), "folded");
    assert_eq!(view(&rt, Pane::Channel, &video).phase, ClipPhase::Paused);
    assert_eq!(player(&players, 0).borrow().calls, ["play", "pause"]);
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

#[test]
fn an_audio_clip_follows_the_default_speed_until_its_own_is_set() {
    let (mut rt, players) = rig();
    let pane = Pane::Channel;
    let voice = key(&rt, pane, VOICE);
    rt.state.next_clip_speed(pane, &voice);
    let mp3 = play(&mut rt, MP3);
    rt.state.set_clip_speed(ClipSpeed::Double);
    assert_eq!(view(&rt, pane, &mp3).speed, 2.0);
    assert_eq!(f64::from(player(&players, 0).borrow().rate), 2.0, "at once");
    assert_eq!(view(&rt, pane, &voice).speed, 1.5, "its own");
    // A video has no speed button to change it back with: it stays.
    play(&mut rt, VIDEO);
    assert_eq!(f64::from(player(&players, 1).borrow().rate), 1.0);
    // Played again, the audio starts at the default.
    play(&mut rt, MP3);
    assert_eq!(f64::from(player(&players, 2).borrow().rate), 2.0);
    // A chosen speed outlives a visit to another channel.
    let home = support::channel(&rt);
    for id in ["CDEMOENG", &home] {
        rt.state.open_channel(id);
        wait(&mut rt, id, |s| {
            s.view_state().selected.as_deref() == Some(id)
        });
        settle(&mut rt);
    }
    assert_eq!(view(&rt, pane, &voice).speed, 1.5);
    play(&mut rt, VOICE);
    assert_eq!(f64::from(player(&players, 3).borrow().rate), 1.5);
}
