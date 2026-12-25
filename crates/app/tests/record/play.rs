//! Playing a finished recording: the clip player on the file of the preview, with fake players.

use super::clip_rig::{self, Players, VOICE, player};
use super::*;
use rune::{PlayerState, PowerEvent};
use rusty_slack::ui::{ClipPhase, Pane};
use slack_core::ClipKind;

/// The demo's #help-desk, with its clips, recording on a fake microphone and fake players.
fn rig() -> (tempfile::TempDir, Runtime<State>, Players, PathBuf) {
    let (tmp, dir) = scratch();
    let (mut rt, players) = clip_rig::rig();
    set_recording(&mut rt.state, Box::new(FakeDevices::default()), &dir);
    ready(&mut rt);
    (tmp, rt, players, dir)
}

/// A recording of `seconds`, stopped: its preview shows.
fn record(rt: &mut Runtime<State>, seconds: f64) {
    click(rt, MIC);
    run(rt, seconds, 0.05);
    click(rt, STOP);
}

fn label(rt: &Runtime<State>, key: &str) -> String {
    info(rt, key).unwrap().accessible_name.unwrap_or_default()
}

fn calls(players: &Players, n: usize) -> Vec<String> {
    player(players, n).borrow().calls.clone()
}

fn dropped(players: &Players, n: usize) -> bool {
    player(players, n).borrow().dropped
}

#[test]
fn the_preview_plays_the_local_file_without_a_load() {
    let (_tmp, mut rt, players, dir) = rig();
    record(&mut rt, 2.5);
    click(&mut rt, PLAY);
    assert_eq!(players.borrow().len(), 1);
    let made = player(&players, 0);
    assert_eq!(made.borrow().kind, ClipKind::Audio);
    assert_eq!(made.borrow().path, files(&dir, "wav")[0]);
    assert_eq!(calls(&players, 0), ["play"]);
    assert_eq!(clip_rig::loads(&rt), 0);
    assert_eq!(label(&rt, PLAY), "Pause voice clip");
    // The time is the position while it plays, and the waveform seeks.
    player(&players, 0).borrow_mut().time = 2.0;
    clip_rig::redraw(&mut rt);
    assert!(has_text(&rt, "0:02"));
    let [x, y, w, h] = clip_rig::rect(&rt, SEEK);
    rt.pointer_move(x + w / 3.0, y + h / 2.0);
    rt.pointer_down(x + w / 3.0, y + h / 2.0);
    rt.pointer_up(x + w / 3.0, y + h / 2.0);
    settle(&mut rt);
    assert_eq!(calls(&players, 0).last().unwrap(), "seek 1");
    click(&mut rt, PLAY);
    assert_eq!(calls(&players, 0).last().unwrap(), "pause");
    assert_eq!(label(&rt, PLAY), "Play voice clip");
    // The end puts it back at the start.
    click(&mut rt, PLAY);
    player(&players, 0).borrow_mut().state = PlayerState::Ended;
    clip_rig::redraw(&mut rt);
    assert!(dropped(&players, 0));
    assert_eq!(label(&rt, PLAY), "Play voice clip");
    assert_eq!(label(&rt, SEEK), "Position, 0:00 of 0:03, voice clip");
    assert_eq!(clip_rig::loads(&rt), 0);
}

#[test]
fn focus_moves_from_stop_to_play() {
    for (key, code) in [
        (Key::Enter, PhysicalKeyCode::Enter),
        (Key::Text(" ".into()), PhysicalKeyCode::Space),
    ] {
        let (_tmp, mut rt, players, _) = rig();
        click(&mut rt, MIC);
        run(&mut rt, 1.0, 0.05);
        tab_to(&mut rt, STOP);
        press(&mut rt, key.clone(), Mods::NONE);
        settle(&mut rt);
        assert_eq!(focused_key(&rt).as_deref(), Some(PLAY));
        // The key held on plays nothing.
        repeat(&mut rt, key.clone(), code);
        repeat(&mut rt, key.clone(), code);
        assert!(players.borrow().is_empty());
        // A press of its own does.
        press(&mut rt, key, Mods::NONE);
        settle(&mut rt);
        assert_eq!(players.borrow().len(), 1);
    }
}

#[test]
fn discard_frees_the_player_before_the_file_goes() {
    let (_tmp, mut rt, players, dir) = rig();
    record(&mut rt, 2.0);
    click(&mut rt, PLAY);
    click(&mut rt, BIN);
    assert!(dropped(&players, 0));
    assert!(player(&players, 0).borrow().file_at_drop);
    assert_eq!(calls(&players, 0), ["play", "pause", "drop"]);
    assert!(files(&dir, "wav").is_empty());
}

