//! The 12-hour clock in a running core: given at its start, and changed by command.

use super::sync_support::*;
use slack_core::ActivityFilter;
use slack_core::{
    Command, Core, Display, HourClock, NameForm, SearchTab, Source, ViewBody, ViewKind, ViewState,
};
use std::sync::Mutex;
use std::sync::mpsc::channel;

const TWELVE: Display = Display {
    clock: HourClock::Twelve,
    names: NameForm::Display,
};

fn twelve(label: &str) -> bool {
    label.ends_with(" AM") || label.ends_with(" PM")
}

/// Every message row, search result and activity item, as (rows, results, activity).
fn labels(v: &ViewState) -> [Vec<&str>; 3] {
    let rows = v.messages.iter().map(|m| m.time_label.as_str()).collect();
    let found = v.search.as_ref().map_or_else(Vec::new, |s| {
        let rows = s.tabs.messages.rows.iter();
        rows.map(|r| r.stamp_label.as_str()).collect()
    });
    let activity = [&v.view, &v.side]
        .into_iter()
        .flatten()
        .filter_map(|d| match &d.body {
            ViewBody::Activity(a) => Some(a),
            _ => None,
        })
        .flat_map(|a| a.items.iter().map(|i| i.time_label.as_str()))
        .collect();
    [rows, found, activity]
}

fn all(v: &ViewState, clock12: bool) -> bool {
    labels(v)
        .iter()
        .all(|l| !l.is_empty() && l.iter().all(|t| twelve(t) == clock12))
}

#[test]
fn a_core_started_on_the_12_hour_clock_has_12_hour_rows_at_once() {
    let core = Core::start(
        std::path::PathBuf::new(),
        Source::Demo {
            live: false,
            workspace: slack_core::DemoWorkspace::Main,
        },
        chrono_tz::UTC,
        None,
        TWELVE.into(),
        || {},
    );
    let v = core.view();
    let [rows, ..] = labels(&v);
    assert!(
        !rows.is_empty() && rows.iter().all(|t| twelve(t)),
        "{rows:?}"
    );
}

#[test]
fn the_command_relabels_rows_search_and_activity() {
    let (tx, rx) = channel();
    let tx = Mutex::new(tx);
    let core = Core::start(
        std::path::PathBuf::new(),
        Source::Demo {
            live: false,
            workspace: slack_core::DemoWorkspace::Main,
        },
        chrono_tz::UTC,
        None,
        Default::default(),
        move || {
            let _ = tx.lock().unwrap().send(());
        },
    );
    core.send(Command::OpenView(ViewKind::Activity(ActivityFilter::All)));
    core.send(Command::Search {
        query: "the".into(),
        tab: SearchTab::Messages,
        page: 1,
    });
    wait_for(&core, &rx, |v| all(v, false));
    core.send(Command::SetDisplay(TWELVE));
    wait_for(&core, &rx, |v| all(v, true));
    core.send(Command::SetDisplay(Display::default()));
    wait_for(&core, &rx, |v| all(v, false));
}

/// Whether message rows and search results name Ada by `ada`.
fn named(v: &ViewState, ada: &str) -> bool {
    let results = v.search.as_ref().map(|s| &s.tabs.messages.rows);
    v.messages.iter().any(|m| m.author == ada)
        && results.is_some_and(|r| r.iter().any(|r| r.author == ada))
}

#[test]
fn the_command_renames_rows_and_search_results() {
    let (tx, rx) = channel();
    let tx = Mutex::new(tx);
    let core = Core::start(
        std::path::PathBuf::new(),
        Source::Demo {
            live: false,
            workspace: slack_core::DemoWorkspace::Main,
        },
        chrono_tz::UTC,
        None,
        Default::default(),
        move || {
            let _ = tx.lock().unwrap().send(());
        },
    );
    core.send(Command::Search {
        query: "the".into(),
        tab: SearchTab::Messages,
        page: 1,
    });
    wait_for(&core, &rx, |v| named(v, "ada"));
    core.send(Command::SetDisplay(Display {
        names: NameForm::Full,
        ..Display::default()
    }));
    wait_for(&core, &rx, |v| named(v, "Ada Lovelace"));
    core.send(Command::SetDisplay(Display::default()));
    wait_for(&core, &rx, |v| named(v, "ada"));
}
