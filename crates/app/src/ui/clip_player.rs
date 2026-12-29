//! The one clip that plays: its player, what it keeps of clips it played, and what stops it.
//! Nothing here draws.

mod away;
mod backend;
mod playing;
mod posters;
mod strip;

pub use away::ClipBar;
use backend::platform_player;
pub use backend::{ClipPlayer, ClipPlayers};
use playing::{Kept, Playing, Read, Speeds};
use posters::Posters;
use strip::BarState;
pub(super) use strip::{BAR_H, Strip};

use super::files::fallback_key;
use super::motion::Motion;
use super::{Pane, State, WinId};
use rune::{Player, Tx, WakeKey, Waker};
use slack_core::clip::ClipInfo;
use slack_core::clip::{
    ClipSpeed, SEEK_STEP, card_clip_shown, clip_info, clip_of, clip_still_shown, next_speed,
};
use slack_core::{ClipKey, ClipKind, Command, FILES_FOLD_ID, Status, ViewState};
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

/// Where a clip's controls are: each place keys its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    /// In the message, or the composer, of the pane.
    Inline,
    /// The large view.
    Viewer,
    /// The bar of a clip whose message is away.
    Bar,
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
        let id = |part| control_key(Place::Inline, at.pane, &at.source, part);
        if let Some(f) = self.focused.as_ref().filter(|f| f.key == id(from)) {
            self.focus_next = Some((id(to), f.ring));
        }
    }
}

/// Whether the clip `key` of `pane` is no longer there to play or show.
pub(super) fn gone(view: &ViewState, pane: Pane, thread: Option<&str>, key: &ClipKey) -> bool {
    let signed_out = matches!(view.status, Status::SignedOut { .. } | Status::NoSession);
    if pane.is_card() {
        let items = view.view.as_ref().and_then(|d| d.threads());
        let drawn = items
            .zip(thread)
            .is_some_and(|(l, root)| card_clip_shown(&l.items, root, key));
        return signed_out || view.search.is_some() || !drawn;
    }
    let covered = !pane.is_thread() && (view.view.is_some() || view.search.is_some());
    signed_out || covered || !clip_still_shown(view, thread, key)
}

/// The key of control `part` of the video `file_id`, in the large view or inline in `pane`.
pub(super) fn video_key(place: Place, pane: Pane, part: &str, file_id: &str) -> String {
    let place = match place {
        Place::Inline => pane.prefix(),
        Place::Viewer => "viewer-",
        Place::Bar => "bar-",
    };
    format!("{place}clip-{part}-{file_id}")
}

