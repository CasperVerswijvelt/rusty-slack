//! Clips in the large view, the bar that hides, the loading ring and the focus that follows the
//! play button. Headless, on the demo's clips, with a fake player.

use crate::clip_rig;
use crate::support;
use clip_rig::*;
use rune::{Key, Mods, PlayerState, Runtime};
use rusty_slack::ui::{ClipPhase, Pane, State};
use slack_core::{ClipKey, Command, FilesCommand};
use std::sync::Arc;
use support::{count, focused_key, has_key, has_text, info, press, settle, step, topmost_in, wait};

fn id(part: &str) -> String {
    format!("clip-{part}-{VIDEO}")
}

fn large(part: &str) -> String {
    format!("viewer-clip-{part}-{VIDEO}")
}

/// The video playing for two seconds, then opened large.
fn open_large() -> (Runtime<State>, Players, ClipKey) {
    let (mut rt, players) = tall();
    let video = play(&mut rt, VIDEO);
    run(&mut rt, 2.0);
    rt.click(&id("large"));
    settle(&mut rt);
    assert_eq!(rt.state.viewer_file(), Some(VIDEO));
    (rt, players, video)
}

fn phase(rt: &Runtime<State>, video: &ClipKey) -> ClipPhase {
    view(rt, Pane::CHANNEL, video).phase
}

#[test]
fn large_view_keeps_position_and_play_state() {
    let (mut rt, players, video) = open_large();
    let before = view(&rt, Pane::CHANNEL, &video).position;
    assert!(before > 2.0, "{before}");
    assert_eq!(phase(&rt, &video), ClipPhase::Playing);
    assert_eq!(players.borrow().len(), 1, "the same player");
    assert_eq!(loads(&rt), 1);
    assert_eq!(focused_key(&rt), Some(large("play")));
    // The row keeps the poster alone, at its height.
    assert!(has_key(&rt, &format!("preview-{VIDEO}")));
    assert!(!has_key(&rt, &id("bar")) && !has_key(&rt, &id("big")));
    assert!(has_key(&rt, &large("bar")));
    assert!(!has_key(&rt, &large("large")), "nothing larger to open");
    assert!(!has_key(&rt, "viewer-rotate") && !has_key(&rt, "viewer-zoom-slider"));
    let at = view(&rt, Pane::CHANNEL, &video).position as u32;
    assert!(has_text(&rt, &format!("0:{at:02} / 0:10")));
    assert_eq!(
        controls(&rt, "viewer-controls"),
        [
            "Pause bench-run.mp4".to_string(),
            position_name(&rt, &video),
            "Turn sound off, bench-run.mp4".to_string(),
        ]
    );
    // A click on the video pauses and resumes; it does not close or zoom.
    rt.click("viewer-image");
    settle(&mut rt);
    assert_eq!(phase(&rt, &video), ClipPhase::Paused);
    rt.click("viewer-image");
    settle(&mut rt);
    assert_eq!(phase(&rt, &video), ClipPhase::Playing);
    assert_eq!(rt.state.viewer_file(), Some(VIDEO));
}

fn position_name(rt: &Runtime<State>, video: &ClipKey) -> String {
    let at = view(rt, Pane::CHANNEL, video).position as u32;
    format!("Position, 0:{at:02} of 0:10, bench-run.mp4")
}

/// Guards scroll jumping: a row that shrank while large would move the list behind.
#[test]
fn the_row_keeps_its_height_while_large() {
    let (mut rt, _players) = tall();
    let video = play(&mut rt, VIDEO);
    let inline = rect(&rt, &video.ts)[3];
    rt.click(&id("large"));
    settle(&mut rt);
    assert_eq!(rect(&rt, &video.ts)[3], inline);
}

#[test]
fn closing_large_continues_inline() {
    let (mut rt, players, video) = open_large();
    rt.click(&large("sound"));
    rt.click(&large("play"));
    settle(&mut rt);
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.viewer_file(), None);
    let after = view(&rt, Pane::CHANNEL, &video);
    assert_eq!((after.phase, after.muted), (ClipPhase::Paused, true));
    assert!(after.position > 2.0);
    assert!(!player(&players, 0).borrow().dropped);
    assert!(has_key(&rt, &id("bar")));
    assert_eq!(focused_key(&rt), Some(id("large")));
}

#[test]
fn a_clip_that_ends_while_large_stays_open() {
    let (mut rt, players, video) = open_large();
    player(&players, 0).borrow_mut().state = PlayerState::Ended;
    settle(&mut rt);
    assert_eq!(rt.state.viewer_file(), Some(VIDEO));
    assert_eq!(phase(&rt, &video), ClipPhase::Idle);
    assert!(has_key(&rt, &large("bar")));
    assert!(has_text(&rt, "0:00 / 0:10"));
    // Play starts it again, in the large view.
    rt.click(&large("play"));
    wait(&mut rt, "the clip", |s| {
        s.clip_view(Pane::CHANNEL, &video).phase == ClipPhase::Playing
    });
    assert_eq!(rt.state.viewer_file(), Some(VIDEO));
    assert_eq!(players.borrow().len(), 2);
    // Closed after an end, the focus goes to the big play button.
    player(&players, 1).borrow_mut().state = PlayerState::Ended;
    settle(&mut rt);
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert_eq!(focused_key(&rt), Some(id("big")));
}