#[test]
fn sign_out_frees_the_player_before_the_file_goes() {
    let (_tmp, mut rt, players, dir) = rig();
    record(&mut rt, 2.0);
    click(&mut rt, PLAY);
    let (teams, active) = rt.state.workspace_teams();
    click(&mut rt, &format!("workspace-tile-{}", teams[active]));
    click(&mut rt, "workspace-menu-signout");
    click(&mut rt, "sign-out-confirm-signout");
    assert!(dropped(&players, 0));
    assert!(player(&players, 0).borrow().file_at_drop);
    assert!(files(&dir, "wav").is_empty());
}

#[test]
fn starting_a_message_clip_pauses_the_preview() {
    let (_tmp, mut rt, players, dir) = rig();
    record(&mut rt, 2.0);
    click(&mut rt, PLAY);
    clip_rig::play(&mut rt, VOICE);
    assert!(calls(&players, 0).ends_with(&["pause".into(), "drop".into()]));
    assert_eq!(label(&rt, PLAY), "Play voice clip");
    assert_eq!(files(&dir, "wav").len(), 1);
    // And the other way round.
    click(&mut rt, PLAY);
    assert!(dropped(&players, 1));
    assert_eq!(label(&rt, PLAY), "Pause voice clip");
}

#[test]
fn recording_pauses_a_clip_and_nothing_plays_meanwhile() {
    let (_tmp, mut rt, players, _) = rig();
    let key = clip_rig::play(&mut rt, VOICE);
    click(&mut rt, MIC);
    assert_eq!(calls(&players, 0).last().unwrap(), "pause");
    let phase = |rt: &Runtime<State>| rt.state.clip_view(Pane::Channel, &key).phase;
    assert_eq!(phase(&rt), ClipPhase::Paused);
    let button = format!("clip-play-{VOICE}");
    assert!(disabled(&rt, &button));
    rt.state.toggle_clip(Pane::Channel, &key);
    settle(&mut rt);
    assert_eq!(phase(&rt), ClipPhase::Paused);
    assert_eq!(calls(&players, 0).last().unwrap(), "pause");
    assert_eq!(players.borrow().len(), 1);
    click(&mut rt, STOP);
    assert!(!disabled(&rt, &button));
}

#[test]
fn channel_switch_stops_preview_playback() {
    let (_tmp, mut rt, players, dir) = rig();
    record(&mut rt, 2.0);
    click(&mut rt, PLAY);
    let other = clip_rig::other_channel(&rt);
    clip_rig::open(&mut rt, &other);
    settle(&mut rt);
    assert!(dropped(&players, 0));
    assert_eq!(files(&dir, "wav").len(), 1, "the recording stays");
    clip_rig::open(&mut rt, clip_rig::HELP_DESK);
    settle(&mut rt);
    assert_eq!(label(&rt, PLAY), "Play voice clip");
}

#[test]
fn a_composer_hidden_without_a_view_change_stops_preview_playback() {
    let (_tmp, mut rt, players, dir) = rig();
    record(&mut rt, 2.0);
    click(&mut rt, PLAY);
    rt.update(|s, tx| ui::on_power(s, PowerEvent::ScreenLocked, tx));
    settle(&mut rt);
    assert!(dropped(&players, 0));
    assert_eq!(files(&dir, "wav").len(), 1);
}

#[test]
fn a_file_that_cannot_play_can_still_be_removed() {
    let (_tmp, mut rt, players, dir) = rig();
    record(&mut rt, 2.0);
    tab_to(&mut rt, PLAY);
    press(&mut rt, Key::Text(" ".into()), Mods::NONE);
    settle(&mut rt);
    player(&players, 0).borrow_mut().state = PlayerState::Failed(String::new());
    clip_rig::redraw(&mut rt);
    assert!(has_text(&rt, "Can't play this here"));
    assert!(!has_key(&rt, PLAY) && !has_key(&rt, SEEK));
    assert_eq!(focused_key(&rt).as_deref(), Some(PREVIEW), "not the bin");
    click(&mut rt, BIN);
    assert!(!has_text(&rt, "Can't play this here"));
    assert!(files(&dir, "wav").is_empty());
}

#[test]
fn a_restored_preview_takes_its_length_from_the_player() {
    let (_tmp, mut rt, _, dir) = rig();
    record(&mut rt, 2.0);
    // As after a crash: no length, no levels.
    let sidecar = files(&dir, "json").remove(0);
    let text = fs::read_to_string(&sidecar).unwrap();
    let mut json: serde_json::Value = serde_json::from_str(&text).unwrap();
    json["duration"] = 0.0.into();
    json["levels"] = serde_json::json!([]);
    fs::write(&sidecar, json.to_string()).unwrap();
    drop(rt);
    let (mut rt, players) = clip_rig::rig();
    set_recording(&mut rt.state, Box::new(FakeDevices::default()), &dir);
    ready(&mut rt);
    settle(&mut rt);
    assert!(has_text(&rt, "0:00"));
    click(&mut rt, PLAY);
    player(&players, 0).borrow_mut().duration = Some(7.0);
    clip_rig::redraw(&mut rt);
    click(&mut rt, PLAY);
    assert!(label(&rt, SEEK).contains("of 0:07"), "{}", label(&rt, SEEK));
}
