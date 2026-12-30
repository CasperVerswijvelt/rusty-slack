//! Where a list was when it left the screen, so that Back and Forward return to it. A place is
//! a row's key and the offset into it, so content that changed shows that row or the top.

use super::{State, new_message};
use rune::{El, ScrollAnchor, Tx};
use slack_core::Command;
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Places {
    /// Back or Forward changed the pane last: a list that mounts returns to its place. Anything
    /// else opens it at the top.
    back: bool,
    at: HashMap<String, ScrollAnchor>,
}

impl Places {
    pub(super) fn sent(&mut self, cmd: &Command) {
        if new_message::replaces_pane(cmd) {
            self.back = matches!(cmd, Command::Back | Command::Forward);
        }
        // A new search has no places, on any tab.
        if matches!(cmd, Command::Search { page: 1, .. }) {
            self.at.retain(|k, _| !k.starts_with(SEARCH));
        }
    }
}

/// Starts the slot of a search tab's list.
pub(super) const SEARCH: &str = "search ";

/// [`keep`] for a view's or a side list's `rows`, of the shown workspace.
pub(super) fn keep_view(s: &State, list: El, rows: &str) -> El {
    keep(list, format!("{} {rows}", s.view.team_id), rows.into())
}

/// `list`, the scroll viewport over the virtual rows keyed `rows`, keeping its place as `slot`.
/// The slot names what the list holds: another workspace or query is another slot.
pub(super) fn keep(list: El, slot: String, rows: String) -> El {
    let mounted = slot.clone();
    list.on_mount(move |s: &mut State, tx: &mut Tx| {
        // Only this window scrolls.
        tx.local_only();
        if s.places.back
            && let Some(at) = s.places.at.get(&mounted)
        {
            tx.scroll_to_anchor(at.clone());
        }
    })
    .on_scroll_offset_state(move |_: &mut State, _, tx: &mut Tx| {
        let slot = slot.clone();
        tx.live_only();
        tx.read_anchors(rows.clone(), 1, move |s: &mut State, mut at, tx| {
            tx.live_only();
            if let Some(at) = at.pop() {
                s.places.at.insert(slot, at);
            }
        });
    })
}