#[test]
fn focus_goes_to_download_when_a_large_clip_cannot_play() {
    let (mut rt, players, video) = open_large();
    player(&players, 0).borrow_mut().state = PlayerState::Failed(String::new());
    settle(&mut rt);
    assert_eq!(phase(&rt, &video), ClipPhase::CantPlay);
    assert_eq!(rt.state.viewer_file(), None);
    assert_eq!(focused_key(&rt), Some(format!("download-{VIDEO}")));
}

#[test]
fn what_closes_the_large_clip() {
    type Change = fn(&mut Runtime<State>, &ClipKey);
    // Leaving closes the view and the clip plays on; the rest stops it.
    let changes: [(&str, Change); 5] = [
        ("channel", |rt, _| {
            let other = other_channel(rt);
            open(rt, &other);
        }),
        ("workspace", |rt, _| {
            let (teams, active) = rt.state.workspace_teams();
            let team = teams[1 - active].clone();
            rt.state.notification_clicked_in(&team, "none", None);
            rt.invalidate();
            settle(rt);
            rt.state
                .notification_clicked_in(&teams[active], HELP_DESK, None);
        }),
        ("message deleted", |rt, video| {
            publish(rt, |v| v.messages.retain(|m| m.ts != video.ts));
        }),
        ("file removed", |rt, video| {
            publish(rt, |v| {
                let row = v.messages.iter_mut().find(|m| m.ts == video.ts).unwrap();
                Arc::make_mut(row).files.clear();
            });
        }),
        ("window closed", |rt, _| rt.state.window_closed()),
    ];
    for (what, change) in changes {
        // Playing, and ended with the large view still open.
        for ended in [false, true] {
            let (mut rt, players, video) = open_large();
            if ended {
                player(&players, 0).borrow_mut().state = PlayerState::Ended;
                settle(&mut rt);
            }
            change(&mut rt, &video);
            rt.invalidate();
            settle(&mut rt);
            assert_eq!(rt.state.viewer_file(), None, "{what}, ended: {ended}");
            let leaves = matches!(what, "channel" | "workspace") && !ended;
            assert_eq!(player(&players, 0).borrow().dropped, !leaves, "{what}");
        }
    }
}

/// Drawn opacity, ancestors included.
fn opacity(rt: &Runtime<State>, k: &str) -> f32 {
    info(rt, k)
        .unwrap_or_else(|| panic!("{k} not shown"))
        .opacity
}

/// The pointer on empty chrome, away from any clip.
fn away(rt: &mut Runtime<State>) {
    rt.pointer_move(500.0, 10.0);
    settle(rt);
}

fn over(rt: &mut Runtime<State>, k: &str) {
    let r = rect(rt, k);
    rt.pointer_move(r[0] + r[2] / 2.0, r[1] + r[3] / 4.0);
    settle(rt);
}

fn focus(rt: &mut Runtime<State>, k: &str) {
    let k = k.to_string();
    rt.update(move |_, tx| tx.focus(k, true));
    settle(rt);
}

fn blur(rt: &mut Runtime<State>) {
    rt.update(|_, tx| tx.blur());
    settle(rt);
}

#[test]
fn controls_hide_only_while_playing_without_pointer_or_focus() {
    let (mut rt, _players) = tall();
    let video = play(&mut rt, VIDEO);
    let bar = id("controls");
    away(&mut rt);
    assert_eq!(opacity(&rt, &bar), 0.0, "playing, the pointer elsewhere");
    over(&mut rt, &format!("preview-{VIDEO}"));
    assert_eq!(opacity(&rt, &bar), 1.0, "the pointer on the video");
    away(&mut rt);
    focus(&mut rt, &id("sound"));
    assert_eq!(opacity(&rt, &bar), 1.0, "the keyboard in the bar");
    blur(&mut rt);
    assert_eq!(opacity(&rt, &bar), 0.0);
    rt.state.toggle_clip(Pane::CHANNEL, &video);
    redraw(&mut rt);
    assert_eq!(opacity(&rt, &bar), 1.0, "paused");
    rt.state.toggle_clip(Pane::CHANNEL, &video);
    redraw(&mut rt);
    assert_eq!(opacity(&rt, &bar), 0.0);
    rt.core_mut().set_touch_controls(true);
    redraw(&mut rt);
    assert_eq!(opacity(&rt, &bar), 1.0, "a pointer that cannot hover");
}

