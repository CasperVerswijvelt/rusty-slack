//! The DMs and Activity controls: the "Find a DM" field, the Unreads switch, the kinds menu and
//! the empty states' buttons.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{ActivityKind, Command, ViewBody, ViewStatus};
use std::sync::Arc;
use support::folds::answered;
use support::{
    click, demo_runtime_keys, focused_key, has_key, info, pointer_away, press, settle, step,
    type_text, wait,
};

const CMD_SHIFT: Mods = Mods {
    cmd: true,
    shift: true,
    ..Mods::NONE
};

fn open(key: char, what: &str, loaded: fn(&State) -> bool) -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    press(&mut rt, Key::Command(key), CMD_SHIFT);
    wait(&mut rt, what, loaded);
    rt
}

fn dms() -> Runtime<State> {
    open('k', "dms", |s| {
        let side = s.view_state().side.as_ref();
        side.is_some_and(|d| d.state == ViewStatus::Ready && !d.dms().is_empty())
    })
}

fn activity() -> Runtime<State> {
    open('m', "activity", |s| {
        let side = s.view_state().side.as_ref();
        side.and_then(|d| d.activity())
            .is_some_and(|a| !a.items.is_empty())
    })
}

/// The (id, name, unread) of every DM.
fn all_dms(rt: &Runtime<State>) -> Vec<(String, String, bool)> {
    let d = rt.state.view_state().side.clone().unwrap();
    let rows = d.dms().iter();
    rows.map(|r| (r.id.clone(), r.name.clone(), r.unread))
        .collect()
}

/// The DM rows drawn.
fn drawn(rt: &Runtime<State>) -> Vec<String> {
    all_dms(rt)
        .into_iter()
        .map(|d| d.0)
        .filter(|id| has_key(rt, &format!("dm-row-{id}")))
        .collect()
}

fn dm_unreads(rt: &mut Runtime<State>, on: bool) {
    answered(rt, "the switch", move |s| {
        let side = s.view_state().side.as_ref();
        side.and_then(|d| d.dm_list())
            .is_some_and(|l| l.unreads == on)
    });
    settle(rt);
}

fn activity_list(s: &State) -> Option<&slack_core::ActivityList> {
    s.view_state().side.as_ref().and_then(|d| d.activity())
}

fn activity_unreads(rt: &mut Runtime<State>, on: bool) {
    answered(rt, "the switch", move |s| {
        activity_list(s).is_some_and(|l| l.unreads == on)
    });
    settle(rt);
}

fn kind_shown(rt: &mut Runtime<State>, kind: ActivityKind, on: bool) {
    answered(rt, "the kind", move |s| {
        activity_list(s).is_some_and(|l| l.kinds.has(kind) == on)
    });
    settle(rt);
}

/// Types `query` into the "Find a DM" field.
fn find(rt: &mut Runtime<State>, query: &str) {
    click(rt, "dm-find");
    type_text(rt, query);
    settle(rt);
}

#[test]
fn typing_finds_dms_and_esc_or_the_clear_button_restores_them() {
    let mut rt = dms();
    let all = drawn(&rt);
    let name = all_dms(&rt)[1].1.clone();
    find(&mut rt, &name);
    let found = drawn(&rt);
    assert!(!found.is_empty() && found.len() < all.len(), "{found:?}");
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert_eq!(drawn(&rt), all, "Esc cleared the query");
    assert!(!has_key(&rt, "dm-find-clear"));
    find(&mut rt, &name);
    click(&mut rt, "dm-find-clear");
    settle(&mut rt);
    assert_eq!(drawn(&rt), all);
}

#[test]
fn enter_opens_the_first_match() {
    let mut rt = dms();
    let (id, name, _) = all_dms(&rt).pop().unwrap();
    find(&mut rt, &name);
    let first = drawn(&rt)[0].clone();
    assert_eq!(first, id);
    rt.state.record_commands();
    press(&mut rt, Key::Enter, Mods::NONE);
    assert!(rt.state.sent_commands().contains(&Command::OpenChannel(id)));
}

#[test]
fn unreads_hides_read_rows_and_the_empty_button_turns_it_off() {
    let mut rt = dms();
    let all = drawn(&rt);
    click(&mut rt, "side-unreads");
    dm_unreads(&mut rt, true);
    let read = |id: &String| !all_dms(&rt).iter().any(|d| d.0 == *id && d.2);
    let hidden: Vec<String> = all.iter().filter(|id| read(id)).cloned().collect();
    let shown = drawn(&rt);
    assert!(!hidden.is_empty());
    let open = rt.state.view_state().selected.clone();
    for id in hidden.iter().filter(|id| Some(*id) != open.as_ref()) {
        assert!(!shown.contains(id), "{id} is read");
    }
    // Every unread one read: nothing is left, unless one is open.
    pointer_away(&mut rt);
    for (id, ..) in all_dms(&rt).into_iter().filter(|d| d.2) {
        rt.state.send(Command::MarkRead { channel: id });
    }
    answered(&mut rt, "all read", |s| {
        let side = s.view_state().side.clone().unwrap();
        side.dms().iter().all(|r| !r.unread)
    });
    settle(&mut rt);
    assert!(drawn(&rt).is_empty(), "{:?}", drawn(&rt));
    click(&mut rt, "side-clear-filter");
    dm_unreads(&mut rt, false);
    assert_eq!(drawn(&rt).len(), all_dms(&rt).len().min(all.len()));
}

