//! The clips tests' rig: the demo's clips in #help-desk, with a fake player in place of the
//! platform's.
#![allow(dead_code)]

use crate::support::{clean_demo_media, count, info, settle, step, wait};
use rune::{Env, PlayerState, Runtime};
use rusty_slack::ui::{self, ClipPhase, ClipPlayer, ClipView, Pane, State};
use slack_core::{ClipKey, ClipKind, ClipLoad, ClipLoadState, Command, MessageRow, ViewState};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

pub const HELP_DESK: &str = "CDEMOHLP";
pub const VIDEO: &str = "FDEMOCLIP1";
pub const VOICE: &str = "FDEMOCLIP2";
pub const MP3: &str = "FDEMOCLIP3";
/// A video with no length and no poster.
pub const CAMERA: &str = "FDEMOCLIP4";
/// A phone's recording.
pub const PORTRAIT: &str = "FDEMOCLIP6";
/// In the video's thread.
pub const REPLY: &str = "FDEMOCLIP5";

/// What one fake player was told, and what it says.
pub struct Made {
    pub kind: ClipKind,
    pub calls: Vec<String>,
    pub state: PlayerState,
    pub time: f64,
    pub duration: Option<f64>,
    pub rate: f32,
    pub muted: bool,
    pub dropped: bool,
    /// What it plays, and whether that file was still there as it was dropped.
    pub path: PathBuf,
    pub file_at_drop: bool,
}

thread_local! {
    /// The players made from now on are of a video no element draws: they stay loading.
    pub static UNDRAWN: Cell<bool> = const { Cell::new(false) };
    static LAST: RefCell<Option<Rc<RefCell<Made>>>> = const { RefCell::new(None) };
}

pub struct Fake(Rc<RefCell<Made>>);

impl Fake {
    fn call(&self, what: &str) {
        self.0.borrow_mut().calls.push(what.to_string());
    }
}

impl ClipPlayer for Fake {
    fn play(&self) {
        self.call("play");
        // A platform player tells its state only once an element drew it.
        let mut made = self.0.borrow_mut();
        if !UNDRAWN.get() && !matches!(made.state, PlayerState::Failed(_)) {
            made.state = PlayerState::Playing;
        }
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
        made.file_at_drop = made.path.exists();
    }
}

pub type Players = Rc<RefCell<Vec<Rc<RefCell<Made>>>>>;

/// Both demo workspaces, #help-desk open with its clips, and the players made so far.
pub fn rig() -> (Runtime<State>, Players) {
    rig_sized((1200.0, 800.0))
}

pub fn rig_sized(size: (f32, f32)) -> (Runtime<State>, Players) {
    // Download is disabled without a downloads folder; nothing is saved there.
    let downloads = std::path::PathBuf::from("/nonexistent/clips-downloads");
    let mut state = State::demo(None, false, chrono_tz::Tz::UTC, Some(downloads));
    let players = fake_players(&mut state);
    (start(state, size), players)
}

/// Puts fake players in `state`, and returns the ones made from now on.
pub fn fake_players(state: &mut State) -> Players {
    let players = Players::default();
    let made = players.clone();
    state.set_clip_players(Box::new(move |path: &Path, kind| {
        let player = Rc::new(RefCell::new(Made {
            kind,
            calls: Vec::new(),
            state: PlayerState::Loading,
            time: 0.0,
            duration: None,
            rate: 1.0,
            muted: false,
            dropped: false,
            path: path.to_path_buf(),
            file_at_drop: false,
        }));
        made.borrow_mut().push(player.clone());
        LAST.set(Some(player.clone()));
        Box::new(Fake(player)) as Box<dyn ClipPlayer>
    }));
    players
}

/// The rig with `state`'s own players.
pub fn start(mut state: State, size: (f32, f32)) -> Runtime<State> {
    clean_demo_media();
    state.record_commands();
    let mut rt = Runtime::new(state, ui::view, size, Env::new(true, 1.0));
    rt.on_key = Some(ui::on_key);
    rt.frame(0.0);
    rt.poll = Some(ui::poll);
    wait(&mut rt, "sections", |s| !s.view_state().sections.is_empty());
    open(&mut rt, HELP_DESK);
    rt
}

pub fn open(rt: &mut Runtime<State>, channel: &str) {
    rt.state.notification_clicked(channel, None);
    wait(rt, "the channel", |s| {
        let v = s.view_state();
        v.selected.as_deref() == Some(channel) && !v.messages.is_empty()
    });
}

pub fn open_thread(rt: &mut Runtime<State>) {
    let ts = key(rt, Pane::CHANNEL, VIDEO).ts;
    rt.state.notification_clicked(HELP_DESK, Some(&ts));
    wait(rt, "the thread", |s| {
        s.view_state()
            .thread
            .as_ref()
            .is_some_and(|t| t.rows.len() == 2)
    });
}

