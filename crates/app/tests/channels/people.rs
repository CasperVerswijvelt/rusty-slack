//! The People view (T5): the key opens it in the find field, the keyboard picks a row. Headless,
//! on demo data.

use crate::support;
use rune::{Env, Key, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{Command, PeopleTab, PeopleView, ViewKind};
use support::{count, demo_runtime_keys, focused_key, has_text, press, settle, type_text, wait};

const FIND: &str = "people-find";
const CMD_SHIFT: Mods = Mods {
    cmd: true,
    shift: true,
    ..Mods::NONE
};

fn shown(s: &State) -> Option<&PeopleView> {
    s.view_state().view.as_ref()?.people()
}

fn view(rt: &Runtime<State>) -> PeopleView {
    shown(&rt.state).expect("the People view").clone()
}

fn open() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    press(&mut rt, Key::Command('e'), CMD_SHIFT);
    wait(&mut rt, "the people", |s| {
        shown(s).is_some_and(|p| p.people.len() > 2)
    });
    rt
}

fn opened_profiles(rt: &Runtime<State>, id: &str) -> usize {
    count(
        rt,
        |c| matches!(c, Command::OpenFullProfile { user_id } if user_id == id),
    )
}

#[test]
fn the_key_opens_it_with_the_find_field_focused() {
    let mut rt = open();
    assert_eq!(focused_key(&rt).as_deref(), Some(FIND));
    // Again, with the focus elsewhere or not: back in the field.
    press(&mut rt, Key::Command('e'), CMD_SHIFT);
    settle(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some(FIND));
}

#[test]
fn the_sidebar_row_opens_it() {
    let mut rt = demo_runtime_keys();
    rt.click("top-people");
    wait(&mut rt, "the people", |s| shown(s).is_some());
    assert_eq!(focused_key(&rt).as_deref(), Some(FIND));
}

#[test]
fn up_down_and_enter_work_from_the_field() {
    let mut rt = open();
    let people = view(&rt).people;
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Up, Mods::NONE);
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(opened_profiles(&rt, &people[1].person.user), 1);
}

/// The find field keeps the focus beside the profile it opened: Esc clears its text first, and
/// on an empty field closes the profile.
#[test]
fn escape_from_the_find_field_closes_the_profile() {
    let mut rt = open();
    let name = view(&rt).people[2].person.name.clone();
    type_text(&mut rt, &name);
    wait(&mut rt, "the match", |s| {
        shown(s).is_some_and(|p| p.query == name && p.people[0].person.name == name)
    });
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Enter, Mods::NONE);
    wait(&mut rt, "the profile", |s| {
        s.view_state().full_profile.is_some()
    });
    assert_eq!(focused_key(&rt).as_deref(), Some(FIND));
    press(&mut rt, Key::Escape, Mods::NONE);
    wait(&mut rt, "everyone again", |s| {
        shown(s).is_some_and(|p| p.query.is_empty())
    });
    assert!(rt.state.view_state().full_profile.is_some());
    press(&mut rt, Key::Escape, Mods::NONE);
    wait(&mut rt, "the profile to close", |s| {
        s.view_state().full_profile.is_none()
    });
    assert!(shown(&rt.state).is_some());
}

#[test]
fn typing_finds_and_escape_clears() {
    let mut rt = open();
    let all = view(&rt).people.len();
    let name = view(&rt).people[2].person.name.clone();
    type_text(&mut rt, &name);
    wait(&mut rt, "the match", |s| {
        shown(s).is_some_and(|p| p.query == name && p.people.len() < all)
    });
    press(&mut rt, Key::Escape, Mods::NONE);
    wait(&mut rt, "everyone again", |s| {
        shown(s).is_some_and(|p| p.query.is_empty() && p.people.len() >= all)
    });
    // A second Esc changes nothing: the view stays.
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(shown(&rt.state).is_some());
}

#[test]
fn back_and_forward_restore_the_find_text_and_tab() {
    let mut rt = open();
    type_text(&mut rt, "de");
    rt.click("people-tab-User groups");
    wait(&mut rt, "the groups", |s| {
        shown(s).is_some_and(|p| p.tab == PeopleTab::Groups && !p.groups.is_empty())
    });
    let id = view(&rt).groups[0].id.clone();
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(
        count(
            &rt,
            |c| matches!(c, Command::OpenGroup { id: g } if *g == id)
        ),
        1
    );
    wait(&mut rt, "the dialog", |s| s.view_state().group.is_some());
    press(&mut rt, Key::Escape, Mods::NONE);
    wait(&mut rt, "the dialog to close", |s| {
        s.view_state().group.is_none()
    });
    press(&mut rt, Key::Command('t'), CMD_SHIFT);
    wait(&mut rt, "Threads", |s| {
        s.shown_view() == Some(ViewKind::Threads)
    });
    press(&mut rt, Key::Command('['), Mods::CMD);
    wait(&mut rt, "People again", |s| {
        shown(s).is_some_and(|p| p.query == "de" && p.tab == PeopleTab::Groups)
    });
    assert_eq!(focused_key(&rt).as_deref(), Some(FIND));
    type_text(&mut rt, "s");
    wait(&mut rt, "the typed letter", |s| {
        shown(s).is_some_and(|p| p.query == "des")
    });
}