#[test]
fn a_query_with_no_match_clears_only_the_query() {
    let mut rt = dms();
    click(&mut rt, "side-unreads");
    dm_unreads(&mut rt, true);
    let unread = drawn(&rt);
    find(&mut rt, "zzzz");
    assert!(drawn(&rt).is_empty());
    click(&mut rt, "side-clear-filter");
    settle(&mut rt);
    assert_eq!(drawn(&rt), unread, "Unreads is still on");
    dm_unreads(&mut rt, true);
}

#[test]
fn a_closed_list_forgets_its_query() {
    let mut rt = dms();
    let all = drawn(&rt);
    find(&mut rt, "zzzz");
    press(&mut rt, Key::Command('m'), CMD_SHIFT);
    wait(&mut rt, "activity", |s| activity_list(s).is_some());
    press(&mut rt, Key::Command('k'), CMD_SHIFT);
    wait(&mut rt, "dms", |s| {
        let side = s.view_state().side.as_ref();
        side.is_some_and(|d| !d.dms().is_empty())
    });
    assert_eq!(drawn(&rt), all);
}

#[test]
fn the_kinds_menu_keeps_one_kind_and_the_empty_button_brings_all_back() {
    let mut rt = activity();
    for (key, kind) in [
        ("kind-mentions", ActivityKind::Mention),
        ("kind-threads", ActivityKind::Thread),
    ] {
        click(&mut rt, "side-kinds");
        click(&mut rt, key);
        kind_shown(&mut rt, kind, false);
    }
    click(&mut rt, "side-kinds");
    click(&mut rt, "kind-reactions");
    settle(&mut rt);
    let list = activity_list(&rt.state).unwrap();
    assert!(list.kinds.has(ActivityKind::Reaction), "the last one stays");
    press(&mut rt, Key::Escape, Mods::NONE);
    // With nothing unread among the reactions, Unreads is the first reason to clear.
    let keys: Vec<String> = (list_keys(&rt).into_iter())
        .filter(|(_, k, unread)| *k == ActivityKind::Reaction && *unread)
        .map(|(key, ..)| key)
        .collect();
    click(&mut rt, "side-unreads");
    activity_unreads(&mut rt, true);
    pointer_away(&mut rt);
    for key in keys {
        rt.state.send(Command::ActivityMarkRead { key, read: true });
    }
    answered(&mut rt, "read", |s| {
        let list = activity_list(s).unwrap();
        list.items.iter().all(|i| i.out_of_sight)
    });
    settle(&mut rt);
    click(&mut rt, "side-clear-filter");
    activity_unreads(&mut rt, false);
    let list = activity_list(&rt.state).unwrap();
    assert!(
        !list.kinds.has(ActivityKind::Mention),
        "kinds are untouched"
    );
}

fn list_keys(rt: &Runtime<State>) -> Vec<(String, ActivityKind, bool)> {
    let items = activity_list(&rt.state).unwrap().items.iter();
    items.map(|i| (i.key.clone(), i.kind, i.unread)).collect()
}

#[test]
fn a_row_read_while_the_kinds_menu_is_open_stays_until_it_closes() {
    let mut rt = activity();
    click(&mut rt, "side-unreads");
    activity_unreads(&mut rt, true);
    let key = list_keys(&rt).into_iter().find(|i| i.2).unwrap().0;
    let row = format!("activity-item-{key}");
    click(&mut rt, "side-kinds");
    pointer_away(&mut rt);
    let read = key.clone();
    rt.state.send(Command::ActivityMarkRead { key, read: true });
    answered(&mut rt, "read", move |s| {
        let mut items = activity_list(s).unwrap().items.iter();
        items.any(|i| i.key == read && i.out_of_sight)
    });
    settle(&mut rt);
    assert!(has_key(&rt, &row), "held by the menu");
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, &row));
}

#[test]
fn the_switch_knob_slides() {
    let mut rt = activity();
    let knob = |rt: &Runtime<State>| info(rt, "side-unreads-knob").unwrap().rect[0];
    let off = knob(&rt);
    click(&mut rt, "side-unreads");
    step(&mut rt, 0.03);
    let midway = knob(&rt);
    settle(&mut rt);
    let on = knob(&rt);
    assert!(off < midway && midway < on, "{off} {midway} {on}");
}

