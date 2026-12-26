//! Save for later and Remind me (D7): the menu items the message More menu, the M key and a
//! Later item share. The reminder times come from `slack-core` (`remind_options_now`); a pick
//! sends `SetDue`, which saves the message when it is not saved yet.

use super::{
    Pane, State,
    menu::{Anchor, Item, Menu},
    theme::*,
};
use rune::Tx;
use rune_kit::Placement;
use slack_core::{Command, remind_options_now};

impl State {
    /// Saves message `ts` of `channel`, or takes it out of Later when it is `saved`.
    pub(super) fn toggle_save(&mut self, channel: &str, ts: &str, saved: bool) {
        let (channel, ts) = (channel.to_string(), ts.to_string());
        self.command(if saved {
            Command::UnsaveMessage { channel, ts }
        } else {
            Command::SaveMessage { channel, ts }
        });
    }

    /// The saved state of message `ts` in `pane`.
    pub(super) fn is_saved(&self, pane: Pane, ts: &str) -> bool {
        self.message_in(pane, ts).is_some_and(|m| m.saved)
    }
}

/// "Save for later", or "Remove from Later" when `saved`.
pub(super) fn save_item(channel: &str, ts: &str, saved: bool) -> Item {
    let (channel, ts) = (channel.to_string(), ts.to_string());
    Item::new(
        "menu-save",
        if saved {
            "Remove from Later"
        } else {
            "Save for later"
        },
    )
    .on(move |s: &mut State, _: &mut Tx| s.toggle_save(&channel, &ts, saved))
}

/// The reminder choices for `channel`/`ts`, one item each; with `clear`, "Remove reminder" after
/// a separator.
pub(super) fn remind_items(s: &State, channel: &str, ts: &str, clear: bool) -> Vec<Item> {
    let send = |due: Option<i64>| {
        let (channel, ts) = (channel.to_string(), ts.to_string());
        move |s: &mut State, _: &mut Tx| {
            s.command(Command::SetDue {
                channel: channel.clone(),
                ts: ts.clone(),
                due,
            })
        }
    };
    let mut items: Vec<Item> = remind_options_now(s.tz, s.settings.clock, s.settings.reminder_time)
        .into_iter()
        .enumerate()
        .map(|(i, (label, due))| Item::new(format!("remind-option-{i}"), label).on(send(Some(due))))
        .collect();
    let (c, t) = (channel.to_string(), ts.to_string());
    items.push(
        Item::new("remind-custom", "Custom...")
            .on(move |s: &mut State, tx: &mut Tx| s.open_remind_modal(c.clone(), t.clone(), tx)),
    );
    if clear {
        items.push(Item::separator());
        items.push(Item::new("remind-clear", "Remove reminder").on(send(None)));
    }
    items
}

/// The M key's menu: the reminder choices under the message's toolbar.
pub(super) fn remind_menu(s: &State, pane: Pane, channel: &str, ts: &str) -> Menu {
    Menu::new(
        "remind-menu",
        Anchor::Element {
            key: format!("{}actions-{ts}", pane.prefix()),
            placement: Placement::BottomEnd,
            gap: MENU_GAP - TOOLBAR_PAD,
        },
        remind_items(
            s,
            channel,
            ts,
            s.message_in(pane, ts).is_some_and(|m| m.reminder),
        ),
    )
    .owned_by(pane, ts)
}
