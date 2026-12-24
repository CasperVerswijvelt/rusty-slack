//! The People view: known people, a find text and the user groups.

use crate::support::wait;
use rune::{Key, KeyEvent, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{PeopleTab, PeopleView};

fn shown(s: &State) -> Option<&PeopleView> {
    s.view_state().view.as_ref()?.people()
}

pub fn everyone(rt: &mut Runtime<State>) {
    rt.click("top-people");
    wait(rt, "the people", |s| {
        shown(s).is_some_and(|p| !p.people.is_empty())
    });
}

pub fn search(rt: &mut Runtime<State>) {
    everyone(rt);
    rt.key(KeyEvent {
        key: Key::Text("ar".into()),
        mods: Mods::NONE,
    });
    rt.frame(1.0 / 60.0);
    wait(rt, "the find text", |s| {
        shown(s).is_some_and(|p| !p.query.is_empty() && !p.note.starts_with("Searching"))
    });
}

pub fn groups(rt: &mut Runtime<State>) {
    everyone(rt);
    rt.click("people-tab-User groups");
    wait(rt, "the groups", |s| {
        shown(s).is_some_and(|p| p.tab == PeopleTab::Groups && !p.groups.is_empty())
    });
}
