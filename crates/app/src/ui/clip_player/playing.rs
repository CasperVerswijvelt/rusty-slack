//! The clip under way: what was last read of its player and what it keeps once that is gone.

use super::{At, ClipPhase, ClipPlayer, ClipView, STARTED, WinId};
use rune::PlayerState;
use slack_core::ClipKind;
use slack_core::clip::ClipInfo;

/// How many chosen speeds are remembered.
const SPEEDS_KEPT: usize = 100;

/// The speeds chosen by clip, newest last. They outlive the rest a clip keeps: for as long as
/// the app runs, or until sign-out.
#[derive(Default)]
pub(super) struct Speeds(Vec<(At, f64)>);

impl Speeds {
    pub(super) fn get(&self, at: &At) -> Option<f64> {
        self.0.iter().find(|(of, _)| of == at).map(|(_, s)| *s)
    }

    pub(super) fn set(&mut self, at: At, speed: f64) {
        self.0.retain(|(of, _)| *of != at);
        if self.0.len() == SPEEDS_KEPT {
            self.0.remove(0);
        }
        self.0.push((at, speed));
    }

    pub(super) fn forget(&mut self, team: &str) {
        self.0.retain(|(of, _)| of.team != team);
    }
}

/// What a clip keeps without a player, until its channel changes.
#[derive(Clone, Copy)]
pub(super) struct Kept {
    pub(super) position: f64,
    pub(super) duration: Option<f64>,
    /// Set by the clip's own button; `None` follows the default.
    pub(super) speed: Option<f64>,
    pub(super) muted: bool,
    pub(super) cant_play: bool,
}

impl Default for Kept {
    fn default() -> Kept {
        Kept {
            position: 0.0,
            duration: None,
            speed: None,
            muted: false,
            cant_play: false,
        }
    }
}

impl Kept {
    pub(super) fn seek(&mut self, seconds: f64) {
        // `max` reads NaN as 0.
        let to = seconds.max(0.0);
        self.position = self.duration.map_or(to, |d| to.min(d));
    }
}

pub(super) struct Playing {
    pub(super) at: At,
    /// The thread's root, for a clip in the thread pane.
    pub(super) thread: Option<String>,
    /// What the bar says of the clip's message.
    pub(super) info: Option<ClipInfo>,
    /// The bar is to be open: the message is away (`away.rs`).
    pub(super) bar: bool,
    pub(super) kind: ClipKind,
    /// `None` while core loads the file.
    pub(super) player: Option<Box<dyn ClipPlayer>>,
    pub(super) paused: bool,
    pub(super) read: Read,
    /// Paused by a drag at the end, until let go.
    pub(super) held: bool,
    pub(super) kept: Kept,
    /// The load core showed when this one was asked: its answer is not ours.
    pub(super) seen: Option<u64>,
    /// The clock at the last read, while it runs.
    pub(super) clock: Option<f64>,
}

/// What was last read of the player's time.
#[derive(Default)]
pub(super) struct Read {
    pub(super) time: f64,
    /// Set until the player runs, to the time its own has to pass. A video's stands still
    /// while no element draws it, and for up to seconds after a play or a seek.
    pub(super) waiting: Option<f64>,
}

impl Read {
    /// After a play or a seek: waits for the time to move from where it is now.
    pub(super) fn wait(&mut self, player: &dyn ClipPlayer) {
        self.time = player.time();
        self.waiting = Some(self.time);
    }
}

impl Playing {
    /// What its controls show.
    pub(super) fn view(&self, speed: f64) -> ClipView {
        let phase = match (&self.player, self.paused) {
            (None, _) => ClipPhase::Loading,
            (Some(_), true) => ClipPhase::Paused,
            (Some(_), false) => ClipPhase::Playing,
        };
        ClipView {
            phase,
            position: self.position(),
            duration: self.kept.duration,
            speed,
            muted: self.kept.muted,
            player: self.player.as_ref().and_then(|p| p.handle()),
        }
    }

    /// Whether leaving the message keeps it: a message's clip that plays, loads or has the bar.
    /// Only the main window has a bar, so elsewhere leaving stops the clip.
    pub(super) fn stays(&self) -> bool {
        let barred = self.at.pane.win == WinId::MAIN && self.at.source.message().is_some();
        barred && (self.bar || !self.paused)
    }

    /// The player's own position once it moved, else the one kept by the clock.
    pub(super) fn position(&self) -> f64 {
        let moved = self.player.as_ref().map(|p| p.time());
        moved
            .filter(|t| *t != self.read.time)
            .unwrap_or(self.kept.position)
    }

    /// Reads the player at `clock`. The time of a video scrolled away stands still while it
    /// plays: its position then follows the clock and the speed.
    pub(super) fn advance(&mut self, clock: f64) {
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
            // Only a video gets here, and the default speed is not for videos.
            let by = (clock - before) * self.kept.speed.unwrap_or(1.0);
            self.kept.seek(self.kept.position + by);
        }
        self.clock = running.then_some(clock);
    }

    /// Whether the clip is under way, so the clock ticks.
    pub(super) fn runs(&self) -> bool {
        self.read.waiting.is_none() && !self.paused && !self.held
    }

    pub(super) fn at_end(&self) -> bool {
        self.kept.duration.is_some_and(|d| self.kept.position >= d)
    }

    /// How the clip ended by itself, if it did: `Some(true)` for one that cannot play.
    pub(super) fn over(&self) -> Option<bool> {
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

/// How a window last drew the clip that plays in it.
#[derive(Default)]
pub(in crate::ui) struct Shown {
    /// The clock of the next tick, while one is armed.
    pub(super) tick: Option<f64>,
    pub(super) drawn: Option<Drawn>,
}

#[derive(Clone, Copy)]
pub(super) struct Drawn {
    pub(super) clock: f64,
    pub(super) position: f64,
    pub(super) duration: Option<f64>,
    pub(super) loaded: bool,
}