#[test]
fn no_user_groups_says_so() {
    let mut rt = open();
    rt.click("people-tab-User groups");
    wait(&mut rt, "the groups tab", |s| {
        shown(s).is_some_and(|p| p.tab == PeopleTab::Groups)
    });
    // The field still has the keys after the tab click.
    assert_eq!(focused_key(&rt).as_deref(), Some(FIND));
    type_text(&mut rt, "zzzz");
    wait(&mut rt, "no match", |s| {
        shown(s).is_some_and(|p| p.query == "zzzz" && p.groups.is_empty())
    });
    assert!(has_text(&rt, "No user group matches \u{201c}zzzz\u{201d}."));
}

fn switch(rt: &mut Runtime<State>, team: &str, channel: &str) {
    rt.state.notification_clicked_in(team, channel, None);
    rt.invalidate();
    settle(rt);
}

#[test]
fn the_find_field_follows_the_workspace() {
    let mut state = State::demo(None, false, chrono_tz::Tz::UTC, None);
    state.record_commands();
    let mut rt = support::launch(state, true);
    wait(&mut rt, "the channels", |s| {
        s.view_state().selected.is_some()
    });
    let channel = rt.state.view_state().selected.clone().unwrap();
    let find = |rt: &mut Runtime<State>, text: &str| {
        press(rt, Key::Command('e'), CMD_SHIFT);
        wait(rt, "the view", |s| shown(s).is_some());
        type_text(rt, text);
        let text = text.to_string();
        wait(rt, "the query", move |s| {
            shown(s).is_some_and(|p| p.query == text)
        });
    };
    let field = |rt: &Runtime<State>| rt.state.people_field().to_string();
    find(&mut rt, "de");
    switch(&mut rt, "TDEMO2", "CNWLGEN");
    find(&mut rt, "zz");
    // A notification closes the view in the workspace it opens: the rail keys do not.
    press(&mut rt, Key::Command('1'), Mods::CMD);
    settle(&mut rt);
    assert_eq!(field(&rt), "de", "{channel}");
    press(&mut rt, Key::Command('2'), Mods::CMD);
    settle(&mut rt);
    assert_eq!(field(&rt), "zz");
    press(&mut rt, Key::Escape, Mods::NONE);
    wait(&mut rt, "the filter off", |s| {
        shown(s).is_some_and(|p| p.query.is_empty())
    });
    assert_eq!(field(&rt), "");
}

/// Leaves People for Threads and comes Back.
fn away_and_back(rt: &mut Runtime<State>) {
    press(rt, Key::Command('t'), CMD_SHIFT);
    wait(rt, "Threads", |s| s.shown_view() == Some(ViewKind::Threads));
    press(rt, Key::Command('['), Mods::CMD);
    wait(rt, "People again", |s| shown(s).is_some());
    settle(rt);
}

fn low() -> Runtime<State> {
    let mut rt = Runtime::new(
        support::demo_state(),
        ui::view,
        (1200.0, 420.0),
        Env::new(true, 1.0),
    );
    rt.on_key = Some(ui::on_key);
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    press(&mut rt, Key::Command('e'), CMD_SHIFT);
    wait(&mut rt, "the people", |s| {
        shown(s).is_some_and(|p| p.people.len() > 6)
    });
    settle(&mut rt);
    rt
}

fn in_sight(rt: &Runtime<State>, id: &str) -> bool {
    support::info(rt, &format!("people-row-{id}")).is_some_and(|e| e.visible[3] > e.rect[3] / 2.0)
}

#[test]
fn back_keeps_the_highlight_with_the_place() {
    let mut rt = low();
    let people = view(&rt).people;
    let last = people.last().unwrap().person.user.clone();
    // Up from the first wraps to the last, far down the list.
    press(&mut rt, Key::Up, Mods::NONE);
    settle(&mut rt);
    away_and_back(&mut rt);
    assert!(in_sight(&rt, &last));
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(opened_profiles(&rt, &last), 1);
}

/// Scrolled by the wheel with no row picked, Enter after Back opens one in view.
#[test]
fn back_to_a_wheeled_list_highlights_a_person_in_view() {
    let mut rt = low();
    let first = view(&rt).people[0].person.user.clone();
    let list = support::info(&rt, "people-rows").expect("the list").visible;
    rt.wheel(list[0] + list[2] / 2.0, list[1] + list[3] / 2.0, -100_000.0);
    settle(&mut rt);
    assert!(!in_sight(&rt, &first), "the list did not scroll");
    away_and_back(&mut rt);
    press(&mut rt, Key::Enter, Mods::NONE);
    let opened = rt.state.sent_commands().iter().find_map(|c| match c {
        Command::OpenFullProfile { user_id } => Some(user_id.clone()),
        _ => None,
    });
    let opened = opened.expect("a profile");
    assert!(in_sight(&rt, &opened), "{opened} is out of sight");
}
