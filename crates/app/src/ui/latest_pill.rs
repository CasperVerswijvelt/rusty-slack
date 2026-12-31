//! The pill over a message list you read back in: it floats just above the message box and its
//! press goes to what is new, or to the newest message. When it shows, what it says and what
//! counts is `slack_core` (`latest_pill`); this keeps what each pane has seen and where its list
//! stands, and redraws only when the pill changes.

use super::{
    Pane, Slot, State, clickable::clickable, day_chip, icons, messages, switcher, theme::*, thread,
};
use rune::{El, Key, KeyEvent, ScrollPos, TextStyle, Tx, icon, row, text};
use rune_kit::{FloatingPlacement, Placement};
use slack_core::{
    Command, LatestJump, LatestPill, MessageRow, PillList, PillPlace, SeenTo, first_new, pill,
};
use std::sync::Arc;

const PILL_H: f32 = z(28.0);
const PILL_PAD_X: f32 = z(12.0);
const PILL_GAP: f32 = z(6.0);
const PILL_FONT: f32 = z(12.0);
const PILL_ICON: f32 = 14.0;
/// Above the message box; a toast's pill lies in this same place.
const ABOVE: f32 = z(8.0);
/// What a toast takes above the box: the pill floats over that.
const OVER_TOAST: f32 = TOAST_GAP_ABOVE + TOAST_H;

/// What one list of a window keeps for its pill.
#[derive(Default)]
pub(super) struct PillState {
    /// The conversation or thread root the rest is of.
    list: String,
    seen: SeenTo,
    place: Option<PillPlace>,
}

/// The channel list's and the thread list's.
#[derive(Default)]
pub(super) struct Pills {
    channel: PillState,
    thread: PillState,
}

/// The list of a pane, as the pill reads it.
struct Listed<'a> {
    key: &'a str,
    rows: &'a [Arc<MessageRow>],
    pill: &'a PillList,
    has_newer: bool,
}

impl State {
    fn listed(&self, pane: Pane) -> Option<Listed<'_>> {
        let v = self.conv(pane);
        match pane.slot {
            Slot::Channel => Some(Listed {
                key: v.selected.as_deref()?,
                rows: &v.messages,
                pill: &v.pill,
                has_newer: v.has_newer,
            }),
            Slot::Thread => v.thread.as_ref().map(|t| Listed {
                key: &t.root_ts,
                rows: &t.rows,
                pill: &t.pill,
                has_newer: false,
            }),
            Slot::Card(_) => None,
        }
    }

    fn pill_state(&self, pane: Pane) -> &PillState {
        let pills = &self.conv_ui(pane).pills;
        match pane.slot {
            Slot::Thread => &pills.thread,
            _ => &pills.channel,
        }
    }

    /// The pill of `pane`'s list, `None` while it shows none.
    pub(super) fn latest_pill(&self, pane: Pane) -> Option<LatestPill> {
        let listed = self.listed(pane)?;
        let state = self.pill_state(pane);
        let place = state.place.filter(|_| state.list == listed.key)?;
        pill(listed.rows, listed.pill, state.seen, place)
    }

    /// Changes what `pane` keeps. True when its pill is another one for it.
    fn pill_update(&mut self, pane: Pane, change: impl FnOnce(&mut PillState)) -> bool {
        let Some(key) = self.listed(pane).map(|l| l.key) else {
            return false;
        };
        let other = (self.pill_state(pane).list != key).then(|| key.to_string());
        let before = self.latest_pill(pane);
        let pills = &mut self.conv_ui_mut(pane).pills;
        let state = match pane.slot {
            Slot::Thread => &mut pills.thread,
            _ => &mut pills.channel,
        };
        if let Some(list) = other {
            *state = PillState {
                list,
                ..PillState::default()
            };
        }
        change(state);
        before != self.latest_pill(pane)
    }

    /// The list of `pane` stands at `pos`. True when the pill changed.
    pub(super) fn pill_placed(&mut self, pane: Pane, pos: ScrollPos) -> bool {
        let from_end = pos.max[1] - pos.offset[1];
        let place = PillPlace {
            at_bottom: from_end < 1.0,
            from_end,
            view_h: pos.viewport[1],
        };
        let Some(listed) = self.listed(pane) else {
            return false;
        };
        // At the newest message it is seen, whatever rows were last reported.
        let newest = (place.at_bottom && !listed.has_newer)
            .then(|| listed.rows.last().map(|r| (listed.pill.clone(), r.clone())))
            .flatten();
        self.pill_update(pane, |state| {
            state.place = Some(place);
            if let Some((list, row)) = newest {
                state.seen.shown(&list, &row.ts);
            }
        })
    }

    /// The list of `pane` shows rows down to `ts`. True when the pill changed.
    pub(super) fn pill_seen(&mut self, pane: Pane, ts: Option<String>) -> bool {
        let list = self.listed(pane).map(|l| l.pill.clone());
        let (Some(list), Some(ts)) = (list, ts) else {
            return false;
        };
        self.pill_update(pane, |state| {
            state.seen.shown(&list, &ts);
        })
    }

    /// Which panes of the window in turn show a pill: one that comes or goes by itself fades.
    pub(super) fn pills_shown(&self) -> [bool; 2] {
        [Slot::Channel, Slot::Thread].map(|slot| self.latest_pill(self.pane(slot)).is_some())
    }

    /// The pill was pressed: to the first new message, else to the end. The box of its pane
    /// takes the focus, as the pill goes.
    fn press_pill(&mut self, pane: Pane, tx: &mut Tx) {
        let (Some(shown), Some(listed)) = (self.latest_pill(pane), self.listed(pane)) else {
            return;
        };
        let new = matches!(shown, LatestPill::New(_))
            .then(|| first_new(listed.rows, listed.pill, self.pill_state(pane).seen))
            .flatten()
            .map(str::to_string);
        if listed.has_newer {
            let channel = listed.key.to_string();
            self.focus_composer(pane);
            self.command(Command::JumpToLatest(LatestJump {
                channel,
                first_new: new,
                focus: false,
            }));
            return;
        }
        let row = new.and_then(|ts| listed.rows.iter().find(|r| r.holds(&ts)));
        let list = match pane.slot {
            Slot::Thread => thread::list_key(listed.key),
            _ => messages::LIST_KEY.to_string(),
        };
        let target = row.map(|r| match pane.slot {
            Slot::Thread => (thread::row_key(&r.ts), day_chip::CLEAR_OF_CHIP),
            _ => {
                let cover = self.unread_bar_cover_at(&r.ts);
                (r.key().to_string(), day_chip::CLEAR_OF_CHIP + cover)
            }
        });
        self.focus_composer(pane);
        match target {
            // Clamped to the end: fewer than a screen of new ones lands at the bottom.
            Some((key, below)) => tx.scroll_key_to(key, below),
            None => tx.scroll_to_bottom_instant(list),
        }
    }

    /// End on a message of a channel pane that ends before the newest ones: the latest page
    /// loads and its newest message takes the focus. True when it does.
    pub(super) fn latest_on_end(&mut self, pane: Pane) -> bool {
        self.load_latest(pane, true)
    }

    /// A message was sent to the channel from a window that ends before the newest ones: it
    /// loads the latest page. True when it does.
    pub(super) fn latest_after_send(&mut self, pane: Pane) -> bool {
        self.load_latest(pane, false)
    }

    /// Loads the latest page where the channel pane has newer ones. True when it does.
    fn load_latest(&mut self, pane: Pane, focus: bool) -> bool {
        let v = self.conv(pane);
        let channel = v
            .selected
            .clone()
            .filter(|_| pane.slot == Slot::Channel && v.has_newer);
        let jumps = channel.is_some();
        if let Some(channel) = channel {
            self.command(Command::JumpToLatest(LatestJump {
                channel,
                first_new: None,
                focus,
            }));
        }
        jumps
    }
}

