//! The arrow cursor of a list is where a screen reader is, and the list says which row is open.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, DraftsTab, ViewKind};
use support::{demo_runtime_keys, press, reader, settle, wait, wait_synced};

fn open(kind: ViewKind) -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    wait_synced(&mut rt);
    rt.state.send(Command::OpenView(kind));
    // Ready, not only shown: a list still loading has no row for an arrow to reach.
    wait(&mut rt, "the view", |s| {
        let v = s.view_state();
        [&v.view, &v.side]
            .into_iter()
            .flatten()
            .any(|d| d.kind == kind && d.state == slack_core::ViewStatus::Ready)
    });
    // The box lets go of the keys.
    rt.update(|_, tx| tx.blur());
    settle(&mut rt);
    rt
}

fn key(rt: &mut Runtime<State>, key: Key) {
    press(rt, key, Mods::NONE);
    settle(rt);
}

fn read(rt: &Runtime<State>) -> String {
    reader(rt).label().unwrap_or_default().to_string()
}

#[test]
fn the_reader_follows_the_arrows_of_the_view_lists() {
    for kind in [
        ViewKind::Activity(slack_core::ActivityFilter::All),
        ViewKind::Drafts(DraftsTab::Drafts),
        ViewKind::Scheduled,
        ViewKind::Unreads,
    ] {
        let mut rt = open(kind);
        key(&mut rt, Key::Down);
        let first = read(&rt);
        assert!(!first.is_empty(), "{kind:?}");
        key(&mut rt, Key::Down);
        assert_ne!(read(&rt), first, "{kind:?}");
        key(&mut rt, Key::Up);
        assert_eq!(read(&rt), first, "{kind:?}");
        // The real focus takes the reader back.
        key(&mut rt, Key::Tab);
        assert_ne!(read(&rt), first, "{kind:?}");
    }
}

fn selected_rows(rt: &Runtime<State>, prefix: &str) -> Vec<String> {
    let labels: Vec<String> = (rt.elements().into_iter())
        .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with(prefix)))
        .filter_map(|e| e.label)
        .collect();
    (rt.accessibility_tree().nodes.into_iter())
        .filter(|(_, n)| n.is_selected() == Some(true))
        .filter_map(|(_, n)| n.label().map(str::to_owned))
        .filter(|l| labels.contains(l))
        .collect()
}

#[test]
fn the_opened_activity_and_later_row_is_selected() {
    for (kind, prefix) in [
        (
            ViewKind::Activity(slack_core::ActivityFilter::All),
            "activity-item-",
        ),
        (
            ViewKind::Later(slack_core::LaterTab::InProgress),
            "later-item-",
        ),
    ] {
        let mut rt = open(kind);
        assert!(selected_rows(&rt, prefix).is_empty());
        let row = (rt.elements().into_iter())
            .filter_map(|e| e.key)
            .find(|k| k.starts_with(prefix))
            .expect("a row");
        rt.click(&row);
        let before = rt.state.view_state().selected.clone();
        for _ in 0..3 {
            wait(&mut rt, "the conversation", |s| {
                s.view_state().selected.is_some() || before.is_none()
            });
        }
        assert_eq!(selected_rows(&rt, prefix).len(), 1, "{kind:?}");
    }
}
