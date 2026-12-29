//! The one clip that plays: its player, what it keeps of clips it played, and what stops it.
//! Nothing here draws.

mod backend;
mod playing;
mod posters;

use backend::platform_player;
pub use backend::{ClipPlayer, ClipPlayers};
pub(super) use playing::Shown;
use playing::{Drawn, Kept, Playing, Read, Speeds};
use posters::Posters;

use super::files::fallback_key;
use super::motion::Motion;
use super::{Pane, Slot, State, WinId};
use rune::{Player, Tx, WakeKey, Waker};
use slack_core::clip::{ClipSpeed, SEEK_STEP, clip_of, clip_still_shown, next_speed};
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

/// What the player plays.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ClipSource {
    /// A message's clip, whose file core loads.
    Message(ClipKey),
    /// A composer's recording, by its id: its file is on disk.
    Recording(String),
}

impl ClipSource {
    fn message(&self) -> Option<&ClipKey> {
        match self {
            ClipSource::Message(key) => Some(key),
            ClipSource::Recording(_) => None,
        }
    }
}

/// A source in one pane of one workspace.
#[derive(Clone, PartialEq, Eq, Hash)]
struct At {
    team: String,
    pane: Pane,
    source: ClipSource,
}

impl Clips {
    /// The focus on the video's inline button `from` of `at` goes to `to`, which takes its
    /// place.
    fn move_focus(&mut self, at: &At, from: &str, to: &str) {
        let id = |part| control_key(false, at.pane, &at.source, part);
        if let Some(f) = self.focused.as_ref().filter(|f| f.key == id(from)) {
            self.focus_next = Some((at.pane.win, id(to), f.ring));
        }
    }
}

/// Whether the clip `key` of `pane` is no longer there to play or show.
pub(super) fn gone(view: &ViewState, pane: Pane, thread: Option<&str>, key: &ClipKey) -> bool {
    let signed_out = matches!(view.status, Status::SignedOut { .. } | Status::NoSession);
    let covered = !pane.is_thread() && (view.view.is_some() || view.search.is_some());
    signed_out || covered || !clip_still_shown(view, thread, key)
}

/// The key of control `part` of the video `file_id`, in the large view or inline in `pane`.
pub(super) fn video_key(large: bool, pane: Pane, part: &str, file_id: &str) -> String {
    let place = if large { "viewer-" } else { pane.prefix() };
    format!("{place}clip-{part}-{file_id}")
}