/// In the large view the video and its bar are the hover group, not the whole layer.
#[test]
fn the_large_bar_follows_the_video_and_itself() {
    let (mut rt, _players, _) = open_large();
    blur(&mut rt);
    let bar = large("controls");
    away(&mut rt);
    assert_eq!(opacity(&rt, &bar), 0.0);
    rt.pointer_move(1100.0, 80.0);
    settle(&mut rt);
    assert_eq!(opacity(&rt, &bar), 0.0, "on the layer, beside the video");
    over(&mut rt, "viewer-image");
    assert_eq!(opacity(&rt, &bar), 1.0, "on the video");
    away(&mut rt);
    over(&mut rt, &bar);
    assert_eq!(opacity(&rt, &bar), 1.0, "on the bar");
}

#[test]
fn a_hidden_bar_takes_no_clicks() {
    let (mut rt, _players) = tall();
    play(&mut rt, VIDEO);
    away(&mut rt);
    let r = rect(&rt, &id("sound"));
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    assert!(!topmost_in(&rt, x, y, &id("controls")));
    over(&mut rt, &format!("preview-{VIDEO}"));
    assert!(topmost_in(&rt, x, y, &id("controls")));
}

#[test]
fn the_ring_animates_only_while_loading() {
    let (mut rt, _players) = tall();
    let pane = Pane::CHANNEL;
    let video = key(&rt, pane, VIDEO);
    let ring = id("ring");
    let spins = |rt: &Runtime<State>| info(rt, &ring).is_some_and(|e| e.loop_phase.is_some());
    assert!(!spins(&rt), "idle");
    rt.state.toggle_clip(pane, &video);
    rt.invalidate();
    step(&mut rt, 1.0 / 60.0);
    step(&mut rt, 0.2);
    assert!(spins(&rt), "loading");
    let at = info(&rt, &ring).unwrap().loop_phase;
    step(&mut rt, 0.1);
    assert_ne!(info(&rt, &ring).unwrap().loop_phase, at);
    wait(&mut rt, "the clip", |s| {
        s.clip_view(pane, &video).phase == ClipPhase::Playing
    });
    assert!(!spins(&rt), "playing");
    assert!(!has_key(&rt, &ring));
}

/// The big button gives way to the bar, and takes over again when the clip ends.
#[test]
fn focus_moves_with_the_play_button() {
    let (mut rt, players) = tall();
    let video = key(&rt, Pane::CHANNEL, VIDEO);
    focus(&mut rt, &id("big"));
    // Space: on macOS Return is not a button's key.
    press(&mut rt, Key::Text(" ".into()), Mods::NONE);
    assert_eq!(focused_key(&rt), Some(id("big")), "loading");
    wait(&mut rt, "the clip", |s| {
        s.clip_view(Pane::CHANNEL, &video).phase == ClipPhase::Playing
    });
    assert_eq!(focused_key(&rt), Some(id("play")));
    player(&players, 0).borrow_mut().state = PlayerState::Ended;
    settle(&mut rt);
    assert_eq!(focused_key(&rt), Some(id("big")));
    // Without the focus on the button, nothing takes it.
    focus(&mut rt, &format!("clip-play-{VOICE}"));
    play(&mut rt, VIDEO);
    assert_eq!(focused_key(&rt), Some(format!("clip-play-{VOICE}")));
    player(&players, 1).borrow_mut().state = PlayerState::Ended;
    settle(&mut rt);
    assert_eq!(focused_key(&rt), Some(format!("clip-play-{VOICE}")));
}

fn space(rt: &mut Runtime<State>) {
    press(rt, Key::Text(" ".into()), Mods::NONE);
    settle(rt);
}

#[test]
fn space_in_the_large_view_toggles_play() {
    let (mut rt, players, video) = open_large();
    // On Play itself: once, not twice.
    space(&mut rt);
    assert_eq!(phase(&rt, &video), ClipPhase::Paused);
    // After a click on the video too.
    rt.click("viewer-image");
    settle(&mut rt);
    assert_eq!(focused_key(&rt), Some(large("play")));
    assert_eq!(phase(&rt, &video), ClipPhase::Playing);
    space(&mut rt);
    assert_eq!(phase(&rt, &video), ClipPhase::Paused);
    focus(&mut rt, &large("seek"));
    space(&mut rt);
    assert_eq!(phase(&rt, &video), ClipPhase::Playing);
    // Another button keeps Space for itself.
    focus(&mut rt, &large("sound"));
    space(&mut rt);
    assert_eq!(phase(&rt, &video), ClipPhase::Playing);
    assert!(player(&players, 0).borrow().muted);
    assert_eq!(rt.state.viewer_file(), Some(VIDEO));
    assert_eq!(
        count(&rt, |c| matches!(
            c,
            Command::Files(FilesCommand::Download { .. })
        )),
        0,
        "nothing else was pressed"
    );
}
