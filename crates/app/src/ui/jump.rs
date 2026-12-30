//! Jumping to a message from a search result: scrolling the message to the middle of what shows of
//! its list, the tint that holds and fades, and loading newer messages at the end of a jumped
//! window. What is highlighted, and whether newer messages exist, is `slack_core`
//! (`ConvView::highlight`, `thread_highlight`, `has_newer`); this scrolls, draws and reports the
//! flash's end.

use super::{
    Pane, Slot, State, composer,
    motion::Motion,
    theme::{THREAD_COMPOSER_MARGIN_TOP, Theme},
};
use rune::{El, Tx, el};
use slack_core::{Command, HighlightPane, MessageRow};

/// The key of the box the jump centres in row `row` ([`anchor`]). Rune's "row/mark" form mounts
/// the row first when it is not in the list's window.
fn anchor_key(row: &str) -> String {
    format!("{row}/jump-anchor")
}

/// The scroll and the key to centre message `ts` of `pane` in what shows of its list. The row
/// needs its [`anchor`].
pub(super) fn centre_target(pane: Pane, channel: &str, ts: &str) -> (String, String) {
    let (scope, key) = row_target(pane, channel, ts);
    (scope, anchor_key(&key))
}

/// The tint's animation tokens: which pane's fade finished.
const TOKEN_CHANNEL: u64 = 1;
const TOKEN_THREAD: u64 = 2;

/// One pane's flash, from the highlight the view carries to the end of the fade.
#[derive(Default)]
struct PaneFlash {
    /// The highlighted message, as the view last said.
    ts: Option<String>,
    /// The jump it belongs to (`ConvView::highlight_seq`): a new jump flashes again.
    seq: u64,
    /// The list mounted and the row was centred.
    centred: bool,
    /// The jump landed in the list that was mounted already: it will not say it mounted.
    in_place: bool,
    /// The tint is drawn and told to fade.
    fading: bool,
    /// The fade ended (or the list came back after it began): nothing left to show. Core was told.
    done: bool,
}

/// What the UI keeps of a jump, per workspace.
#[derive(Default)]
pub(super) struct Flash {
    panes: [PaneFlash; 2],
    /// The last message of the list the newer page was last asked after: one request per page.
    newer_asked: Option<String>,
}

fn slot(pane: Pane) -> usize {
    match pane.slot {
        Slot::Channel => 0,
        Slot::Thread => 1,
        // Never highlighted: callers return before.
        Slot::Card(_) => 0,
    }
}

impl State {
    /// The view changed: a new highlight starts a new flash. Called before the view is stored.
    pub(super) fn flash_view_taken(&mut self, next: &slack_core::ViewState) {
        let ids = [
            next.highlight
                .as_ref()
                .filter(|(c, _)| next.selected.as_deref() == Some(c))
                .map(|(_, ts)| ts.clone()),
            next.thread_highlight
                .clone()
                .filter(|_| next.thread.is_some()),
        ];
        let root = |v: &slack_core::ViewState| v.thread.as_ref().map(|t| t.root_ts.clone());
        // A list is mounted while it has told which rows it shows.
        let same_channel = next.selected == self.view.selected;
        let mounted = [
            same_channel && !self.open.shown_rows.is_empty(),
            same_channel && root(next) == root(&self.view) && !self.open.shown_replies.is_empty(),
        ];
        for ((p, id), in_place) in self.open.flash.panes.iter_mut().zip(ids).zip(mounted) {
            if p.ts != id || p.seq != next.highlight_seq {
                *p = PaneFlash {
                    ts: id,
                    seq: next.highlight_seq,
                    in_place,
                    ..PaneFlash::default()
                };
            }
        }
        if next.selected != self.view.selected {
            self.open.flash.newer_asked = None;
        }
    }

    /// The key of the row showing the highlighted message of `pane`, when it is in the list.
    fn flash_row(&self, pane: Pane) -> Option<&str> {
        if pane.is_card() {
            return None;
        }
        let ts = self.conv_ui(pane).flash.panes[slot(pane)].ts.as_deref()?;
        let rows = match pane.slot {
            Slot::Channel => &self.conv(pane).messages,
            Slot::Thread => &self.conv(pane).thread.as_ref()?.rows,
            Slot::Card(_) => return None,
        };
        rows.iter().find(|m| m.holds(ts)).map(|m| m.key())
    }

