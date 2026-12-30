//! In a low window the buttons of a dialog stay whole, the sections of Preferences are reached,
//! and a menu that scrolls ends half way down a row.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::Loadable;
use support::{demo_runtime_keys, focused_key, info, press, settle, type_text, wait};

/// A 13 inch screen at 200%.
const LOW: (f32, f32) = (640.0, 387.0);

fn shrink(rt: &mut Runtime<State>, size: (f32, f32)) {
    rt.set_viewport(size, 1.0);
    rt.invalidate();
    settle(rt);
    settle(rt);
}

fn assert_whole(rt: &Runtime<State>, key: &str) {
    let e = info(rt, key).unwrap_or_else(|| panic!("{key} not shown"));
    assert!(
        (e.visible[3] - e.rect[3]).abs() < 0.5 && e.rect[3] > 0.0,
        "{key} is cut: {:?} of {:?}",
        e.visible,
        e.rect
    );
}

#[test]
fn a_form_keeps_its_buttons() {
    let mut rt = demo_runtime_keys();
    rt.update(|s, tx| s.open_demo_form(true, tx));
    shrink(&mut rt, (640.0, 220.0));
    assert_whole(&rt, "form-cancel");
    assert_whole(&rt, "form-submit");
}

/// Add people of #random in a low window's dialog, with matches for "a".
fn adding_people() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    rt.click("CDEMORND");
    wait(&mut rt, "#random", |s| {
        s.view_state().selected.as_deref() == Some("CDEMORND")
    });
    settle(&mut rt);
    rt.click("header-name");
    wait(&mut rt, "the details", |s| {
        s.view_state().details.as_ref().is_some_and(|d| d.loaded)
    });
    settle(&mut rt);
    rt.click("details-tab-members");
    wait(&mut rt, "the members", |s| {
        s.view_state()
            .details
            .as_ref()
            .is_some_and(|d| matches!(d.members, Loadable::Ready(_)))
    });
    settle(&mut rt);
    rt.click("details-add-people");
    rt.frame(1.0 / 60.0);
    type_text(&mut rt, "a");
    wait(&mut rt, "the people", |s| {
        s.view_state().add_people.len() > 1
    });
    rt
}

#[test]
fn add_people_keeps_its_buttons_under_the_dropdown() {
    let mut rt = adding_people();
    shrink(&mut rt, LOW);
    assert_whole(&rt, "add-people-cancel");
    assert_whole(&rt, "add-people-add");
    let list = info(&rt, "add-people-dropdown").expect("dropdown").rect;
    let cancel = info(&rt, "add-people-cancel").expect("cancel").rect;
    assert!(
        list[1] + list[3] <= cancel[1] + 0.5,
        "the dropdown {list:?} covers the buttons {cancel:?}"
    );
}

#[test]
fn the_picked_person_stays_in_the_dropdown() {
    let mut rt = adding_people();
    shrink(&mut rt, LOW);
    let others: Vec<String> = rt
        .state
        .view_state()
        .add_people
        .iter()
        .filter(|p| !p.already_member)
        .map(|p| format!("add-people-person-{}", p.person.id))
        .collect();
    let list = info(&rt, "add-people-dropdown").expect("dropdown").rect;
    let all = rt.state.view_state().add_people.len();
    // To the last row: the first is someone already in the channel, which the keys skip.
    for _ in 1..all {
        press(&mut rt, Key::Down, Mods::NONE);
    }
    settle(&mut rt);
    let last = others.last().expect("someone to add");
    let row = info(&rt, last).expect("the picked row").rect;
    let all = rt.state.view_state().add_people.len() as f32;
    assert!(
        all * row[3] > list[3],
        "the list must scroll: {all} {list:?}"
    );
    assert!(
        row[1] >= list[1] - 0.5 && row[1] + row[3] <= list[1] + list[3] + 0.5,
        "{row:?} is outside {list:?}"
    );
}

#[test]
fn the_keys_reach_every_section_of_preferences() {
    let mut rt = demo_runtime_keys();
    press(&mut rt, Key::Command(','), Mods::CMD);
    shrink(&mut rt, LOW);
    rt.update(|_, tx| tx.focus("prefs-nav-appearance", true));
    settle(&mut rt);
    for _ in 0..20 {
        if focused_key(&rt).as_deref() == Some("prefs-nav-advanced") {
            break;
        }
        press(&mut rt, Key::Down, Mods::NONE);
    }
    settle(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some("prefs-nav-advanced"));
    assert_whole(&rt, "prefs-nav-advanced");
    let row = info(&rt, "prefs-nav-advanced").expect("row").rect;
    let dialog = info(&rt, "prefs").expect("dialog").rect;
    assert!(
        row[1] + row[3] <= dialog[1] + dialog[3],
        "{row:?} is outside {dialog:?}"
    );
}

#[test]
fn a_menu_that_scrolls_ends_inside_a_row() {
    let mut rt = demo_runtime_keys();
    rt.state.open_demo_menu((100.0, 4.0));
    shrink(&mut rt, (640.0, 130.0));
    let list = info(&rt, "demo-menu-list").expect("list").rect;
    let end = list[1] + list[3];
    let cut = ["demo-alpha", "demo-beta", "demo-more", "demo-danger"]
        .iter()
        .filter_map(|k| info(&rt, k))
        .any(|e| (0.4..=0.65).contains(&((end - e.rect[1]) / e.rect[3])));
    assert!(cut, "the list {list:?} ends on a whole row");
}
