//! Preferences > Sidebar: the items at its top, and how channels are sorted, as the section
//! header menu also sets it.

use super::{
    Prefs, Section,
    notifications::{note, section},
    page,
    rows::{radio_group, radio_row, switch_row},
};
use crate::ui::{State, theme::*};
use rune::El;
use slack_core::{Command, Sort, TopSlot};

pub(super) const SECTION: Section = Section {
    label: "Sidebar",
    nav: "prefs-nav-sidebar",
    body: "prefs-sidebar",
    pane,
};

fn pane(s: &State, _: &Prefs, t: &Theme, _: bool) -> El {
    let current = s.view_state().sort;
    let sort = |key, label, sort: Sort| {
        let pick = move |s: &mut State| s.command(Command::SetSort(sort));
        radio_row(key, label, current == sort, pick, t)
    };
    let top = TopSlot::ALL.into_iter().map(|slot| {
        let shown = !s.settings.hidden_top.contains(&slot);
        let toggle = move |s: &mut State| s.set_choices(|set| set.set_top_hidden(slot, shown));
        let key = match slot {
            TopSlot::Unreads => "prefs-top-unreads",
            TopSlot::Threads => "prefs-top-threads",
            TopSlot::Later => "prefs-top-later",
            TopSlot::Drafts => "prefs-top-drafts",
            TopSlot::People => "prefs-top-people",
        };
        switch_row(key, slot.label(), shown, Some(toggle), None, t)
    });
    let top = section("Show at the top of the sidebar", t)
        .children(top)
        .child(note(
            "Hidden items stay in the rail's More menu, and their shortcuts still work.",
            t,
        ));
    page(22.0).child(top).child(
        section("Sort channels", t)
            .child(radio_group(
                "Sort channels",
                [
                    sort("prefs-sort-alpha", "Alphabetical", Sort::Alphabetical),
                    sort("prefs-sort-recent", "Recent activity", Sort::Recent),
                ],
            ))
            .child(note(
                "Sorting is saved to Slack, for the active workspace only. Direct messages \
                 stay sorted by recent activity.",
                t,
            )),
    )
}
