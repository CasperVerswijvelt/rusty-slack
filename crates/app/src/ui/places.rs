//! Where a list was when it left the screen, so that Back and Forward return to it. A place is
//! a row's key and the offset into it, so content that changed shows that row or the top.

use super::{State, new_message};
use rune::{El, ScrollAnchor, Tx, col};
use slack_core::Command;
use std::cell::Cell;
use std::collections::HashMap;
use std::fmt::Debug;

#[derive(Default)]
pub(super) struct Places {
    /// Back or Forward changed the pane last: a list that mounts returns to its place. Anything
    /// else opens it at the top.
    back: Cell<bool>,
    at: HashMap<String, ScrollAnchor>,
}

impl Places {
    pub(super) fn sent(&mut self, cmd: &Command) {
        // The People tabs change in place: the other one opens at the top, as a view's tabs do.
        if new_message::replaces_pane(cmd) || matches!(cmd, Command::SetPeopleTab(_)) {
            let back = matches!(cmd, Command::Back | Command::Forward);
            self.back.set(back);
        }
        // A new search has no places, on any tab.
        if matches!(cmd, Command::Search { page: 1, .. }) {
            self.at.retain(|k, _| !k.starts_with(SEARCH));
        }
    }

    /// Something else than Back or Forward changes what is shown, past [`Places::sent`].
    pub(super) fn opened(&self) {
        self.back.set(false);
    }
}

impl Places {
    /// Back or Forward changed the pane last.
    pub(super) fn returning(&self) -> bool {
        self.back.get()
    }

    /// The place kept for [`keep_view`]'s list.
    pub(super) fn of_view(
        &self,
        team: &str,
        rows: &str,
        shows: impl Debug,
    ) -> Option<&ScrollAnchor> {
        self.at.get(&view_slot(team, rows, shows))
    }
}

fn view_slot(team: &str, rows: &str, shows: impl Debug) -> String {
    format!("{team} {rows} {shows:?}")
}

/// Starts the slot of a search tab's list.
pub(super) const SEARCH: &str = "search ";

/// [`keep`] for a view's or a side list's `rows`, of the shown workspace. `shows` is the tab,
/// sort and filters picked, each with a place of its own.
pub(super) fn keep_view(s: &State, list: El, rows: &str, shows: impl Debug) -> El {
    let slot = view_slot(&s.view.team_id, rows, shows);
    keep(list, slot, rows.into())
}

/// A side list's `list` of tab `tab`: another tab mounts anew, so Back between two tabs returns
/// to the place too.
pub(super) fn tabbed(list: El, tab: impl Debug) -> El {
    let fill = || col().w_full().grow(1.0).min_h(0.0);
    let own = fill().key(format!("{tab:?}")).child(list);
    // The fade keys what it gets: the tab's key sits inside it.
    fill().child(own)
}

/// `list`, the scroll viewport over the virtual rows keyed `rows`, keeping its place as `slot`.
/// The slot names what the list holds: another workspace or query is another slot.
pub(super) fn keep(list: El, slot: String, rows: String) -> El {
    let mounted = slot.clone();
    list.on_mount(move |s: &mut State, tx: &mut Tx| {
        // Only this window scrolls.
        tx.local_only();
        if s.places.back.get()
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
