//! The bar of an away clip as it is drawn: it follows [`State::clip_bar`] at each poll, opens
//! and shuts with its fold, and hands the focus on when it goes. Drawing is `ui/mini_player.rs`.

use super::{ClipBar, ClipPhase, ClipSource, ClipView, Place, control_key};
use crate::ui::motion::Motion;
use crate::ui::{Pane, State};
use rune::Tx;
use slack_core::ClipKey;

/// The fold the bar opens and shuts with.
const FOLD: &str = "clip-bar";
/// The bar's height, in points.
pub(in crate::ui) const BAR_H: f32 = 44.0;

/// What the bar is drawn from.
pub(in crate::ui) struct Strip<'a> {
    pub(in crate::ui) pane: Pane,
    pub(in crate::ui) source: &'a ClipSource,
    pub(in crate::ui) bar: ClipBar,
    /// Whether its fold shows it.
    pub(in crate::ui) open: bool,
    /// On the way out: its controls are out of reach.
    pub(in crate::ui) going: bool,
}

#[derive(Default)]
pub(super) struct BarState {
    open: bool,
    /// What it showed last, drawn until it has shut. No player: it must not outlive the clip.
    last: Option<(Pane, ClipSource, ClipBar)>,
    /// The active workspace at the last look.
    team: String,
    /// A workspace switch: the bar comes and goes at once until the new list told its rows.
    at_once: bool,
    /// The focus is in the bar, and whether its ring shows.
    focus: Option<bool>,
    /// The same, kept over "Go to message": opening the conversation takes the focus before the
    /// bar has gone.
    going_to: Option<(bool, ClipKey)>,
    /// A thread root to bring into view once its thread lists it ("Go to message").
    reveal: Option<ClipKey>,
}

fn still(bar: ClipBar) -> ClipBar {
    ClipBar {
        clip: ClipView {
            player: None,
            ..bar.clip
        },
        ..bar
    }
}

impl State {
    /// The height the bar takes from the window's column.
    pub(in crate::ui) fn bar_room(&self) -> f32 {
        if self.clips.bar.open { BAR_H } else { 0.0 }
    }

    /// Where the card of rail and panes ends: the window's height less the bar's.
    pub(in crate::ui) fn card_bottom(&self) -> f32 {
        self.window_h - self.bar_room()
    }

    /// The bar to draw, `None` while there is none, not even one shutting.
    pub(in crate::ui) fn strip(&self) -> Option<Strip<'_>> {
        let state = &self.clips.bar;
        let moving = self.fold_moving(FOLD);
        if !state.open && !moving {
            return None;
        }
        let (pane, source, last) = state.last.as_ref()?;
        let live = state.open.then(|| self.clip_bar()).flatten();
        let going = live.is_none();
        let bar = live.unwrap_or_else(|| ClipBar {
            sender: last.sender.clone(),
            title: last.title.clone(),
            kind: last.kind,
            clip: ClipView {
                phase: last.clip.phase,
                position: last.clip.position,
                duration: last.clip.duration,
                speed: last.clip.speed,
                muted: last.clip.muted,
                player: None,
            },
        });
        Some(Strip {
            pane: *pane,
            source,
            bar,
            open: state.open != self.fold_waits(FOLD),
            going,
        })
    }

    /// Brings the drawn bar up to the clip under way. True when the window must be rebuilt.
    pub(super) fn sync_clip_bar(&mut self, tx: &mut Tx) -> bool {
        if self.clips.bar.team != self.view.team_id {
            self.clips.bar.team = self.view.team_id.clone();
            self.clips.bar.at_once = true;
        }
        let now = self.clip_bar();
        let open = now.is_some();
        if let (Some(bar), Some(p)) = (now, self.clips.playing.as_ref()) {
            self.clips.bar.last = Some((p.at.pane, p.at.source.clone(), still(bar)));
        }
        let flips = open != self.clips.bar.open;
        if flips {
            self.clips.bar.open = open;
            if self.clips.bar.at_once || Motion::reduced() {
                self.folding.remove(FOLD);
                tx.instant();
            } else {
                self.fold_flips(FOLD, tx);
            }
            if !open {
                self.focus_after_bar();
            }
        }
        if self.clips.bar.at_once && self.clip_away().is_some() {
            self.clips.bar.at_once = false;
        }
        self.reveal_root(tx);
        flips
    }

    /// The bar goes with the focus in it: to the message's play button when the message came
    /// into view, else to the message box.
    fn focus_after_bar(&mut self) {
        let playing = self.clips.playing.as_ref();
        let going_to = self
            .clips
            .bar
            .going_to
            .take()
            .filter(|(_, key)| playing.is_some_and(|p| p.at.source.message() == Some(key)));
        let Some(ring) = self.clips.bar.focus.take().or(going_to.map(|g| g.0)) else {
            return;
        };
        let shown = self.clips.playing.as_ref().filter(|p| {
            p.at.team == self.view.team_id && matches!(p.at.source, ClipSource::Message(_))
        });
        match shown {
            Some(p) => {
                // A video whose load has not landed still shows its big button.
                let big =
                    p.kind == slack_core::ClipKind::Video && p.view().phase == ClipPhase::Loading;
                let part = if big { "big" } else { "play" };
                let key = control_key(Place::Inline, p.at.pane, &p.at.source, part);
                self.clips.focus_next = Some((key, ring));
            }
            None => {
                let pane = if self.pane_full() {
                    Pane::Thread
                } else {
                    Pane::Channel
                };
                if pane == Pane::Thread || self.conversation_drawn() {
                    self.focus_composer(pane);
                }
            }
        }
    }

    /// The focus entered or left the bar.
    pub(in crate::ui) fn bar_focus(&mut self, ring: Option<bool>) {
        // Left alone while it shuts: an inert bar loses the focus by itself.
        if self.clips.bar.open {
            self.clips.bar.focus = ring;
        }
    }

    /// "Go to message" was pressed: the focus still goes to the message once the bar has gone.
    pub(super) fn keep_bar_focus(&mut self, key: ClipKey) {
        self.clips.bar.going_to = self.clips.bar.focus.map(|ring| (ring, key));
    }

    /// The clip's thread root is to be brought into view: opening a thread that is open already,
    /// or one with many replies, does not show it.
    pub(super) fn ask_reveal(&mut self, key: ClipKey) {
        self.clips.bar.reveal = Some(key);
    }

    fn reveal_root(&mut self, tx: &mut Tx) {
        let Some(key) = &self.clips.bar.reveal else {
            return;
        };
        let playing = self.clips.playing.as_ref();
        if playing.is_none_or(|p| p.at.source.message() != Some(key)) {
            self.clips.bar.reveal = None;
            return;
        }
        let thread = self.conv(Pane::Thread).thread.as_ref();
        let there = thread.is_some_and(|t| t.channel == key.channel && t.root_ts == key.ts);
        let shown = self.conv_ui(Pane::Thread).shown(Pane::Thread);
        if there && !shown.is_empty() {
            if !shown.contains(&key.ts) {
                tx.scroll_into_view(crate::ui::thread::row_key(&key.ts));
            }
            self.clips.bar.reveal = None;
        }
    }
}