    /// The channel list is being placed: its rows are not where the user left them, so the near
    /// top report waits (it would load older rows for a list that is about to be scrolled).
    pub(super) fn flash_centring(&self, pane: Pane) -> bool {
        self.flash_row(pane).is_some() && !self.conv_ui(pane).flash.panes[slot(pane)].centred
    }

    /// `pane`'s list mounted: scrolls the highlighted row to the middle, once per flash. A list
    /// that mounts again after that has lost its tint: the flash is over. A row that is not in the
    /// list yet (a thread still loading) is centred when it arrives.
    pub(super) fn flash_list_mounted(&mut self, pane: Pane, tx: &mut Tx) {
        let p = &self.conv_ui(pane).flash.panes[slot(pane)];
        if p.ts.is_none() || p.done {
            // Nothing changed: without this Rune builds the view once more for the mount.
            tx.live_only();
            return;
        }
        if self.flash_row(pane).is_none() {
            await_row(tx, pane);
        } else if p.centred {
            self.flash_finished(pane);
        } else {
            self.centre(pane, tx);
        }
    }

    /// `pane`'s list unmounted: the next one centres as it mounts.
    pub(super) fn flash_list_unmounted(&mut self, pane: Pane) {
        // A card's list has no flash, and its slot number is the channel's.
        if pane.is_card() {
            return;
        }
        self.conv_ui_mut(pane).flash.panes[slot(pane)].in_place = false;
    }

    /// Centres a highlight that landed in a mounted list. At every frame.
    pub(super) fn flash_poll(&mut self, tx: &mut Tx) {
        for pane in self.panes() {
            let p = &self.conv_ui(pane).flash.panes[slot(pane)];
            if p.in_place && !p.centred && !p.done && self.flash_row(pane).is_some() {
                self.centre(pane, tx);
            }
        }
    }

    /// How much of the end of `pane`'s list lies under the composer block.
    fn hidden_end(&self, pane: Pane) -> f32 {
        composer::hidden_under_box(match pane.slot {
            Slot::Channel => 0.0,
            Slot::Thread => THREAD_COMPOSER_MARGIN_TOP,
            Slot::Card(_) => 0.0,
        })
    }

    /// Scrolls `pane`'s highlighted row to the middle of what shows of its list.
    fn centre(&mut self, pane: Pane, tx: &mut Tx) {
        let Some(ts) = self.flash_row(pane).map(str::to_string) else {
            return;
        };
        let channel = self.conv(pane).selected.as_deref().unwrap_or_default();
        let (scope, anchor) = centre_target(pane, channel, &ts);
        let (_, row) = row_target(pane, channel, &ts);
        self.conv_ui_mut(pane).flash.panes[slot(pane)].centred = true;
        // A list that sticks to its end would take the row back down.
        tx.release_stick_bottom(row);
        tx.scroll_center_in_instant(scope, anchor);
    }

    /// The tint of `pane` ended its fade: core drops that pane's highlight.
    fn flash_finished(&mut self, pane: Pane) {
        self.conv_ui_mut(pane).flash.panes[slot(pane)].done = true;
        self.command(Command::HighlightSeen {
            pane: match pane.slot {
                Slot::Channel => HighlightPane::Channel,
                Slot::Thread => HighlightPane::Thread,
                Slot::Card(_) => return,
            },
        });
    }

    /// The list's offset reached, or left, its end. At the end of a jumped window the next newer
    /// page loads, once per page (a failed one asks again after the list left its end).
    pub(super) fn list_at_end(&mut self, pane: Pane, end: bool) {
        if !end {
            self.conv_ui_mut(pane).flash.newer_asked = None;
        } else if !self.flash_centring(pane) {
            self.load_newer_if_needed(pane);
        }
    }

    fn load_newer_if_needed(&mut self, pane: Pane) {
        let asked = self.conv_ui(pane).flash.newer_asked.as_deref();
        if let Some((channel, last)) = self.conv(pane).wants_newer(true, asked) {
            self.conv_ui_mut(pane).flash.newer_asked = Some(last);
            self.command(Command::LoadNewer { channel });
        }
    }

    /// A result was clicked: opens the message in its conversation and closes the results.
    pub(super) fn jump_to_message(
        &mut self,
        channel: String,
        ts: String,
        thread_ts: Option<String>,
    ) {
        self.command(Command::JumpToMessage {
            channel,
            ts,
            thread_ts,
        });
        self.command(Command::CloseSearch);
    }
}

