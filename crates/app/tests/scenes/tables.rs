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

/// The long table opened all the way: only "Show fewer rows" is left.
pub fn fewer(rt: &mut Runtime<State>) {
    long(rt);
    for _ in 0..2 {
        let live = rt.elements().into_iter().filter(|e| !e.exiting);
        let keys = live.filter_map(|e| e.key);
        let Some(more) = keys
            .filter(|k| k.ends_with("-more"))
            .find(|k| k.starts_with("block-"))
        else {
            break;
        };
        // By keyboard: the button is scrolled into sight.
        rt.update(move |_, tx| tx.focus(more, true));
        super::support::settle(rt);
        crate::support::space(rt);
        super::support::settle(rt);
    }
}