/// The key of control `part` of `source`: a recording's is in its composer only.
pub(super) fn control_key(place: Place, pane: Pane, source: &ClipSource, part: &str) -> String {
    match source {
        ClipSource::Message(key) => video_key(place, pane, part, &key.file_id),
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
    speeds: Speeds,
    players: ClipPlayers,
    /// The still first frames of the video recordings on screen.
    posters: Posters,
    /// The clock of the next tick, while one is armed.
    tick: Option<f64>,
    /// The clip control that has the keyboard focus.
    focused: Option<Focus>,
    /// A control to focus at the next frame, in place of the one that goes: its key, and
    /// whether the ring shows.
    focus_next: Option<(String, bool)>,
    /// What the last redraw showed.
    drawn: Option<Drawn>,
    bar: BarState,
}

impl Default for Clips {
    fn default() -> Clips {
        Clips {
            playing: None,
            kept: HashMap::new(),
            speeds: Speeds::default(),
            players: Box::new(platform_player),
            posters: Posters::default(),
            tick: None,
            focused: None,
            focus_next: None,
            drawn: None,
            bar: BarState::default(),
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
        if let Some(p) = self.clips.playing.as_ref().filter(|p| p.at == at) {
            return p.view(self.shown_speed(&at));
        }
        let kept = self.clips.kept.get(&at).copied().unwrap_or_default();
        let phase = if kept.cant_play {
            ClipPhase::CantPlay
        } else {
            ClipPhase::Idle
        };
        ClipView {
            phase,
            position: kept.position,
            duration: kept.duration,
            speed: self.shown_speed(&at),
            muted: kept.muted,
            player: None,
        }
    }

    /// The speed the controls of `at` show.
    fn shown_speed(&self, at: &At) -> f64 {
        let playing = self.clips.playing.as_ref().filter(|p| p.at == *at);
        let (own, kind) = match playing {
            Some(p) => (p.kept.speed, p.kind),
            // Only an audio card shows it.
            None => (
                self.clips.kept.get(at).and_then(|k| k.speed),
                ClipKind::Audio,
            ),
        };
        own.or_else(|| self.clips.speeds.get(at))
            .unwrap_or_else(|| self.default_rate(&at.source, kind))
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
        let about = clip_info(info.rows, &key.ts, &key.file_id);
        if self.start_clip(at, thread, about, kind, duration) {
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
        if self.start_clip(at, None, None, self.recording_clip_kind(id), duration) {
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
        info: Option<ClipInfo>,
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
            info,
            bar: false,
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
                if !self.stop_load(&at) {
                    self.toggle_clip(pane, key);
                }
            }
        }
    }

    /// Gives up the load of `at`, when it is the one that loads.
    fn stop_load(&mut self, at: &At) -> bool {
        let playing = self.clips.playing.as_ref();
        let loading = playing.is_some_and(|p| p.at == *at && p.player.is_none());
        if loading {
            self.free_clip();
        }
        loading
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

    /// Stops the clip under way when it is that of file `file_id` in `pane`.
    pub(super) fn free_clip_of(&mut self, pane: Pane, file_id: &str) {
        let playing = self.clips.playing.as_ref();
        if playing.is_some_and(|p| {
            let key = p.at.source.message();
            p.at.team == self.view.team_id
                && p.at.pane == pane
                && key.is_some_and(|k| k.file_id == file_id)
        }) {
            self.free_clip();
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
        // By its own conversation: another one may be the one shown.
        let folded = self
            .folds
            .is_folded(&key.channel, &fold, self.settings.show_media);
        if p.kind == ClipKind::Video && folded {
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
        let at = self.clip_at(pane, source);
        self.seek_at_place(at, length, seconds);
    }

    fn seek_at_place(&mut self, at: At, length: Option<f64>, seconds: f64) {
        self.with_clip(at, |kept, playing| {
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
        self.hold_for_drag(&at, seconds);
        self.seek_source(pane, source, seconds);
    }

    fn hold_for_drag(&mut self, at: &At, seconds: f64) {
        if let Some(p) = self.clips.playing.as_mut().filter(|p| p.at == *at)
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
        let at = self.clip_at(pane, &ClipSource::Message(key.clone()));
        self.next_speed_at(at);
    }

    fn next_speed_at(&mut self, at: At) {
        let speed = next_speed(self.shown_speed(&at));
        self.clips.speeds.set(at.clone(), speed);
        self.with_clip(at, |kept, playing| {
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
        let at = self.clip_at(pane, source);
        self.toggle_sound_at(at);
    }

    fn toggle_sound_at(&mut self, at: At) {
        self.with_clip(at, |kept, playing| {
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
        if let (Some(i), Some(key)) = (core, p.at.source.message().cloned()) {
            self.at(i, |s| s.command(Command::CancelClip(key)));
        }
        self.clips.kept.insert(p.at, p.kept);
    }

    /// Sign-out of `team`: the speeds chosen there go.
    pub(super) fn forget_clip_speeds(&mut self, team: &str) {
        self.clips.speeds.forget(team);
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

    /// The window the clip under way was started in.
    fn clip_window(&self) -> Option<WinId> {
        self.clips.playing.as_ref().map(|p| p.at.pane.win)
    }

    fn cant_play(&mut self) {
        if let Some(win) = self.clip_window() {
            self.in_window(win, State::cant_play_here);
        }
    }

    fn cant_play_here(&mut self) {
        let Some((at, bar)) = self.clips.playing.as_ref().map(|p| (p.at.clone(), p.bar)) else {
            return;
        };
        // An answer may land as you leave, before the bar was looked at.
        let away = self.clip_away().unwrap_or(bar);
        // No card is in sight to say it.
        if away {
            self.toast_on_screen("Can't play this clip here".to_string());
        }
        // A video's poster goes too, and no other is made.
        if let ClipSource::Recording(id) = &at.source {
            self.clips.posters.cant_play(id);
        }
        // Its controls give way to Download and Open.
        if let Some(f) = self.clips.focused.as_ref().filter(|f| f.at == at && !away) {
            let key = match &at.source {
                ClipSource::Message(key) => {
                    let channel = self.pane_channel(at.pane).unwrap_or_default();
                    fallback_key(self, channel, &key.ts, &key.file_id)
                }
                // Its card, not its bin.
                ClipSource::Recording(_) => format!("{}record-card", at.pane.prefix()),
            };
            self.clips.focus_next = Some((key, f.ring));
        }
        self.end_clip();
        self.clips.kept.entry(at).or_default().cant_play = true;
    }

    /// Runs at every frame: reads the player, ends a clip that is over and arms the next tick
    /// while one plays. True when what the controls show moved.
    pub(super) fn clip_poll(&mut self, clock: f64, tx: &mut Tx) -> bool {
        if let Some(p) = self.clips.playing.as_mut() {
            p.advance(clock);
            let size = p.player.as_ref().and_then(|p| p.natural_size());
            let (at, over, kind) = (p.at.clone(), p.over(), p.kind);
            if let Some(key) = at.source.message() {
                self.in_window(at.pane.win, |s| s.fit_clip_viewer(at.pane, key, size));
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
        // Both run: the check opens or ends the bar that the second draws.
        let flipped = self.check_clip_away() | self.sync_clip_bar(tx);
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
        changed || flipped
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

    /// Runs `f` on what the clip `at` keeps, with its player and what was read of it while it
    /// has one.
    fn with_clip(
        &mut self,
        at: At,
        f: impl FnOnce(&mut Kept, Option<(&dyn ClipPlayer, &mut Read)>),
    ) {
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
