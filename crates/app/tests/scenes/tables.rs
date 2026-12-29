//! The demo's tables, at the top of #app-controls.

use super::{open_channel, wait};
use rune::Runtime;
use rusty_slack::ui::State;

/// The list at its top: the small table, the wide one and the start of the long one.
pub fn top(rt: &mut Runtime<State>) {
    open_channel(rt, "CDEMOAPP");
    wait(rt, "the tables", |s| !s.view_state().messages.is_empty());
    rt.update(|_, tx| tx.scroll_to_y("message-list", 0.0));
    super::support::settle(rt);
}

/// Further down: the end of the long table's first rows, its button and the table in a card.
pub fn long(rt: &mut Runtime<State>) {
    top(rt);
    rt.update(|_, tx| tx.scroll_to_y("message-list", 640.0));
    super::support::settle(rt);
}
