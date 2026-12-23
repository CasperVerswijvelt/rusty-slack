//! The clip player's state and what stops it. Headless, on the demo's clips in #help-desk, with a
//! fake player in place of the platform's.

mod support;
use rune::{Key, Mods, PlayerState, Runtime};
use rusty_slack::ui::{self, ClipPhase, ClipPlayer, ClipView, Pane, State};
use slack_core::{
    ClipKey, ClipKind, ClipLoad, ClipLoadState, Command, MessageRow, Status, ViewState,
};
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use support::{count, has_key, launch, press, settle, step, wait};

const HELP_DESK: &str = "CDEMOHLP";
const VIDEO: &str = "FDEMOCLIP1";
const VOICE: &str = "FDEMOCLIP2";
const MP3: &str = "FDEMOCLIP3";
/// In the video's thread.
const REPLY: &str = "FDEMOCLIP5";

/// What one fake player was told, and what it says.
struct Made {
    kind: ClipKind,
    calls: Vec<String>,
    state: PlayerState,
    time: f64,
    duration: Option<f64>,
    rate: f32,
    muted: bool,
    dropped: bool,
}

struct Fake(Rc<RefCell<Made>>);

impl Fake {
    fn call(&self, what: &str) {
        self.0.borrow_mut().calls.push(what.to_string());
    }
}

impl ClipPlayer for Fake {
    fn play(&self) {
        self.call("play");
    }
    fn pause(&self) {
        self.call("pause");
    }
    fn seek(&self, seconds: f64) {
        self.call(&format!("seek {seconds:.0}"));
        self.0.borrow_mut().time = seconds;
    }
    fn set_rate(&self, rate: f32) {
        self.0.borrow_mut().rate = rate;
    }
    fn set_muted(&self, muted: bool) {
        self.0.borrow_mut().muted = muted;
    }
    fn state(&self) -> PlayerState {
        self.0.borrow().state.clone()
    }
    fn time(&self) -> f64 {
        self.0.borrow().time
    }
    fn duration(&self) -> Option<f64> {
        self.0.borrow().duration
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        let mut made = self.0.borrow_mut();
        made.calls.push("drop".to_string());
        made.dropped = true;
    }
}

type Players = Rc<RefCell<Vec<Rc<RefCell<Made>>>>>;

/// Both demo workspaces, #help-desk open with its clips, and the players made so far.
fn rig() -> (Runtime<State>, Players) {
    let players = Players::default();
    let made = players.clone();
    let mut state = State::demo(None, false, chrono_tz::Tz::UTC, None);
    state.record_commands();
    state.set_clip_players(Box::new(move |_: &Path, kind| {
        let player = Rc::new(RefCell::new(Made {
            kind,
            calls: Vec::new(),
            state: PlayerState::Ready,
            time: 0.0,
            duration: None,
            rate: 1.0,
            muted: false,
            dropped: false,
        }));
        made.borrow_mut().push(player.clone());
        Box::new(Fake(player)) as Box<dyn ClipPlayer>
    }));
    let mut rt = launch(state, true);
    rt.poll = Some(ui::poll);
    wait(&mut rt, "sections", |s| !s.view_state().sections.is_empty());
    open(&mut rt, HELP_DESK);
    (rt, players)
}

fn open(rt: &mut Runtime<State>, channel: &str) {
    rt.state.notification_clicked(channel, None);
    wait(rt, "the channel", |s| {
        let v = s.view_state();
        v.selected.as_deref() == Some(channel) && !v.messages.is_empty()
    });
}

fn open_thread(rt: &mut Runtime<State>) {
    let ts = key(rt, Pane::Channel, VIDEO).ts;
    rt.state.notification_clicked(HELP_DESK, Some(&ts));
    wait(rt, "the thread", |s| {
        s.view_state()
            .thread
            .as_ref()
            .is_some_and(|t| t.rows.len() == 2)
    });
}

fn key(rt: &Runtime<State>, pane: Pane, file: &str) -> ClipKey {
    let v = rt.state.view_state();
    let rows = match pane {
        Pane::Channel => &v.messages,
        Pane::Thread => &v.thread.as_ref().expect("a thread").rows,
    };
    let has = |m: &&Arc<MessageRow>| m.files.iter().any(|f| f.id == file);
    ClipKey {
        channel: HELP_DESK.into(),
        ts: rows.iter().find(has).expect("the clip").ts.clone(),
        file_id: file.into(),
    }
}

fn view(rt: &Runtime<State>, pane: Pane, key: &ClipKey) -> ClipView {
    rt.state.clip_view(pane, key)
}

/// Presses play and waits for core's file and the player.
fn play_in(rt: &mut Runtime<State>, pane: Pane, file: &str) -> ClipKey {
    let key = key(rt, pane, file);
    rt.state.toggle_clip(pane, &key);
    wait(rt, "the clip", |s| {
        s.clip_view(pane, &key).phase == ClipPhase::Playing
    });
    key
}

fn play(rt: &mut Runtime<State>, file: &str) -> ClipKey {
    play_in(rt, Pane::Channel, file)
}

fn run(rt: &mut Runtime<State>, seconds: f64) {
    for _ in 0..(seconds / 0.05).round() as usize {
        step(rt, 0.05);
    }
}

fn player(players: &Players, n: usize) -> Rc<RefCell<Made>> {
    players.borrow()[n].clone()
}

fn loads(rt: &Runtime<State>) -> usize {
    count(rt, |c| matches!(c, Command::LoadClip(_)))
}

fn cancels(rt: &Runtime<State>, key: &ClipKey) -> usize {
    count(rt, |c| *c == Command::CancelClip(key.clone()))
}

/// The player was paused, then freed, and its file given back.
fn assert_stopped(rt: &Runtime<State>, players: &Players, key: &ClipKey) {
    let made = player(players, 0);
    let made = made.borrow();
    assert!(made.dropped, "{:?}", made.calls);
    assert_eq!(&made.calls[made.calls.len() - 2..], ["pause", "drop"]);
    assert_eq!(cancels(rt, key), 1);
}

fn publish(rt: &mut Runtime<State>, change: impl FnOnce(&mut ViewState)) {
    let mut v = rt.state.view_state().clone();
    change(&mut v);
    rt.state.publish_view(Arc::new(v));
    rt.invalidate();
    rt.frame(1.0 / 60.0);
}

/// Core's answer to the last load of `key`, newer than any it gave.
fn answer(rt: &mut Runtime<State>, key: &ClipKey, state: ClipLoadState) {
    let key = key.clone();
    publish(rt, |v| {
        let seq = 1000 + v.clip_load.as_ref().map_or(0, |l| l.seq);
        v.clip_load = Some(ClipLoad { key, state, seq });
    });
}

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

fn other_channel(rt: &Runtime<State>) -> String {
    let rows = rt.state.view_state().sections.iter().flat_map(|s| &s.rows);
    let other = rows.into_iter().find(|r| r.id != HELP_DESK);
    other.expect("another channel").id.clone()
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
    publish(&mut rt, |v| v.messages.clear());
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
