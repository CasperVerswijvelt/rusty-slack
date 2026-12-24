//! Scenes of the search results' filter chips, sort and pickers.

use super::messaging::search_for;
use super::*;
use slack_core::SearchStatus;

fn settle(rt: &mut Runtime<State>) {
    rt.invalidate();
    for _ in 0..20 {
        rt.frame(0.05);
    }
}

fn click(rt: &mut Runtime<State>, key: &str) {
    rt.click(key);
    rt.frame(1.0 / 60.0);
    settle(rt);
}

pub fn rest(rt: &mut Runtime<State>) {
    search_for(rt, "deploy");
}

pub fn from_picker(rt: &mut Runtime<State>) {
    search_for(rt, "deploy");
    click(rt, "search-chip-from-open");
    support::wait(rt, "people", |s| {
        s.view_state()
            .search
            .as_ref()
            .is_some_and(|v| v.people_options.is_some())
    });
}

pub fn in_picker(rt: &mut Runtime<State>) {
    search_for(rt, "deploy");
    click(rt, "search-chip-in-open");
}

pub fn calendar(rt: &mut Runtime<State>) {
    search_for(rt, "deploy");
    click(rt, "search-chip-date-open");
    click(rt, "search-date-after");
}

pub fn date_menu(rt: &mut Runtime<State>) {
    search_for(rt, "deploy");
    click(rt, "search-chip-date-open");
}

pub fn sort_menu(rt: &mut Runtime<State>) {
    search_for(rt, "deploy");
    click(rt, "search-sort");
}

pub fn filters_set(rt: &mut Runtime<State>) {
    search_for(rt, "from:grace deploy");
    click(rt, "search-chip-date-open");
    click(rt, "search-date-last-30-days");
    support::wait(rt, "the date filter", |s| {
        s.view_state()
            .search
            .as_ref()
            .is_some_and(|v| v.query.contains("after:") && v.current().status == SearchStatus::Done)
    });
}

/// Every chip set, long values, in a narrow window.
pub fn narrow(rt: &mut Runtime<State>) {
    search_for(
        rt,
        "deploy from:grace from:ada in:#engineering in:#general after:2025-01-01 has:link has:file",
    );
}

pub fn no_results(rt: &mut Runtime<State>) {
    search_for(rt, "zzzqqqxxx from:grace");
}
