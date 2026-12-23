//! The one clip that plays: its player, what it keeps of clips it played, and what stops it.
//! Nothing here draws.

use super::files::fallback_key;
use super::motion::Motion;
use super::{Pane, State, pane_info};
use rune::{Player, PlayerState, Tx, WakeKey, Waker};
use slack_core::clip::{SEEK_STEP, clip_of, clip_still_shown, next_speed};
use slack_core::{ClipKey, ClipKind, ClipLoadState, Command, FILES_FOLD_ID, Status, ViewState};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

/// Wakes the UI while a clip plays, so its position moves.
const TICK: WakeKey = WakeKey::new(2);
/// A drag this close to the end holds the player, in seconds: it would end the clip.
const DRAG_HOLD: f64 = 0.25;
/// A video has started once its time is this far on, in seconds: a seek may land a frame off.
const STARTED: f64 = 0.05;

/// What the player needs of a platform player: [`Player`], or a test's fake.
pub trait ClipPlayer {
    fn play(&self);
    fn pause(&self);
    fn seek(&self, seconds: f64);
    fn set_rate(&self, rate: f32);
    fn set_muted(&self, muted: bool);
    fn state(&self) -> PlayerState;
    /// A video's moves only while an element draws it.
    fn time(&self) -> f64;
    fn duration(&self) -> Option<f64>;
    /// A video's size in px, once known.
    fn natural_size(&self) -> Option<(u32, u32)> {
        None
    }
    fn set_waker(&self, _: Waker) {}
    /// What `El::video` draws.
    fn handle(&self) -> Option<Player> {
        None
    }
}

impl ClipPlayer for Player {
    fn play(&self) {
        Player::play(self);
    }
    fn pause(&self) {
        Player::pause(self);
    }
    fn seek(&self, seconds: f64) {
        Player::seek(self, seconds);
    }
    fn set_rate(&self, rate: f32) {
        Player::set_rate(self, rate);
    }
    fn set_muted(&self, muted: bool) {
        Player::set_muted(self, muted);
    }
    fn state(&self) -> PlayerState {
        Player::state(self)
    }
    fn time(&self) -> f64 {
        Player::time(self)
    }
    fn duration(&self) -> Option<f64> {
        Player::duration(self)
    }
    fn natural_size(&self) -> Option<(u32, u32)> {
        Player::natural_size(self)
    }
    fn set_waker(&self, waker: Waker) {
        Player::set_waker(self, waker);
    }
    fn handle(&self) -> Option<Player> {
        Some(self.clone())
    }
}

/// Makes the player of a clip's file.
pub type ClipPlayers = Box<dyn Fn(&Path, ClipKind) -> Box<dyn ClipPlayer>>;

