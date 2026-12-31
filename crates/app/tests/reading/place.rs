//! Back returns a side list to its place, also when its rows changed meanwhile: a tab each has
//! one of its own, and a fresh open starts at the top.

use rune::{Env, Key, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{Command, DraftsTab, LaterTab, PeopleTab, ViewKind, ViewStatus};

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

/// A window of `height`, past the first sync.
fn pane(height: f32) -> Runtime<State> {
    let mut rt = Runtime::new(
        support::demo_state(),
        ui::view,
        (1200.0, height),
        Env::new(true, 1.0),
    );
    rt.on_key = Some(ui::on_key);
    rt.poll = Some(ui::poll);
    rt.frame(0.0);
    support::wait_synced(&mut rt);
    // A first visit: Back from a view opened next has somewhere to go.
    rt.state.send(Command::OpenChannel("CDEMORND".into()));
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMORND")
    });
    rt
}

/// The rows keyed `prefix` in sight, top first.
fn seen(rt: &Runtime<State>, prefix: &str) -> Vec<(String, f32)> {
    let mut rows: Vec<_> = (rt.elements().into_iter())
        .filter(|e| !e.exiting && e.visible[3] > 1.0)
        .filter_map(|e| Some((e.key?, e.rect[1])))
        .filter(|(key, _)| key.starts_with(prefix))
        .collect();
    rows.sort_by(|a, b| a.1.total_cmp(&b.1));
    rows
}

fn scroll_pane(rt: &mut Runtime<State>, height: f32, by: f32) {
    rt.wheel(700.0, height - 60.0, by);
    frames(rt);
}

fn forward(rt: &mut Runtime<State>) {
    press(rt, Key::Command(']'), Mods::CMD);
}

fn gone(rt: &mut Runtime<State>) {
    wait(rt, "the conversation", |s| s.view_state().view.is_none());
    frames(rt);
}

fn there(rt: &mut Runtime<State>, kind: ViewKind) {
    wait(rt, "the view", |s| {
        s.view_state().view.as_ref().is_some_and(|d| d.kind == kind)
    });
    frames(rt);
}

#[test]
fn back_and_forward_return_drafts_to_their_place() {
    const H: f32 = 300.0;
    let drafts = ViewKind::Drafts(DraftsTab::Drafts);
    let mut rt = pane(H);
    rt.click("top-drafts");
    there(&mut rt, drafts);
    let top = seen(&rt, "draft-open-")[0].clone();
    scroll_pane(&mut rt, H, -100.0);
    let left = seen(&rt, "draft-open-")[0].clone();
    assert_ne!(left, top, "the list scrolled");

    let open = seen(&rt, "draft-open-")[1].0.clone();
    rt.click(&open);
    gone(&mut rt);
    back(&mut rt);
    there(&mut rt, drafts);
    assert_eq!(seen(&rt, "draft-open-")[0], left);
    forward(&mut rt);
    gone(&mut rt);
    back(&mut rt);
    there(&mut rt, drafts);
    assert_eq!(seen(&rt, "draft-open-")[0], left);
    // Forward onto the list, too.
    back(&mut rt);
    gone(&mut rt);
    forward(&mut rt);
    there(&mut rt, drafts);
    assert_eq!(seen(&rt, "draft-open-")[0], left);

    // Another tab and back opens from the top.
    let sent = ViewKind::Drafts(DraftsTab::Sent);
    rt.click("drafts-tab-sent");
    there(&mut rt, sent);
    let newest = seen(&rt, "sent-row-")[0].clone();
    scroll_pane(&mut rt, H, -100.0);
    assert_ne!(seen(&rt, "sent-row-")[0], newest, "Sent scrolled");
    rt.click("drafts-tab-drafts");
    there(&mut rt, drafts);
    assert_eq!(seen(&rt, "draft-open-")[0], top, "a tab switch");
    rt.click("drafts-tab-sent");
    there(&mut rt, sent);
    assert_eq!(seen(&rt, "sent-row-")[0], newest, "a tab switch");
    rt.click("drafts-tab-drafts");
    there(&mut rt, drafts);
    scroll_pane(&mut rt, H, -100.0);
    let left = seen(&rt, "draft-open-")[0].0.clone();

    // The row left at the top goes: the list starts at its top.
    home(&mut rt);
    gone(&mut rt);
    let key = left.trim_start_matches("draft-open-").to_string();
    let text = String::new();
    rt.state.send(Command::SaveDraft { key, text });
    frames(&mut rt);
    back(&mut rt);
    there(&mut rt, drafts);
    let now = seen(&rt, "draft-open-");
    assert!(now.iter().all(|r| r.0 != left), "{now:?}");
    assert_eq!(now[0].1, top.1);
}

