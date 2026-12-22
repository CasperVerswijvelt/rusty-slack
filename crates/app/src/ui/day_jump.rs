//! The day chip's "Jump to" menu, the scroll after a day jump, and the midnight that moves
//! "Today". What a jump means (which message, which window) is `slack_core` (`JumpToDate`); this
//! opens the menu, scrolls the day's chip to the top of the list once core says so, and wakes at
//! local midnight so the chips' words follow the date.

use super::{
    Pane, State, day_chip,
    menu::{Anchor, Item, Menu},
    messages::LIST_KEY,
    theme::*,
};
use chrono::{DateTime, Utc};
use rune::{Tx, WakeKey};
use rune_kit::Placement;
use slack_core::{Command, JumpTarget, ViewState, day_in, next_midnight};

/// The wake at the next local midnight.
const MIDNIGHT: WakeKey = WakeKey::new(1);
const MENU_W: f32 = z(300.0);

/// What the UI keeps of a day jump, per workspace.
#[derive(Default)]
pub struct DayJump {
    /// The last `DayScroll::seq` taken from the view.
    seen: u64,
    /// A scroll to do on the next wake-up: the row (`None`: the bottom).
    pending: Option<Option<String>>,
}

impl State {
    /// The view changed: a new day scroll waits for the commit that draws its rows.
    pub(super) fn day_scroll_taken(&mut self, next: &ViewState) {
        if let Some(d) = next
            .day_scroll
            .as_ref()
            .filter(|d| d.seq != self.day_jump.seen)
        {
            self.day_jump.seen = d.seq;
            self.day_jump.pending = Some(d.to.clone());
        }
    }

    /// Does the scroll the last view asked for. The jumped rows are in this commit, so the chip
    /// lands at the top in the frame that first draws them, at once.
    pub(super) fn apply_day_scroll(&mut self, tx: &mut Tx) {
        match self.day_jump.pending.take() {
            Some(Some(ts)) => {
                // A list that sticks to its end would take the row back down.
                tx.release_stick_bottom(LIST_KEY);
                tx.scroll_key_to(day_chip::key(Pane::Channel, &ts), 0.0);
            }
            Some(None) => tx.scroll_to_bottom_instant(LIST_KEY),
            None => {}
        }
    }

    /// Opens the jump menu under the chip keyed `anchor`.
    pub(super) fn open_day_menu(&mut self, anchor: String) {
        let Some(channel) = self.view.selected.clone() else {
            return;
        };
        let entry = |key: &str, label: &str, target: JumpTarget| {
            let channel = channel.clone();
            Item::new(format!("day-jump-{key}"), label).on(move |s: &mut State, tx: &mut Tx| {
                s.command(Command::JumpToDate {
                    channel: channel.clone(),
                    target,
                    now: wall_now(tx),
                    tz: s.tz,
                })
            })
        };
        let items = vec![
            Item::header("Jump to..."),
            entry("today", "Today", JumpTarget::Today),
            entry("yesterday", "Yesterday", JumpTarget::Yesterday),
            entry("last-week", "Last week", JumpTarget::LastWeek),
            entry("last-month", "Last month", JumpTarget::LastMonth),
            entry("beginning", "The very beginning", JumpTarget::Beginning),
        ];
        self.open_menu(
            Menu::new(
                "day-menu",
                Anchor::Element {
                    key: anchor,
                    placement: Placement::BottomStart,
                    gap: MENU_GAP,
                },
                items,
            )
            .width(MENU_W),
        );
    }

    /// Wakes at the next local midnight, also after sleep (a wall-clock wake, no polling).
    pub(super) fn arm_midnight(&self, tx: &mut Tx) {
        tx.wake_at_wall_time_key(MIDNIGHT, next_midnight(wall_now(tx), self.tz).into());
    }
}

fn wall_now(tx: &Tx) -> DateTime<Utc> {
    tx.wall_time().into()
}

/// `AppSpec.poll`: the local day changed, so "Today" and "Yesterday" are redrawn, and the next
/// midnight is armed. True when the day moved.
pub fn poll(s: &mut State, _clock: f64, tx: &mut Tx) -> bool {
    let today = day_in(wall_now(tx), s.tz);
    let moved = today != s.today;
    s.today = today;
    s.arm_midnight(tx);
    moved
}