/// The strip the pill of `pane` sits in, above the element keyed `anchor`. Always there while
/// `anchor` is, so the pill fades in and out inside it.
pub(super) fn slot(s: &State, t: &Theme, pane: Pane, anchor: &str) -> El {
    // Under a covering thread the channel is out of sight.
    let covered = pane.slot == Slot::Channel && s.pane_full();
    let shown = s.latest_pill(pane).filter(|_| !covered);
    let toast = pane.slot == Slot::Channel && s.toast().is_some() && !s.dialog_open();
    let pre = pane.prefix();
    let list = s
        .listed(pane)
        .map(|l| l.key.to_string())
        .unwrap_or_default();
    let button = shown.map(|p| switcher::fade_in_out(button(t, pane, p)));
    // Another conversation's pill does not fade over from this one.
    let strip = switcher::instant(format!("{pre}pill-{list}"), row().center().children(button))
        .max_w_frac(TOAST_MAX_FRAC);
    FloatingPlacement::new(Placement::Top)
        .gap(if toast { ABOVE + OVER_TOAST } else { ABOVE })
        .apply(strip, anchor)
}

fn button(t: &Theme, pane: Pane, shown: LatestPill) -> El {
    let (fill, ink, hover) = match shown {
        LatestPill::New(_) => (t.accent_blue, t.on_accent, t.hover_on_accent),
        LatestPill::Latest => (t.pane_bg, t.text_strong, t.hover_pane),
    };
    let pill = row()
        .key(format!("{}latest-pill", pane.prefix()))
        .role("button")
        .label(shown.name())
        .h(PILL_H)
        .max_w_full()
        .px(PILL_PAD_X)
        .gap(PILL_GAP)
        .center_y()
        .radius(PILL_H / 2.0)
        .fill(fill)
        .border(1.0, t.divider)
        .shadow(2.0, 8.0, t.modal_shadow)
        .focus_ring(RING_W, t.ring_offset, t.link)
        .on_key_preview(move |s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            // Return presses a button here, as Space does.
            let enter = ev.key == Key::Enter;
            if enter {
                s.press_pill(pane, tx);
            }
            enter
        })
        .child(icon(&icons::ARROW_DOWN_14, PILL_ICON).color(ink))
        .child(
            text(shown.text())
                .font(TextStyle::new(PILL_FONT, 700.0))
                .color(ink)
                .truncate(),
        );
    // The hover toolbar of a row keeps off where it lies.
    let pill = pill.on_layout_tx(move |s: &mut State, r, tx: &mut Tx| s.latest_moved(pane, r, tx));
    clickable(
        pill,
        hover,
        Some(move |s: &mut State, tx: &mut Tx| s.press_pill(pane, tx)),
    )
}