#[test]
fn back_returns_scheduled_to_its_place() {
    const H: f32 = 200.0;
    let mut rt = pane(H);
    rt.state.send(Command::OpenView(ViewKind::Scheduled));
    there(&mut rt, ViewKind::Scheduled);
    let top = seen(&rt, "scheduled-row-")[0].clone();
    scroll_pane(&mut rt, H, -40.0);
    let left = seen(&rt, "scheduled-row-")[0].clone();
    assert_ne!(left, top, "the list scrolled");
    // The rail is out of reach in so low a window.
    let general = Command::OpenChannel("CDEMOGEN".into());
    rt.state.send(general);
    gone(&mut rt);
    back(&mut rt);
    there(&mut rt, ViewKind::Scheduled);
    assert_eq!(seen(&rt, "scheduled-row-")[0], left);
}

fn people(s: &State) -> Option<&slack_core::PeopleView> {
    s.view_state().view.as_ref()?.people()
}

#[test]
fn back_and_forward_return_people_to_their_place() {
    const H: f32 = 360.0;
    let mut rt = pane(H);
    rt.click("top-people");
    wait(&mut rt, "the people", |s| {
        people(s).is_some_and(|p| p.people.len() > 5)
    });
    frames(&mut rt);
    let top = seen(&rt, "people-row-")[0].clone();
    scroll_pane(&mut rt, H, -150.0);
    let left = seen(&rt, "people-row-")[0].clone();
    assert_ne!(left, top, "the list scrolled");

    home(&mut rt);
    gone(&mut rt);
    back(&mut rt);
    there(&mut rt, ViewKind::People);
    assert_eq!(seen(&rt, "people-row-")[0], left);
    forward(&mut rt);
    gone(&mut rt);
    back(&mut rt);
    there(&mut rt, ViewKind::People);
    assert_eq!(seen(&rt, "people-row-")[0], left);
    // Forward onto the list, too.
    back(&mut rt);
    gone(&mut rt);
    forward(&mut rt);
    there(&mut rt, ViewKind::People);
    assert_eq!(seen(&rt, "people-row-")[0], left);

    // Another tab and back opens from the top.
    for (slug, tab) in [
        ("people-tab-User groups", PeopleTab::Groups),
        ("people-tab-People", PeopleTab::People),
    ] {
        rt.click(slug);
        wait(&mut rt, "the tab", |s| {
            people(s).is_some_and(|p| p.tab == tab)
        });
        frames(&mut rt);
    }
    assert_eq!(seen(&rt, "people-row-")[0], top, "a tab switch");
    scroll_pane(&mut rt, H, -150.0);

    // The sidebar row opens it from the top.
    home(&mut rt);
    gone(&mut rt);
    rt.click("top-people");
    there(&mut rt, ViewKind::People);
    assert_eq!(seen(&rt, "people-row-")[0], top, "a fresh open");

    // A search changed in between starts at the top.
    scroll_pane(&mut rt, H, -150.0);
    home(&mut rt);
    gone(&mut rt);
    let query = "a".to_string();
    rt.state.send(Command::SetPeopleQuery { query });
    frames(&mut rt);
    back(&mut rt);
    there(&mut rt, ViewKind::People);
    let now = seen(&rt, "people-row-");
    assert_eq!(now[0].1, top.1, "{now:?}");
}