/// The key of control `part` of `source`: a recording's is in its composer only.
pub(super) fn control_key(large: bool, pane: Pane, source: &ClipSource, part: &str) -> String {
    match source {
        ClipSource::Message(key) => video_key(large, pane, part, &key.file_id),
        ClipSource::Recording(_) => format!("{}record-{part}", pane.prefix()),
    }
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

/// The app's one player, across all workspaces.
pub(super) struct Clips {
    playing: Option<Playing>,
    kept: HashMap<At, Kept>,
    speeds: Speeds,
    players: ClipPlayers,
    /// The still first frames of the video recordings on screen.
    posters: Posters,
    /// The clip control that has the keyboard focus.
    focused: Option<Focus>,
    /// A control to focus at the next frame of its window, in place of the one that goes: its
    /// key, and whether the ring shows.
    focus_next: Option<(WinId, String, bool)>,
}

impl Default for Clips {
    fn default() -> Clips {
        Clips {
            playing: None,
            kept: HashMap::new(),
            speeds: Speeds::default(),
            players: Box::new(platform_player),
            posters: Posters::default(),
            focused: None,
            focus_next: None,
        }
    }
}

impl State {
    /// What the controls of clip `key` in `pane` show.
    pub fn clip_view(&self, pane: Pane, key: &ClipKey) -> ClipView {
        self.source_view(pane, &ClipSource::Message(key.clone()))
    }

    pub(super) fn source_view(&self, pane: Pane, source: &ClipSource) -> ClipView {
        let at = self.clip_at(pane, source);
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
            // Only an audio card shows it.
            speed: kept
                .speed
                .or_else(|| self.clips.speeds.get(&at))
                .unwrap_or(self.default_rate(&at.source, ClipKind::Audio)),
            muted: kept.muted,
            player: playing.and_then(|p| p.player.as_ref()?.handle()),
        }
    }

    /// The play button of clip `key` in `pane`: pauses or resumes it, else stops whatever
    /// plays and loads this one. Nothing plays while the microphone is on: it would be
    /// recorded.
    pub fn toggle_clip(&mut self, pane: Pane, key: &ClipKey) {
        let at = self.clip_at(pane, &ClipSource::Message(key.clone()));
        if self.mic_busy() || self.toggle_playing(&at) {
            return;
        }
        let Some(info) = self.pane_info(pane).filter(|i| i.channel == key.channel) else {
            return;
        };
        let Some(clip) = clip_of(info.rows, &key.ts, &key.file_id) else {
            return;
        };
        let (kind, duration) = (clip.kind, clip.duration);
        let thread = info.thread_ts.map(str::to_string);
        if self.start_clip(at, thread, kind, duration) {
            self.command(Command::LoadClip(key.clone()));
        }
    }

    /// The play button of recording `id`: as a clip's, on its own file, which is there.
    fn toggle_recording(&mut self, pane: Pane, id: &str) {
        let at = self.clip_at(pane, &ClipSource::Recording(id.to_string()));
        if self.mic_busy() || self.toggle_playing(&at) {
            return;
        }
        let Some(path) = self.recording_file(id) else {
            return;
        };
        let duration = self.recording_length(id);
        if self.start_clip(at, None, self.recording_clip_kind(id), duration) {
            self.start_player(&path);
        }
    }

    /// Pauses or resumes `at` when it is the one under way.
    fn toggle_playing(&mut self, at: &At) -> bool {
        let Some(p) = self.clips.playing.as_mut().filter(|p| p.at == *at) else {
            return false;
        };
        // While it loads there is nothing to pause or resume.
        let at_end = p.at_end();
        let Some(player) = &p.player else { return true };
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
        true
    }

    /// Makes `at` the one under way, still without its player. False for one that cannot play.
    fn start_clip(
        &mut self,
        at: At,
        thread: Option<String>,
        kind: ClipKind,
        duration: Option<f64>,
    ) -> bool {
        if self.clips.kept.get(&at).is_some_and(|k| k.cant_play) {
            return false;
        }
        self.free_clip();
        let mut kept = self.clips.kept.get(&at).copied().unwrap_or_default();
        kept.duration = kept.duration.or(duration);
        kept.speed = kept.speed.or_else(|| self.clips.speeds.get(&at));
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
        true
    }

    /// The round play button: one that shows the loading ring stops the load.
    pub(super) fn press_clip(&mut self, pane: Pane, source: &ClipSource) {
        match source {
            ClipSource::Recording(id) => self.toggle_recording(pane, id),
            ClipSource::Message(key) => {
                let at = self.clip_at(pane, source);
                let playing = self.clips.playing.as_ref();
                if playing.is_some_and(|p| p.at == at && p.player.is_none()) {
                    self.free_clip();
                } else {
                    self.toggle_clip(pane, key);
                }
            }
        }
    }

    /// Recording `id` is about to go, or the workspace of `team`: its player is freed first.
    pub(super) fn free_recording(&mut self, gone: impl Fn(&str, &str) -> bool) {
        let playing = self.clips.playing.as_ref();
        if playing.is_some_and(
            |p| matches!(&p.at.source, ClipSource::Recording(id) if gone(&p.at.team, id)),
        ) {
            self.free_clip();
        }
    }

    /// The recording that plays or is paused, and its pane.
    pub(super) fn playing_recording(&self) -> Option<(Pane, &str)> {
        match &self.clips.playing.as_ref()?.at {
            At {
                pane,
                source: ClipSource::Recording(id),
                ..
            } => Some((*pane, id)),
            _ => None,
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

    /// Pauses the clip that plays when it is that of file `file_id`.
    pub(super) fn pause_clip_of(&mut self, file_id: &str) {
        let playing = self.clips.playing.as_ref();
        let key = playing.and_then(|p| p.at.source.message());
        if key.is_some_and(|k| k.file_id == file_id) {
            self.pause_clip();
        }
    }

    /// The video folded away under `fold` pauses.
    pub(super) fn pause_folded_clip(&mut self, fold: &str) {
        let playing = self.clips.playing.as_ref();
        let key = playing.and_then(|p| p.at.source.message());
        if key.is_some_and(|k| fold_key(&k.ts, &k.file_id) == fold) {
            self.pause_clip();
        }
    }

    /// A playing video of a message pauses when file previews are off: its card has no picture.
    pub(super) fn pause_undrawn_clip(&mut self) {
        let video = |p: &Playing| p.kind == ClipKind::Video && p.at.source.message().is_some();
        if !self.settings.file_previews && self.clips.playing.as_ref().is_some_and(video) {
            self.pause_clip();
        }
    }

    /// A playing video that `/collapse` or the setting just folded away pauses.
    pub(super) fn pause_collapsed_clip(&mut self) {
        let playing = self.clips.playing.as_ref();
        let Some(p) = playing.filter(|p| p.at.team == self.view.team_id) else {
            return;
        };
        let Some(key) = p.at.source.message() else {
            return;
        };
        let fold = fold_key(&key.ts, &key.file_id);
        if p.kind == ClipKind::Video && self.is_folded(&fold, p.at.pane) {
            self.pause_folded_clip(&fold);
        }
    }

    /// Moves clip `key` to `seconds`, within its length; it need not be the one playing.
    pub fn seek_clip(&mut self, pane: Pane, key: &ClipKey, seconds: f64) {
        self.seek_source(pane, &ClipSource::Message(key.clone()), seconds);
    }

    pub(super) fn seek_source(&mut self, pane: Pane, source: &ClipSource, seconds: f64) {
        let length = match source {
            ClipSource::Message(key) => self
                .pane_info(pane)
                .and_then(|i| clip_of(i.rows, &key.ts, &key.file_id)?.duration),
            ClipSource::Recording(id) => self.recording_length(id),
        };
        self.with_clip(pane, source, |kept, playing| {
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
    pub(super) fn drag_clip(&mut self, pane: Pane, source: &ClipSource, seconds: f64) {
        let at = self.clip_at(pane, source);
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
        self.seek_source(pane, source, seconds);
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
        self.step_source(pane, &ClipSource::Message(key.clone()), forward);
    }

    pub(super) fn step_source(&mut self, pane: Pane, source: &ClipSource, forward: bool) {
        let step = if forward { SEEK_STEP } else { -SEEK_STEP };
        let from = self.source_view(pane, source).position;
        self.seek_source(pane, source, from + step);
    }

    /// 1, 1.5, 2, then 1 again.
    pub fn next_clip_speed(&mut self, pane: Pane, key: &ClipKey) {
        let source = ClipSource::Message(key.clone());
        let speed = next_speed(self.source_view(pane, &source).speed);
        let at = self.clip_at(pane, &source);
        self.clips.speeds.set(at, speed);
        self.with_clip(pane, &source, |kept, playing| {
            kept.speed = Some(speed);
            if let Some((player, _)) = playing {
                player.set_rate(speed as f32);
            }
        });
    }

    /// The speed of a clip with none of its own. The default is for audio messages, which have
    /// the speed button: not for a video or your own unsent recording.
    fn default_rate(&self, source: &ClipSource, kind: ClipKind) -> f64 {
        match (source, kind) {
            (ClipSource::Message(_), ClipKind::Audio) => self.settings.clip_speed.rate(),
            _ => 1.0,
        }
    }

    /// The default speed: clips without one of their own follow at once.
    pub fn set_clip_speed(&mut self, speed: ClipSpeed) {
        self.change_settings(|s| s.clip_speed = speed);
        let playing = self.clips.playing.as_ref();
        if let Some(p) = playing.filter(|p| p.kept.speed.is_none())
            && let Some(player) = &p.player
        {
            player.set_rate(self.default_rate(&p.at.source, p.kind) as f32);
        }
    }

    pub fn toggle_clip_sound(&mut self, pane: Pane, key: &ClipKey) {
        self.toggle_source_sound(pane, &ClipSource::Message(key.clone()));
    }

    pub(super) fn toggle_source_sound(&mut self, pane: Pane, source: &ClipSource) {
        self.with_clip(pane, source, |kept, playing| {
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

    /// The window in turn shows something else: its clip stops, one in another window goes on.
    pub(super) fn stop_own_clip(&mut self) {
        self.close_clip_viewer();
        let playing = self.clips.playing.as_ref();
        if playing.is_some_and(|p| p.at.pane.win == self.win.id) {
            self.free_clip();
        }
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
        if let (Some(i), Some(key)) = (core, p.at.source.message().cloned()) {
            self.at(i, |s| s.command(Command::CancelClip(key)));
        }
        self.clips.kept.insert(p.at, p.kept);
    }

    /// Stops a clip of the channel's list: something else takes the list's place.
    pub(super) fn stop_channel_clip(&mut self) {
        let playing = self.clips.playing.as_ref();
        if playing.is_some_and(|p| p.at.pane == self.pane(Slot::Channel)) {
            self.stop_clip();
        }
    }

    /// Sign-out of `team`: the speeds chosen there go.
    pub(super) fn forget_clip_speeds(&mut self, team: &str) {
        self.clips.speeds.forget(team);
    }

    /// Window `win` of `team` changed its channel or goes, or (`None`) the whole workspace goes:
    /// its clip stops and none is remembered.
    pub(super) fn forget_clips(&mut self, team: &str, win: Option<WinId>) {
        let of = |at: &At| at.team == team && win.is_none_or(|w| at.pane.win == w);
        // The large view may show a clip that ended.
        if self.view.team_id == team && win.is_none_or(|w| self.win.id == w) {
            self.close_clip_viewer();
        }
        if self.clips.playing.as_ref().is_some_and(|p| of(&p.at)) {
            self.free_clip();
        }
        self.clips.kept.retain(|at, _| !of(at));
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
            .filter(|p| p.at.team == view.team_id && p.at.pane.win == self.win.id)
        else {
            return;
        };
        // A recording is not in the view: `State::check_playback` stops it.
        let Some(key) = p.at.source.message() else {
            return;
        };
        if gone(&view, p.at.pane, p.thread.as_deref(), key) {
            self.stop_clip();
            return;
        }
        let answer = view
            .clip_load
            .as_ref()
            .filter(|l| l.key == *key && Some(l.seq) != p.seen && p.player.is_none());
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
        let playing = self.clips.playing.as_ref();
        let Some(default) = playing.map(|p| self.default_rate(&p.at.source, p.kind)) else {
            return;
        };
        let Some(p) = self.clips.playing.as_mut() else {
            return;
        };
        let player = (self.clips.players)(path, p.kind);
        player.set_waker(waker);
        // A platform video starts muted.
        player.set_muted(p.kept.muted);
        player.set_rate(p.kept.speed.unwrap_or(default) as f32);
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
        // A video's poster goes too, and no other is made.
        if let ClipSource::Recording(id) = &at.source {
            self.clips.posters.cant_play(id);
        }
        // Its controls give way to Download and Open.
        if let Some(f) = self.clips.focused.as_ref().filter(|f| f.at == at) {
            let key = match &at.source {
                ClipSource::Message(key) => {
                    let channel = self.pane_channel(at.pane).unwrap_or_default();
                    fallback_key(self, channel, &key.ts, &key.file_id)
                }
                // Its card, not its bin.
                ClipSource::Recording(_) => format!("{}record-card", at.pane.prefix()),
            };
            self.clips.focus_next = Some((at.pane.win, key, f.ring));
        }
        self.stop_clip();
        self.clips.kept.entry(at).or_default().cant_play = true;
    }

    /// Runs at every frame of the window in turn, for the clip that plays there: reads the player,
    /// ends a clip that is over and arms the next tick while one plays. True when what the
    /// controls show moved.
    pub(super) fn clip_poll(&mut self, clock: f64, tx: &mut Tx) -> bool {
        let win = self.win.id;
        if let Some(p) = self.clips.playing.as_mut().filter(|p| p.at.pane.win == win) {
            p.advance(clock);
            let size = p.player.as_ref().and_then(|p| p.natural_size());
            let (at, over, kind) = (p.at.clone(), p.over(), p.kind);
            if let Some(key) = at.source.message() {
                self.fit_clip_viewer(at.pane, key, size);
            }
            match over {
                Some(true) => self.cant_play(),
                Some(false) => {
                    // A voice recording has no big button to go to.
                    if at.source.message().is_some() || kind == ClipKind::Video {
                        self.clips.move_focus(&at, "play", "big");
                    }
                    self.free_clip();
                    self.clips.kept.entry(at).or_default().position = 0.0;
                }
                None => {}
            }
        }
        if let Some((_, key, ring)) = self.clips.focus_next.take_if(|(of, ..)| *of == win) {
            tx.focus(key, ring);
        }
        let playing = self.clips.playing.as_ref();
        let playing = playing.filter(|p| p.at.pane.win == win);
        let shown = &mut self.frame.clip;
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
        let changed = match (shown.drawn, now) {
            (Some(last), Some(now)) => {
                (last.duration, last.loaded) != (now.duration, now.loaded)
                    || last.position != now.position
                        && (!ticking || clock >= last.clock + tick - 1e-6)
            }
            (None, None) => false,
            _ => true,
        };
        if changed {
            shown.drawn = now;
        }
        if ticking {
            let due = shown.tick.filter(|due| clock < *due);
            let due = due.unwrap_or_else(|| {
                let next = shown.drawn.map_or(clock, |d| d.clock) + tick;
                if next > clock { next } else { clock + tick }
            });
            shown.tick = Some(due);
            tx.wake_at_key(TICK, due);
        } else if shown.tick.take().is_some() {
            tx.cancel_wake(TICK);
        }
        changed
    }

    /// The control keyed `control` of clip `key` got or lost the keyboard focus.
    pub(super) fn clip_control_focus(
        &mut self,
        pane: Pane,
        source: &ClipSource,
        control: &str,
        focused: bool,
        ring: bool,
    ) {
        if focused {
            self.clips.focused = Some(Focus {
                at: self.clip_at(pane, source),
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

    fn clip_at(&self, pane: Pane, source: &ClipSource) -> At {
        At {
            team: self.view.team_id.clone(),
            pane,
            source: source.clone(),
        }
    }

    /// Runs `f` on what clip `key` keeps, with its player and what was read of it while it
    /// has one.
    fn with_clip(
        &mut self,
        pane: Pane,
        source: &ClipSource,
        f: impl FnOnce(&mut Kept, Option<(&dyn ClipPlayer, &mut Read)>),
    ) {
        let at = self.clip_at(pane, source);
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