/// What a scroll to message `m` of `pane` centres: the row and, below it, as much as the
/// composer block hides of the list. Rune centres in the whole list and counts all of it as
/// visible, so the row itself then sits in the middle of the part that shows, and one under the
/// composer counts as hidden. Only the rows a scroll may ask for have it: the highlighted one,
/// the one under the "New" divider and the focused one. Nothing is drawn.
pub(super) fn anchor(s: &State, pane: Pane, m: &MessageRow) -> Option<El> {
    if pane.is_card() {
        return None;
    }
    let p = &s.conv_ui(pane).flash.panes[slot(pane)];
    let flashed = p.ts.as_deref().is_some_and(|ts| m.holds(ts)) && !p.done;
    let divider = !pane.is_thread() && m.new_divider;
    let focused =
        (s.conv_ui(pane).msg_focus.as_ref()).is_some_and(|(at, _, ts)| *at == pane && *ts == m.ts);
    (flashed || divider || focused).then(|| {
        let channel = s.conv(pane).selected.as_deref().unwrap_or_default();
        el().key(centre_target(pane, channel, m.key()).1).pin(
            Some(0.0),
            Some(0.0),
            Some(0.0),
            Some(-s.hidden_end(pane)),
        )
    })
}

/// The tint under message `ts` of `pane` while it is the highlighted one: Slack's yellow, drawn
/// whole from the start and faded out after `Motion::HIGHLIGHT_HOLD`.
pub(super) fn tint(s: &State, pane: Pane, m: &MessageRow, t: &Theme) -> Option<El> {
    if pane.is_card() {
        return None;
    }
    let p = &s.conv_ui(pane).flash.panes[slot(pane)];
    if !p.ts.as_deref().is_some_and(|ts| m.holds(ts)) || p.done {
        return None;
    }
    let token = match pane.slot {
        Slot::Channel => TOKEN_CHANNEL,
        Slot::Thread => TOKEN_THREAD,
        Slot::Card(_) => TOKEN_THREAD,
    };
    Some(
        el().key("flash")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .fill(t.row_flash)
            .opacity(if p.fading { 0.0 } else { 1.0 })
            .opacity_motion(Motion::flash(token))
            // The fade starts once the whole tint was seen: a change committed while it mounts,
            // or inside a pane still opening, would skip the transition (and its delay).
            .on_mount(move |s: &mut State, tx: &mut Tx| {
                if let Some(ts) = s.conv_ui(pane).flash.panes[slot(pane)].ts.clone() {
                    arm(tx, pane, ts, tx.clock());
                }
            })
            .on_anim_complete(move |s: &mut State, tok: u64, finished: bool, _: &mut Tx| {
                if finished && tok == token {
                    s.flash_finished(pane);
                }
            }),
    )
}

/// Starts `pane`'s fade for the tint of message `ts` once `Motion::ENTRANCE` has passed since
/// `since` (the clock when it mounted), checked after each presented frame.
fn arm(tx: &mut Tx, pane: Pane, ts: String, since: f64) {
    tx.after_presented(move |s: &mut State, _, tx: &mut Tx| {
        if tx.clock() - since < Motion::ENTRANCE.as_secs_f64() {
            arm(tx, pane, ts, since);
        } else if s.conv_ui(pane).flash.panes[slot(pane)].ts.as_deref() == Some(ts.as_str()) {
            s.conv_ui_mut(pane).flash.panes[slot(pane)].fading = true;
        }
    });
}

/// Waits, a frame at a time, for the highlighted row of `pane` to join its mounted list, then
/// centres it. Ends with the flash: core clears the highlight when the row cannot come.
fn await_row(tx: &mut Tx, pane: Pane) {
    tx.after_presented(move |s: &mut State, _, tx: &mut Tx| {
        let p = &s.conv_ui(pane).flash.panes[slot(pane)];
        if p.ts.is_none() || p.centred || p.done {
            return;
        }
        if s.flash_row(pane).is_some() {
            s.centre(pane, tx);
        } else {
            await_row(tx, pane);
        }
    });
}

/// The scroll scope and row key of message `ts` in `pane` (the thread pane keys its rows apart).
pub(super) fn row_target(pane: Pane, channel: &str, ts: &str) -> (String, String) {
    match pane.slot {
        Slot::Channel => (super::messages::scope_key(channel), ts.to_string()),
        // Within the list: a card's own rows go through `State::card_target`.
        Slot::Card(_) => (
            super::views::THREADS_SCOPE.to_string(),
            format!("card-{ts}"),
        ),
        Slot::Thread => (
            super::thread::scope_key().to_string(),
            super::thread::row_key(ts),
        ),
    }
}