fn platform_player(path: &Path, kind: ClipKind) -> Box<dyn ClipPlayer> {
    Box::new(match kind {
        ClipKind::Video => Player::file(path),
        ClipKind::Audio => Player::audio(path.to_path_buf()),
    })
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ClipPhase {
    /// Not playing: the poster, at `position` when it was stopped part way.
    #[default]
    Idle,
    Loading,
    Playing,
    Paused,
    CantPlay,
}

/// What the controls of one clip in one pane show.
pub struct ClipView {
    pub phase: ClipPhase,
    /// Seconds.
    pub position: f64,
    /// Seconds, once a player told; until then the row's is the one to show.
    pub duration: Option<f64>,
    pub speed: f64,
    pub muted: bool,
    /// Only for the clip that plays or is paused: what a video draws.
    pub player: Option<Player>,
}

/// What a clip keeps without a player, until its channel changes.
#[derive(Clone, Copy)]
struct Kept {
    position: f64,
    duration: Option<f64>,
    speed: f64,
    muted: bool,
    cant_play: bool,
}

impl Default for Kept {
    fn default() -> Kept {
        Kept {
            position: 0.0,
            duration: None,
            speed: 1.0,
            muted: false,
            cant_play: false,
        }
    }
}

impl Kept {
    fn seek(&mut self, seconds: f64) {
        // `max` reads NaN as 0.
        let to = seconds.max(0.0);
        self.position = self.duration.map_or(to, |d| to.min(d));
    }
}

/// A clip in one pane of one workspace.
#[derive(Clone, PartialEq, Eq, Hash)]
struct At {
    team: String,
    pane: Pane,
    key: ClipKey,
}

struct Playing {
    at: At,
    /// The thread's root, for a clip in the thread pane.
    thread: Option<String>,
    kind: ClipKind,
    /// `None` while core loads the file.
    player: Option<Box<dyn ClipPlayer>>,
    paused: bool,
    read: Read,
    /// Paused by a drag at the end, until let go.
    held: bool,
    kept: Kept,
    /// The load core showed when this one was asked: its answer is not ours.
    seen: Option<u64>,
    /// The clock at the last read, while it runs.
    clock: Option<f64>,
}

/// What was last read of the player's time.
#[derive(Default)]
struct Read {
    time: f64,
    /// Set until the player runs, to the time its own has to pass. A video's stands still
    /// while no element draws it, and for up to seconds after a play or a seek.
    waiting: Option<f64>,
}

impl Read {
    /// After a play or a seek: waits for the time to move from where it is now.
    fn wait(&mut self, player: &dyn ClipPlayer) {
        self.time = player.time();
        self.waiting = Some(self.time);
    }
}

impl Playing {
    /// The player's own position once it moved, else the one kept by the clock.
    fn position(&self) -> f64 {
        let moved = self.player.as_ref().map(|p| p.time());
        moved
            .filter(|t| *t != self.read.time)
            .unwrap_or(self.kept.position)
    }

    /// Reads the player at `clock`. The time of a video scrolled away stands still while it
    /// plays: its position then follows the clock and the speed.
    fn advance(&mut self, clock: f64) {
        let Some(player) = &self.player else { return };
        self.kept.duration = player.duration().or(self.kept.duration);
        let time = player.time();
        let moved = time != self.read.time;
        if let Some(from) = self.read.waiting {
            let started = match self.kind {
                ClipKind::Video => time > from + STARTED,
                ClipKind::Audio => moved || player.state() == PlayerState::Playing,
            };
            self.read.waiting = (!started).then(|| from.min(time));
        }
        let running = self.runs();
        if moved {
            self.read.time = time;
            self.kept.position = time;
        } else if self.kind == ClipKind::Video
            && running
            && let Some(before) = self.clock
        {
            let by = (clock - before) * self.kept.speed;
            self.kept.seek(self.kept.position + by);
        }
        self.clock = running.then_some(clock);
    }

    /// Whether the clip is under way, so the clock ticks.
    fn runs(&self) -> bool {
        self.read.waiting.is_none() && !self.paused && !self.held
    }

    fn at_end(&self) -> bool {
        self.kept.duration.is_some_and(|d| self.kept.position >= d)
    }

    /// How the clip ended by itself, if it did: `Some(true)` for one that cannot play.
    fn over(&self) -> Option<bool> {
        let player = self.player.as_ref()?;
        let at_end = self.kind == ClipKind::Video && self.runs() && self.at_end();
        match player.state() {
            PlayerState::Failed(_) => Some(true),
            _ if self.held => None,
            PlayerState::Ended => Some(false),
            _ => at_end.then_some(false),
        }
    }
}

impl Clips {
    /// The focus on the video's inline button `from` of `at` goes to `to`, which takes its
    /// place.
    fn move_focus(&mut self, at: &At, from: &str, to: &str) {
        let id = |part| video_key(false, at.pane, part, &at.key.file_id);
        if let Some(f) = self.focused.as_ref().filter(|f| f.key == id(from)) {
            self.focus_next = Some((id(to), f.ring));
        }
    }
}

/// Whether the clip `key` of `pane` is no longer there to play or show.
pub(super) fn gone(view: &ViewState, pane: Pane, thread: Option<&str>, key: &ClipKey) -> bool {
    let signed_out = matches!(view.status, Status::SignedOut { .. } | Status::NoSession);
    let covered = pane == Pane::Channel && (view.view.is_some() || view.search.is_some());
    signed_out || covered || !clip_still_shown(view, thread, key)
}

/// The key of control `part` of the video `file_id`, in the large view or inline in `pane`.
pub(super) fn video_key(large: bool, pane: Pane, part: &str, file_id: &str) -> String {
    let place = if large { "viewer-" } else { pane.prefix() };
    format!("{place}clip-{part}-{file_id}")
}

/// What a video's fold is kept under. Each video folds on its own.
pub(super) fn fold_key(ts: &str, file_id: &str) -> String {
    format!("{ts}|{FILES_FOLD_ID}-{file_id}")
}

struct Focus {
    at: At,
    key: String,
    ring: bool,
}

#[derive(Clone, Copy)]
struct Drawn {
    clock: f64,
    position: f64,
    duration: Option<f64>,
    loaded: bool,
}

/// The app's one player, across all workspaces.
pub(super) struct Clips {
    playing: Option<Playing>,
    kept: HashMap<At, Kept>,
    players: ClipPlayers,
    /// The clock of the next tick, while one is armed.
    tick: Option<f64>,
    /// The clip control that has the keyboard focus.
    focused: Option<Focus>,
    /// A control to focus at the next frame, in place of the one that goes: its key, and
    /// whether the ring shows.
    focus_next: Option<(String, bool)>,
    /// What the last redraw showed.
    drawn: Option<Drawn>,
}

impl Default for Clips {
    fn default() -> Clips {
        Clips {
            playing: None,
            kept: HashMap::new(),
            players: Box::new(platform_player),
            tick: None,
            focused: None,
            focus_next: None,
            drawn: None,
        }
    }
}

impl State {
    /// What the controls of clip `key` in `pane` show.
    pub fn clip_view(&self, pane: Pane, key: &ClipKey) -> ClipView {
        let at = self.clip_at(pane, key);
        let playing = self.clips.playing.as_ref().filter(|p| p.at == at);
        let (phase, kept, position) = match playing {
            Some(p) => {
                let phase = match (&p.player, p.paused) {
                    (None, _) => ClipPhase::Loading,
                    (Some(_), true) => ClipPhase::Paused,
                    (Some(_), false) => ClipPhase::Playing,
                };
                (phase, p.kept, p.position())
            }
            None => {
                let kept = self.clips.kept.get(&at).copied().unwrap_or_default();
                let phase = if kept.cant_play {
                    ClipPhase::CantPlay
                } else {
                    ClipPhase::Idle
                };
                (phase, kept, kept.position)
            }
        };
        ClipView {
            phase,
            position,
            duration: kept.duration,
            speed: kept.speed,
            muted: kept.muted,
            player: playing.and_then(|p| p.player.as_ref()?.handle()),
        }
    }

    /// The play button of clip `key` in `pane`: pauses or resumes it, else stops whatever
    /// plays and loads this one.
    pub fn toggle_clip(&mut self, pane: Pane, key: &ClipKey) {
        let at = self.clip_at(pane, key);
        if let Some(p) = self.clips.playing.as_mut().filter(|p| p.at == at) {
            // While it loads there is nothing to pause or resume.
            let at_end = p.at_end();
            let Some(player) = &p.player else { return };
            p.paused = !p.paused;
            p.held = false;
            p.clock = None;
            if !p.paused && at_end {
                p.kept.position = 0.0;
                player.seek(0.0);
            }
            if p.paused {
                player.pause();
            } else {
                player.play();
                p.read.wait(player.as_ref());
            }
            return;
        }
        let Some(info) = pane_info(&self.view, pane).filter(|i| i.channel == key.channel) else {
            return;
        };
        let Some(clip) = clip_of(info.rows, &key.ts, &key.file_id) else {
            return;
        };
        let (kind, duration) = (clip.kind, clip.duration);
        let thread = info.thread_ts.map(str::to_string);
        if self.clips.kept.get(&at).is_some_and(|k| k.cant_play) {
            return;
        }
        self.free_clip();
        let mut kept = self.clips.kept.get(&at).copied().unwrap_or_default();
        kept.duration = kept.duration.or(duration);
        if kept.duration.is_some_and(|d| kept.position >= d) {
            kept.position = 0.0;
        }
        self.clips.playing = Some(Playing {
            at,
            thread,
            kind,
            player: None,
            paused: false,
            held: false,
            kept,
            seen: self.view.clip_load.as_ref().map(|l| l.seq),
            read: Read::default(),
            clock: None,
        });
        self.command(Command::LoadClip(key.clone()));
    }

    /// The round play button: one that shows the loading ring stops the load.
    pub(super) fn press_clip(&mut self, pane: Pane, key: &ClipKey) {
        let at = self.clip_at(pane, key);
        let playing = self.clips.playing.as_ref();
        if playing.is_some_and(|p| p.at == at && p.player.is_none()) {
            self.free_clip();
        } else {
            self.toggle_clip(pane, key);
        }
    }

    /// Pauses the clip that plays; one still loading is given up.
    pub fn pause_clip(&mut self) {
        let Some(p) = self.clips.playing.as_mut() else {
            return;
        };
        match &p.player {
            Some(player) => {
                player.pause();
                p.paused = true;
                p.held = false;
                p.clock = None;
            }
            None => self.free_clip(),
        }
    }

    /// The video folded away under `fold` pauses.
    pub(super) fn pause_folded_clip(&mut self, fold: &str) {
        let playing = self.clips.playing.as_ref();
        if playing.is_some_and(|p| fold_key(&p.at.key.ts, &p.at.key.file_id) == fold) {
            self.pause_clip();
        }
    }

    /// A playing video that `/collapse` or the setting just folded away pauses.
    pub(super) fn pause_collapsed_clip(&mut self) {
        let playing = self.clips.playing.as_ref();
        let Some(p) = playing.filter(|p| p.at.team == self.view.team_id) else {
            return;
        };
        let fold = fold_key(&p.at.key.ts, &p.at.key.file_id);
        if p.kind == ClipKind::Video && self.is_folded(&fold, p.at.pane) {
            self.pause_folded_clip(&fold);
        }
    }

    /// Moves clip `key` to `seconds`, within its length; it need not be the one playing.
    pub fn seek_clip(&mut self, pane: Pane, key: &ClipKey, seconds: f64) {
        let length = pane_info(&self.view, pane)
            .and_then(|i| clip_of(i.rows, &key.ts, &key.file_id)?.duration);
        self.with_clip(pane, key, |kept, playing| {
            kept.duration = kept.duration.or(length);
            kept.seek(seconds);
            if let Some((player, read)) = playing {
                player.seek(kept.position);
                read.wait(player);
            }
        });
    }

    /// The pointer dragging the position bar of clip `key` is at `seconds`. Near the end the
    /// player is held, so the clip does not end, and its bar go, under the pointer.
    pub(super) fn drag_clip(&mut self, pane: Pane, key: &ClipKey, seconds: f64) {
        let at = self.clip_at(pane, key);
        if let Some(p) = self.clips.playing.as_mut().filter(|p| p.at == at)
            && let Some(player) = &p.player
            && !p.paused
        {
            let hold = p.kept.duration.is_some_and(|d| seconds >= d - DRAG_HOLD);
            if hold && !p.held {
                player.pause();
            } else if !hold && p.held {
                player.play();
                p.read.wait(player.as_ref());
            }
            p.held = hold;
        }
        self.seek_clip(pane, key, seconds);
    }

    /// The drag is let go: a held player plays on, to its end.
    pub(super) fn end_clip_drag(&mut self) {
        if let Some(p) = self.clips.playing.as_mut()
            && std::mem::take(&mut p.held)
            && let Some(player) = &p.player
        {
            player.play();
            p.read.wait(player.as_ref());
        }
    }

    /// Left or Right on the position bar.
    pub fn step_clip(&mut self, pane: Pane, key: &ClipKey, forward: bool) {
        let step = if forward { SEEK_STEP } else { -SEEK_STEP };
        let from = self.clip_view(pane, key).position;
        self.seek_clip(pane, key, from + step);
    }

    /// 1, 1.5, 2, then 1 again.
    pub fn next_clip_speed(&mut self, pane: Pane, key: &ClipKey) {
        self.with_clip(pane, key, |kept, playing| {
            kept.speed = next_speed(kept.speed);
            if let Some((player, _)) = playing {
                player.set_rate(kept.speed as f32);
            }
        });
    }

    pub fn toggle_clip_sound(&mut self, pane: Pane, key: &ClipKey) {
        self.with_clip(pane, key, |kept, playing| {
            kept.muted = !kept.muted;
            if let Some((player, _)) = playing {
                player.set_muted(kept.muted);
            }
        });
    }

    /// Something takes the clip away: its large view closes and it stops.
    pub fn stop_clip(&mut self) {
        self.close_clip_viewer();
        self.free_clip();
    }

    /// Stops the clip that plays or loads: pauses it, frees its player, then gives the file
    /// back to core. Its position and speed stay, and so does a large view of it.
    pub(super) fn free_clip(&mut self) {
        let Some(mut p) = self.clips.playing.take() else {
            return;
        };
        p.kept.position = p.position();
        if let Some(player) = p.player.take() {
            // Paused first: a fading element may still hold the player.
            player.pause();
        }
        let core = self
            .workspaces
            .iter()
            .position(|w| w.view.team_id == p.at.team);
        if let Some(i) = core {
            let key = p.at.key.clone();
            self.at(i, |s| s.command(Command::CancelClip(key)));
        }
        self.clips.kept.insert(p.at, p.kept);
    }

    /// Stops a clip of the channel's list: something else takes the list's place.
    pub(super) fn stop_channel_clip(&mut self) {
        let playing = self.clips.playing.as_ref();
        if playing.is_some_and(|p| p.at.pane == Pane::Channel) {
            self.stop_clip();
        }
    }

    /// `team`'s channel changed, or the workspace goes: its clip stops and none is remembered.
    pub(super) fn forget_clips(&mut self, team: &str) {
        // The large view may show a clip that ended.
        if self.view.team_id == team {
            self.close_clip_viewer();
        }
        let playing = self.clips.playing.as_ref();
        if playing.is_some_and(|p| p.at.team == team) {
            self.stop_clip();
        }
        self.clips.kept.retain(|at, _| at.team != team);
    }

    /// Called after a workspace's view was taken, with that workspace the active one: stops a
    /// clip that is no longer shown, and follows core's load of it.
    pub(super) fn clip_view_taken(&mut self) {
        let view = self.view.clone();
        self.clip_viewer_view_taken(&view);
        let Some(p) = self
            .clips
            .playing
            .as_ref()
            .filter(|p| p.at.team == view.team_id)
        else {
            return;
        };
        if gone(&view, p.at.pane, p.thread.as_deref(), &p.at.key) {
            self.stop_clip();
            return;
        }
        let answer = view
            .clip_load
            .as_ref()
            .filter(|l| l.key == p.at.key && Some(l.seq) != p.seen && p.player.is_none());
        match answer.map(|l| &l.state) {
            Some(ClipLoadState::Ready(path)) => self.start_player(path),
            Some(ClipLoadState::Failed) => {
                self.free_clip();
                let text = "Couldn't load the clip".to_string();
                self.command(Command::ShowToast { text });
            }
            Some(ClipLoadState::TooLarge) => self.cant_play(),
            Some(ClipLoadState::Loading) | None => {}
        }
    }

    fn start_player(&mut self, path: &Path) {
        let waker: Waker = Arc::new(self.wake());
        let Some(p) = self.clips.playing.as_mut() else {
            return;
        };
        let player = (self.clips.players)(path, p.kind);
        player.set_waker(waker);
        // A platform video starts muted.
        player.set_muted(p.kept.muted);
        player.set_rate(p.kept.speed as f32);
        if p.kept.position > 0.0 {
            player.seek(p.kept.position);
        }
        player.play();
        p.read.wait(player.as_ref());
        p.player = Some(player);
        // The big play button gives way to the bar's.
        if p.kind == ClipKind::Video {
            let at = p.at.clone();
            self.clips.move_focus(&at, "big", "play");
        }
    }

    fn cant_play(&mut self) {
        let Some(at) = self.clips.playing.as_ref().map(|p| p.at.clone()) else {
            return;
        };
        // Its controls give way to Download and Open.
        if let Some(f) = self.clips.focused.as_ref().filter(|f| f.at == at) {
            let channel = self.pane_channel(at.pane).unwrap_or_default();
            let key = fallback_key(self, channel, &at.key.ts, &at.key.file_id);
            self.clips.focus_next = Some((key, f.ring));
        }
        self.stop_clip();
        self.clips.kept.entry(at).or_default().cant_play = true;
    }

    /// Runs at every frame: reads the player, ends a clip that is over and arms the next tick
    /// while one plays. True when what the controls show moved.
    pub(super) fn clip_poll(&mut self, clock: f64, tx: &mut Tx) -> bool {
        if let Some(p) = self.clips.playing.as_mut() {
            p.advance(clock);
            let size = p.player.as_ref().and_then(|p| p.natural_size());
            let (at, over) = (p.at.clone(), p.over());
            self.fit_clip_viewer(at.pane, &at.key, size);
            match over {
                Some(true) => self.cant_play(),
                Some(false) => {
                    self.clips.move_focus(&at, "play", "big");
                    self.free_clip();
                    self.clips.kept.entry(at).or_default().position = 0.0;
                }
                None => {}
            }
        }
        if let Some((key, ring)) = self.clips.focus_next.take() {
            tx.focus(key, ring);
        }
        let playing = self.clips.playing.as_ref();
        let ticking = playing.is_some_and(Playing::runs);
        let tick = Motion::CLIP_TICK.as_secs_f64();
        let now = playing.map(|p| Drawn {
            clock,
            position: p.position(),
            duration: p.kept.duration,
            loaded: p.player.is_some(),
        });
        // While it plays, the position alone redraws once a tick: a drawn video's time moves
        // at every frame.
        let changed = match (self.clips.drawn, now) {
            (Some(last), Some(now)) => {
                (last.duration, last.loaded) != (now.duration, now.loaded)
                    || last.position != now.position
                        && (!ticking || clock >= last.clock + tick - 1e-6)
            }
            (None, None) => false,
            _ => true,
        };
        if changed {
            self.clips.drawn = now;
        }
        if ticking {
            let due = self.clips.tick.filter(|due| clock < *due);
            let due = due.unwrap_or_else(|| {
                let next = self.clips.drawn.map_or(clock, |d| d.clock) + tick;
                if next > clock { next } else { clock + tick }
            });
            self.clips.tick = Some(due);
            tx.wake_at_key(TICK, due);
        } else if self.clips.tick.take().is_some() {
            tx.cancel_wake(TICK);
        }
        changed
    }

    /// The control keyed `control` of clip `key` got or lost the keyboard focus.
    pub(super) fn clip_control_focus(
        &mut self,
        pane: Pane,
        key: &ClipKey,
        control: &str,
        focused: bool,
        ring: bool,
    ) {
        if focused {
            self.clips.focused = Some(Focus {
                at: self.clip_at(pane, key),
                key: control.to_string(),
                ring,
            });
        } else if self
            .clips
            .focused
            .as_ref()
            .is_some_and(|f| f.key == control)
        {
            self.clips.focused = None;
        }
    }

    /// Where the players come from. For tests: the platform's need a media backend.
    #[cfg(feature = "test-support")]
    pub fn set_clip_players(&mut self, players: ClipPlayers) {
        self.clips.players = players;
    }

    fn clip_at(&self, pane: Pane, key: &ClipKey) -> At {
        At {
            team: self.view.team_id.clone(),
            pane,
            key: key.clone(),
        }
    }

    /// Runs `f` on what clip `key` keeps, with its player and what was read of it while it
    /// has one.
    fn with_clip(
        &mut self,
        pane: Pane,
        key: &ClipKey,
        f: impl FnOnce(&mut Kept, Option<(&dyn ClipPlayer, &mut Read)>),
    ) {
        let at = self.clip_at(pane, key);
        match self.clips.playing.as_mut().filter(|p| p.at == at) {
            Some(p) => {
                p.kept.position = p.position();
                if let Some(player) = &p.player {
                    p.read.time = player.time();
                }
                let playing = p.player.as_deref().map(|player| (player, &mut p.read));
                f(&mut p.kept, playing);
            }
            None => f(self.clips.kept.entry(at).or_default(), None),
        }
    }
}
