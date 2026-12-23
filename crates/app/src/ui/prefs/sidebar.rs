//! Preferences > Sidebar: how channels are sorted, as the section header menu also sets it.

use super::{
    Prefs, Section,
    notifications::{note, section},
    page,
    rows::radio_row,
};
use crate::ui::{State, theme::*};
use rune::El;
use slack_core::{Command, Sort};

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
    page(22.0).child(
        section("Sort channels", t)
            .child(sort("prefs-sort-alpha", "Alphabetical", Sort::Alphabetical))
            .child(sort("prefs-sort-recent", "Recent activity", Sort::Recent))
            .child(note(
                "Sorting is saved to Slack, for the active workspace only. Direct messages \
                 stay sorted by recent activity.",
                t,
            )),
    )
}
