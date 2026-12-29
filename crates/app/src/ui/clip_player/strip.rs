//! The bar of an away clip as it is drawn: it follows [`State::clip_bar`] at each poll, opens
//! and shuts with its fold, and hands the focus on when it goes. Drawing is `ui/mini_player.rs`.

use super::{ClipBar, ClipSource, ClipView, Place, control_key};
use crate::ui::motion::Motion;
use crate::ui::side_pane::profile_shown;
use crate::ui::{Pane, Slot, State};
use rune::Tx;
use slack_core::{ClipKey, MessageRow};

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

/// A "Go to message" pressed with the focus in the bar, until the jump is over.
struct GoingTo {
    ring: bool,
    key: ClipKey,
    /// The jumps counted before it.
    seq: u64,
    /// Core took it: its conversation, or thread, is on its way.
    taken: bool,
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
    going_to: Option<GoingTo>,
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
    /// The height the bar takes from the column of the window in turn: the main one's only.
    pub(in crate::ui) fn bar_room(&self) -> f32 {
        let here = self.clips.bar.open && self.in_main();
        if here { BAR_H } else { 0.0 }
    }

    /// Where the card of rail and panes ends: the window's height less the bar's.
    pub(in crate::ui) fn card_bottom(&self) -> f32 {
        self.frame.window_h - self.bar_room()
    }

    /// The bar to draw, `None` while there is none, not even one shutting.
    pub(in crate::ui) fn strip(&self) -> Option<Strip<'_>> {
        let state = &self.clips.bar;
        let moving = self.fold_moving(FOLD);
        if !self.in_main() || (!state.open && !moving) {
            return None;
        }
        let (pane, source, last) = state.last.as_ref()?;
        let live = state.open.then(|| self.clip_bar()).flatten();
        let going = live.is_none();
        let bar = live.unwrap_or_else(|| ClipBar {
            team: last.team.clone(),
            poster: last.poster.clone(),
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
                self.focus_after_bar(tx);
            }
        }
        // After the above: a jump that brought the message back has used it.
        self.follow_jump();
        if self.clips.bar.at_once && self.clip_away().is_some() {
            self.clips.bar.at_once = false;
        }
        self.reveal_root(tx);
        flips
    }

    /// The bar goes with the focus in it: to the message's play button when the message came
    /// into view, else to the message box, else to the first control of what stands there.
    fn focus_after_bar(&mut self, tx: &mut Tx) {
        let playing = self.clips.playing.as_ref();
        let going_to = self
            .clips
            .bar
            .going_to
            .take()
            .filter(|g| playing.is_some_and(|p| p.at.source.message() == Some(&g.key)));
        let Some(ring) = self.clips.bar.focus.take().or(going_to.map(|g| g.ring)) else {
            return;
        };
        let shown = self.clips.playing.as_ref().filter(|p| {
            p.at.team == self.view.team_id
                && p.at.pane.win == self.win.id
                && matches!(p.at.source, ClipSource::Message(_))
        });
        match shown {
            Some(p) => {
                // A video whose load has not landed still shows its big button.
                let big = p.kind == slack_core::ClipKind::Video && p.player.is_none();
                let part = if big { "big" } else { "play" };
                let key = control_key(Place::Inline, p.at.pane, &p.at.source, part);
                self.clips.focus_next = Some((p.at.pane.win, key, ring));
            }
            None => {
                let thread = self.pane_full()
                    && profile_shown(self).is_none()
                    && self.pane_info(self.pane(Slot::Thread)).is_some();
                if thread {
                    self.focus_composer(self.pane(Slot::Thread));
                } else if self.new_msg.is_some() || self.conversation_drawn() {
                    self.focus_composer(self.pane(Slot::Channel));
                } else {
                    // A view, the search results or the files tab: no message box.
                    tx.focus_next_in("main-pane", ring);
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
        let team = self.clips.playing.as_ref().map(|p| p.at.team.as_str());
        let there = self
            .workspaces
            .iter()
            .find(|w| Some(w.view.team_id.as_str()) == team);
        let seq = match there {
            Some(w) if w.view.team_id != self.view.team_id => w.view.highlight_seq,
            _ => self.view.highlight_seq,
        };
        self.clips.bar.going_to = self.clips.bar.focus.map(|ring| GoingTo {
            ring,
            key,
            seq,
            taken: false,
        });
    }

    /// Forgets "Go to message" once its jump ended without the message, or the user is
    /// somewhere else: a later return of the message takes the focus from nobody.
    fn follow_jump(&mut self) {
        let Some(g) = &self.clips.bar.going_to else {
            return;
        };
        let playing = self.clips.playing.as_ref();
        let Some(p) = playing.filter(|p| p.at.source.message() == Some(&g.key)) else {
            self.clips.bar.going_to = None;
            return;
        };
        let view = &self.view;
        let root = p.thread.as_deref();
        let thread = view
            .thread
            .as_ref()
            .filter(|t| t.channel == g.key.channel && Some(t.root_ts.as_str()) == root);
        let selected = view.selected.as_deref() == Some(g.key.channel.as_str());
        // A root in its thread opens as a conversation does: no jump is counted.
        let taken = g.taken
            || match root {
                Some(root) if root == g.key.ts => thread.is_some(),
                _ => view.highlight_seq != g.seq,
            };
        let elsewhere = p.at.team != view.team_id
            || !selected
            || view.view.is_some()
            || view.search.is_some()
            || self.new_msg.is_some();
        let has = |rows: &[std::sync::Arc<MessageRow>]| rows.iter().any(|m| m.ts == g.key.ts);
        let missed = match root {
            // No highlight: the jump failed, and what shows are the cached rows.
            None => !view.newer.loading && (view.highlight.is_none() || !has(&view.messages)),
            // Its replies are in.
            Some(_) => thread.is_some_and(|t| t.latest_ts.is_some() && !has(&t.rows)),
        };
        if taken && (elsewhere || missed) {
            self.clips.bar.going_to = None;
        } else if let Some(g) = &mut self.clips.bar.going_to {
            g.taken = taken;
        }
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
        let thread = self.conv(self.pane(Slot::Thread)).thread.as_ref();
        let there = thread.is_some_and(|t| t.channel == key.channel && t.root_ts == key.ts);
        let shown = self.conv_ui(self.pane(Slot::Thread)).shown(Slot::Thread);
        if there && !shown.is_empty() {
            if !shown.contains(&key.ts) {
                tx.scroll_into_view(crate::ui::thread::row_key(&key.ts));
            }
            self.clips.bar.reveal = None;
        }
    }
}