pub fn key(rt: &Runtime<State>, pane: Pane, file: &str) -> ClipKey {
    let v = rt.state.view_state();
    let rows = match pane.slot {
        ui::Slot::Channel => &v.messages,
        ui::Slot::Thread => &v.thread.as_ref().expect("a thread").rows,
        ui::Slot::Card(_) => unreachable!("a card has no clip player"),
    };
    let has = |m: &&Arc<MessageRow>| m.files.iter().any(|f| f.id == file);
    ClipKey {
        channel: HELP_DESK.into(),
        ts: rows.iter().find(has).expect("the clip").ts.clone(),
        file_id: file.into(),
    }
}

pub fn view(rt: &Runtime<State>, pane: Pane, key: &ClipKey) -> ClipView {
    rt.state.clip_view(pane, key)
}

/// Presses play and waits for core's file and the player; a drawn video starts, as a sound
/// does by itself.
pub fn play_in(rt: &mut Runtime<State>, pane: Pane, file: &str) -> ClipKey {
    let key = key(rt, pane, file);
    rt.state.toggle_clip(pane, &key);
    wait(rt, "the clip", |s| {
        s.clip_view(pane, &key).phase == ClipPhase::Playing
    });
    let made = LAST.with_borrow(|p| p.clone()).expect("a player");
    if !UNDRAWN.get() && made.borrow().kind == ClipKind::Video {
        start_moving(rt, &made);
    }
    key
}

pub fn play(rt: &mut Runtime<State>, file: &str) -> ClipKey {
    play_in(rt, Pane::CHANNEL, file)
}

pub fn run(rt: &mut Runtime<State>, seconds: f64) {
    for _ in 0..(seconds / 0.05).round() as usize {
        step(rt, 0.05);
    }
}

pub fn player(players: &Players, n: usize) -> Rc<RefCell<Made>> {
    players.borrow()[n].clone()
}

pub fn loads(rt: &Runtime<State>) -> usize {
    count(rt, |c| matches!(c, Command::LoadClip(_)))
}

pub fn cancels(rt: &Runtime<State>, key: &ClipKey) -> usize {
    count(rt, |c| *c == Command::CancelClip(key.clone()))
}

/// The player was paused, then freed, and its file given back.
pub fn assert_stopped(rt: &Runtime<State>, players: &Players, key: &ClipKey) {
    let made = player(players, 0);
    let made = made.borrow();
    assert!(made.dropped, "{:?}", made.calls);
    assert_eq!(&made.calls[made.calls.len() - 2..], ["pause", "drop"]);
    assert_eq!(cancels(rt, key), 1);
}

pub fn publish(rt: &mut Runtime<State>, change: impl FnOnce(&mut ViewState)) {
    let mut v = rt.state.view_state().clone();
    change(&mut v);
    rt.state.publish_view(Arc::new(v));
    rt.invalidate();
    rt.frame(1.0 / 60.0);
}

/// Core's answer to the last load of `key`, newer than any it gave.
pub fn answer(rt: &mut Runtime<State>, key: &ClipKey, state: ClipLoadState) {
    let key = key.clone();
    publish(rt, |v| {
        let seq = 1000 + v.clip_load.as_ref().map_or(0, |l| l.seq);
        v.clip_load = Some(ClipLoad { key, state, seq });
    });
}

pub fn other_channel(rt: &Runtime<State>) -> String {
    let rows = rt.state.view_state().sections.iter().flat_map(|s| &s.rows);
    let other = rows.into_iter().find(|r| r.id != HELP_DESK);
    other.expect("another channel").id.clone()
}

/// Tall enough that every clip of #help-desk is drawn.
pub fn tall() -> (Runtime<State>, Players) {
    rig_sized((1200.0, 1800.0))
}

pub fn rect(rt: &Runtime<State>, k: &str) -> [f32; 4] {
    info(rt, k).unwrap_or_else(|| panic!("{k} not shown")).rect
}

/// The names of the controls inside the element keyed `root`, sorted.
pub fn controls(rt: &Runtime<State>, root: &str) -> Vec<String> {
    let all = rt.elements();
    let root = info(rt, root).unwrap_or_else(|| panic!("{root} not shown"));
    let inside = format!("{}/", root.path);
    let mut names: Vec<String> = all
        .into_iter()
        .filter(|e| !e.exiting && e.path.starts_with(&inside))
        // The video itself: pointer only, hidden from assistive technology.
        .filter(|e| {
            !e.key
                .as_deref()
                .is_some_and(|k| k.starts_with("clip-frame-"))
        })
        .filter(|e| e.focusable || ["button", "slider", "progressbar"].contains(&e.role))
        .map(|e| e.accessible_name.unwrap_or_default())
        .collect();
    names.sort();
    names
}

pub fn redraw(rt: &mut Runtime<State>) {
    rt.invalidate();
    settle(rt);
}

/// Player `n`'s own time moves on: it has started.
pub fn moves(rt: &mut Runtime<State>, players: &Players, n: usize) {
    start_moving(rt, &player(players, n));
}

fn start_moving(rt: &mut Runtime<State>, made: &Rc<RefCell<Made>>) {
    made.borrow_mut().time += 0.1;
    redraw(rt);
}