#[test]
fn letters_typed_into_the_to_field_are_not_activity_keys() {
    let mut rt = activity();
    press(&mut rt, Key::Command('n'), Mods::CMD);
    settle(&mut rt);
    rt.state.record_commands();
    for letter in ["r", "c"] {
        type_text(&mut rt, letter);
    }
    let marked = rt.state.sent_commands().iter().any(|c| {
        matches!(
            c,
            Command::ActivityMarkRead { .. } | Command::ActivityClear { .. }
        )
    });
    assert!(!marked, "{:?}", rt.state.sent_commands());
}

/// Tabs the focus onto the control `key`.
fn tab_to(rt: &mut Runtime<State>, key: &str) {
    for _ in 0..80 {
        if focused_key(rt).as_deref() == Some(key) {
            return;
        }
        press(rt, Key::Tab, Mods::NONE);
    }
    panic!("Tab never reached {key}");
}

#[test]
fn enter_and_space_on_a_header_control_act_on_it_and_open_no_item() {
    for key in [Key::Enter, Key::Text(" ".into())] {
        for control in ["side-unreads", "side-kinds", "activity-tab-mentions"] {
            let mut rt = activity();
            tab_to(&mut rt, control);
            rt.state.record_commands();
            press(&mut rt, key.clone(), Mods::NONE);
            settle(&mut rt);
            let sent = rt.state.sent_commands().to_vec();
            let opened = sent
                .iter()
                .any(|c| matches!(c, Command::OpenActivityItem { .. }));
            assert!(!opened, "{control} {key:?}: {sent:?}");
            let acted = match control {
                "side-kinds" => has_key(&rt, "kind-mentions"),
                "side-unreads" => sent.iter().any(|c| matches!(c, Command::SetSideChoice(_))),
                _ => sent.iter().any(|c| matches!(c, Command::OpenView(_))),
            };
            assert!(acted, "{control} {key:?}: {sent:?}");
        }
    }
}

#[test]
fn enter_and_space_on_a_control_beside_the_list_open_no_item() {
    for key in [Key::Enter, Key::Text(" ".into())] {
        let mut rt = activity();
        press(&mut rt, Key::Command('g'), Mods::CMD);
        type_text(&mut rt, "the");
        press(&mut rt, Key::Enter, Mods::NONE);
        wait(&mut rt, "results", |s| {
            s.view_state()
                .search
                .as_ref()
                .is_some_and(|v| v.current().status == slack_core::SearchStatus::Done)
        });
        assert!(activity_list(&rt.state).is_some(), "the list stays");
        tab_to(&mut rt, "search-chip-date-open");
        rt.state.record_commands();
        press(&mut rt, key.clone(), Mods::NONE);
        settle(&mut rt);
        let sent = rt.state.sent_commands();
        let opened = sent
            .iter()
            .any(|c| matches!(c, Command::OpenActivityItem { .. }));
        assert!(!opened, "{key:?}: {sent:?}");
    }
}

/// The side list of `rt` with `change` made to its view data.
fn publish_side(rt: &mut Runtime<State>, change: impl FnOnce(&mut ViewBody)) {
    let mut view = rt.state.view_state().clone();
    change(&mut Arc::make_mut(view.side.as_mut().expect("a side list")).body);
    rt.state.publish_view(Arc::new(view));
    rt.invalidate();
    settle(rt);
}

fn shows_whole(rt: &Runtime<State>, key: &str) -> bool {
    info(rt, key).is_some_and(|e| e.visible[3] >= e.rect[3] - 0.5)
}

#[test]
fn a_new_dm_shows_in_a_list_standing_at_its_top() {
    let mut rt = dms();
    let many = |rt: &mut Runtime<State>, ids: Vec<String>| {
        publish_side(rt, |body| {
            let ViewBody::Dms(list) = body else {
                panic!("no DMs");
            };
            let row = list.rows[0].clone();
            list.rows = (ids.into_iter())
                .map(|id| {
                    let mut r = row.clone();
                    r.id = id;
                    r
                })
                .collect();
        });
    };
    let ids: Vec<String> = (0..30).map(|i| format!("many-{i}")).collect();
    many(&mut rt, ids.clone());
    assert!(shows_whole(&rt, "fold-row-side-dms-many-0"));
    many(&mut rt, [vec!["new".to_string()], ids].concat());
    assert!(shows_whole(&rt, "fold-row-side-dms-new"));
}

#[test]
fn a_new_item_shows_in_an_activity_list_standing_at_its_top() {
    let mut rt = activity();
    let many = |rt: &mut Runtime<State>, keys: Vec<String>| {
        publish_side(rt, |body| {
            let ViewBody::Activity(list) = body else {
                panic!("no activity");
            };
            let item = list.items[0].clone();
            list.items = (keys.into_iter())
                .map(|key| {
                    let mut i = item.clone();
                    i.key = key;
                    i
                })
                .collect();
        });
    };
    let keys: Vec<String> = (0..30).map(|i| format!("many-{i}")).collect();
    many(&mut rt, keys.clone());
    assert!(shows_whole(&rt, "fold-row-side-activity-many-0"));
    many(&mut rt, [vec!["new".to_string()], keys].concat());
    assert!(shows_whole(&rt, "fold-row-side-activity-new"));
}
