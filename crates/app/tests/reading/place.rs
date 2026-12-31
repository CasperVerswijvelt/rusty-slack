//! Back returns a side list to its place, also when its rows changed meanwhile: a tab each has
//! one of its own, and a fresh open starts at the top.

use rune::{Env, Key, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{Command, LaterTab, ViewKind, ViewStatus};

use crate::support;
use support::{open_tab, press, step, wait};

/// A window low enough that a handful of saved messages scrolls.
fn low() -> Runtime<State> {
    let mut rt = Runtime::new(
        support::demo_state(),
        ui::view,
        (1200.0, 360.0),
        Env::new(true, 1.0),
    );
    rt.on_key = Some(ui::on_key);
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    rt
}

fn later(s: &State, tab: LaterTab) -> Option<Vec<(String, String)>> {
    let d = s.view_state().side.as_ref()?;
    let items = d.later()?.iter();
    (d.kind == ViewKind::Later(tab) && d.state == ViewStatus::Ready)
        .then(|| items.map(|i| (i.channel.clone(), i.ts.clone())).collect())
}

/// Waits for Later's `tab` with `count` items, and returns them.
fn listed(rt: &mut Runtime<State>, tab: LaterTab, count: usize) -> Vec<(String, String)> {
    wait(rt, "the Later list", |s| {
        later(s, tab).is_some_and(|l| l.len() == count)
    });
    later(&rt.state, tab).unwrap()
}

/// Saves the open conversation's messages and opens Later on them.
fn saved() -> (Runtime<State>, Vec<(String, String)>) {
    let mut rt = low();
    wait(&mut rt, "messages", |s| !s.view_state().messages.is_empty());
    let v = rt.state.view_state();
    let channel = v.selected.clone().unwrap();
    let newest = v.messages.iter().rev().take(9);
    let ts: Vec<String> = newest.map(|m| m.ts.clone()).collect();
    for ts in ts {
        let channel = channel.clone();
        rt.state.send(Command::SaveMessage { channel, ts });
    }
    open_tab(&mut rt, "Later");
    wait(&mut rt, "saved messages", |s| {
        later(s, LaterTab::InProgress).is_some_and(|l| l.len() >= 10)
    });
    let items = later(&rt.state, LaterTab::InProgress).unwrap();
    (rt, items)
}

/// The Later rows in sight, top first: key and top edge.
fn rows(rt: &Runtime<State>) -> Vec<(String, f32)> {
    let mut rows: Vec<_> = (rt.elements().into_iter())
        .filter(|e| !e.exiting && e.visible[3] > 1.0)
        .filter_map(|e| Some((e.key?, e.rect[1])))
        .filter(|(key, _)| key.starts_with("later-item-"))
        .collect();
    rows.sort_by(|a, b| a.1.total_cmp(&b.1));
    rows
}

fn frames(rt: &mut Runtime<State>) {
    for _ in 0..60 {
        step(rt, 1.0 / 60.0);
    }
}

fn scroll(rt: &mut Runtime<State>, by: f32) {
    rt.wheel(180.0, 250.0, by);
    frames(rt);
}

fn home(rt: &mut Runtime<State>) {
    rt.click("rail-tile-Home");
    wait(rt, "home", |s| s.view_state().side.is_none());
}

fn back(rt: &mut Runtime<State>) {
    press(rt, Key::Command('['), Mods::CMD);
}

fn complete(rt: &mut Runtime<State>, item: &(String, String)) {
    let (channel, ts) = item.clone();
    rt.state.send(Command::CompleteSaved { channel, ts });
}

fn key((channel, ts): &(String, String)) -> String {
    format!("later-item-{channel}-{ts}")
}

#[test]
fn back_to_a_changed_side_list_keeps_the_row_or_starts_at_the_top() {
    let (mut rt, items) = saved();
    let n = items.len();
    scroll(&mut rt, -150.0);
    let left = rows(&rt)[0].clone();
    assert_ne!(left.0, key(&items[0]), "the list scrolled");

    // A row above goes: the row left at the top is where it was.
    home(&mut rt);
    complete(&mut rt, &items[0]);
    back(&mut rt);
    listed(&mut rt, LaterTab::InProgress, n - 1);
    assert_eq!(rows(&rt)[0], left);

    // That row goes: no other place is made up, the list starts at its top.
    home(&mut rt);
    let gone = items.iter().find(|i| key(i) == left.0).unwrap().clone();
    complete(&mut rt, &gone);
    back(&mut rt);
    let now = listed(&mut rt, LaterTab::InProgress, n - 2);
    assert_eq!(rows(&rt)[0].0, key(&now[0]));

    scroll(&mut rt, -150.0);
    assert_ne!(rows(&rt)[0].0, key(&now[0]));
    home(&mut rt);
    open_tab(&mut rt, "Later");
    listed(&mut rt, LaterTab::InProgress, n - 2);
    assert_eq!(rows(&rt)[0].0, key(&now[0]), "a fresh open");
}

#[test]
fn each_later_tab_keeps_a_place_of_its_own() {
    let (mut rt, items) = saved();
    let done = items.len() / 2;
    for item in &items[..done] {
        complete(&mut rt, item);
    }
    listed(&mut rt, LaterTab::InProgress, items.len() - done);
    scroll(&mut rt, -150.0);
    let left = rows(&rt)[0].clone();

    rt.click("later-tab-completed");
    wait(&mut rt, "completed", |s| {
        later(s, LaterTab::Completed).is_some_and(|l| l.len() >= done)
    });
    let top = rows(&rt)[0].clone();
    scroll(&mut rt, -150.0);
    assert_ne!(rows(&rt)[0], top, "the other tab scrolled");

    home(&mut rt);
    back(&mut rt);
    wait(&mut rt, "completed again", |s| {
        later(s, LaterTab::Completed).is_some()
    });
    back(&mut rt);
    listed(&mut rt, LaterTab::InProgress, items.len() - done);
    assert_eq!(rows(&rt)[0], left);
}
