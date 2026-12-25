//! The lists under a field besides the suggestions and the emoji picker: the row Enter takes is
//! where a screen reader is while the field keeps the keys, and the list's count is said.

use crate::support;
use rune::a11y::Role;
use rune::{Env, Key, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{BlockRow, DetailsTab, Loadable, MessageRow, SearchStatus};
use support::{demo_runtime_keys, demo_state, press, reader, settle, type_text, wait};

const SHIFT_CMD: Mods = Mods {
    shift: true,
    ..Mods::CMD
};

fn click(rt: &mut Runtime<State>, key: &str) {
    rt.click(key);
    rt.frame(1.0 / 60.0);
    settle(rt);
}

fn search_menu() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    wait(&mut rt, "sections", |s| s.view_state().sections_editable);
    press(&mut rt, Key::Command('k'), Mods::CMD);
    rt
}

fn channel_browser() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    press(&mut rt, Key::Command('l'), SHIFT_CMD);
    wait(&mut rt, "the browser rows", |s| {
        let browser = s.view_state().browser.as_ref();
        browser.is_some_and(|b| !b.loading && !b.rows.is_empty())
    });
    rt
}

fn forward() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    rt.click("composer-input");
    press(&mut rt, Key::Command('a'), Mods::CMD);
    press(&mut rt, Key::Backspace, Mods::NONE);
    press(&mut rt, Key::Up, Mods::SHIFT);
    settle(&mut rt);
    press(&mut rt, Key::Text("f".into()), Mods::NONE);
    wait(&mut rt, "the destinations", |s| {
        !s.view_state().forward_targets.is_empty()
    });
    rt
}

fn new_message() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    wait(&mut rt, "sections", |s| s.view_state().sections_editable);
    press(&mut rt, Key::Command('n'), Mods::CMD);
    type_text(&mut rt, "a");
    wait(&mut rt, "the people", |s| s.view_state().people.len() > 2);
    rt
}

fn add_people() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    wait(&mut rt, "sections", |s| s.view_state().sections_editable);
    rt.click("CDEMORND");
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMORND")
    });
    press(&mut rt, Key::Command('i'), SHIFT_CMD);
    wait(&mut rt, "the details", |s| {
        s.view_state().details.as_ref().is_some_and(|d| d.loaded)
    });
    rt.click("details-tab-members");
    wait(&mut rt, "the members", |s| {
        s.view_state().details.as_ref().is_some_and(|d| {
            d.tab == DetailsTab::Members && matches!(d.members, Loadable::Ready(_))
        })
    });
    click(&mut rt, "details-add-people");
    type_text(&mut rt, "a");
    wait(&mut rt, "the people", |s| {
        let found = s.view_state().add_people.iter();
        found.filter(|p| !p.already_member).count() > 1
    });
    rt
}

fn vip() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    support::wait_synced(&mut rt);
    press(&mut rt, Key::Command(','), support::primary());
    click(&mut rt, "prefs-nav-vip");
    rt.click("vip-search");
    type_text(&mut rt, "a");
    wait(&mut rt, "the matches", |s| {
        let vip = &s.view_state().vip;
        vip.matches_for == "a" && vip.matches.len() > 1
    });
    rt
}

fn search_results() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    press(&mut rt, Key::Command('g'), Mods::CMD);
    type_text(&mut rt, "the");
    press(&mut rt, Key::Enter, Mods::NONE);
    wait(&mut rt, "results", |s| {
        let search = s.view_state().search.as_ref();
        search.is_some_and(|v| v.current().status == SearchStatus::Done)
    });
    settle(&mut rt);
    rt
}

fn from_filter() -> Runtime<State> {
    let mut rt = search_results();
    click(&mut rt, "search-chip-from-open");
    wait(&mut rt, "people", |s| {
        let search = s.view_state().search.as_ref();
        let people = search.and_then(|v| v.people_options.as_ref());
        people.is_some_and(|p| p.options.len() > 2)
    });
    rt
}

fn in_filter() -> Runtime<State> {
    let mut rt = search_results();
    click(&mut rt, "search-chip-in-open");
    rt
}

fn files_from() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    click(&mut rt, "rail-tile-Files");
    wait(&mut rt, "files", |s| {
        let v = s.view_state();
        let files = v.view.as_ref().and_then(|d| d.files());
        !v.files_bar.loading && files.is_some_and(|f| !f.is_empty())
    });
    click(&mut rt, "files-chip-person-open");
    wait(&mut rt, "people", |s| {
        let people = s.view_state().files_bar.people.as_ref();
        people.is_some_and(|p| p.options.len() > 2)
    });
    rt
}

fn people_view() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    press(&mut rt, Key::Command('e'), SHIFT_CMD);
    wait(&mut rt, "the people", |s| {
        let view = s.view_state().view.as_ref().and_then(|v| v.people());
        view.is_some_and(|p| p.people.len() > 2)
    });
    rt
}

/// The key of the control labelled `label` of an app's message.
fn control_key(m: &MessageRow, label: &str) -> Option<String> {
    m.blocks.iter().enumerate().find_map(|(i, b)| {
        let BlockRow::Actions(list) = b else {
            return None;
        };
        let j = list.iter().position(|c| c.control.label == label)?;
        Some(format!("block-m-{}-{i}-control-{j}", m.ts))
    })
}

/// #app-controls, tall enough for all of it, with the control `label` open.
fn app_control(label: &str) -> Runtime<State> {
    let env = Env::new(true, 1.0);
    let mut rt = Runtime::new(demo_state(), ui::view, (1200.0, 2600.0), env);
    rt.on_key = Some(ui::on_key);
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    rt.click("CDEMOAPP");
    let find = |s: &State| {
        let rows = &s.view_state().messages;
        rows.iter().find_map(|m| control_key(m, label))
    };
    wait(&mut rt, "#app-controls", |s| find(s).is_some());
    let key = find(&rt.state).expect("the control");
    click(&mut rt, &key);
    rt
}

fn app_select() -> Runtime<State> {
    let mut rt = app_control("Toppings");
    wait(&mut rt, "the options", |s| {
        let menu = s.view_state().control_menu.as_deref();
        menu.is_some_and(|m| matches!(m.state, slack_core::interact::menu::MenuState::Ready(_)))
    });
    rt
}

fn app_time() -> Runtime<State> {
    app_control("Time")
}

/// The active row's name: selected, named, and the only selected one of its role.
fn active(rt: &Runtime<State>, what: &str) -> String {
    let node = reader(rt);
    let role = node.role();
    assert!(
        matches!(role, Role::ListBoxOption | Role::Button),
        "{what}: the reader is on {node:?}"
    );
    assert_eq!(node.is_selected(), Some(true), "{what}: {node:?}");
    let nodes = rt.accessibility_tree().nodes;
    // Buttons elsewhere are selected too (the open view's row): only the list's rows count.
    let key = node.author_id().unwrap_or_default();
    let list = &key[..key.rfind('-').map_or(0, |i| i + 1)];
    let same = nodes.iter().filter(|(_, n)| {
        let row = n.author_id().is_some_and(|k| k.starts_with(list));
        n.role() == role && (role == Role::ListBoxOption || row)
    });
    let selected = same.filter(|(_, n)| n.is_selected() == Some(true)).count();
    assert_eq!(selected, 1, "{what}");
    let name = node.label().unwrap_or_default().to_string();
    assert!(!name.is_empty(), "{what}: {node:?}");
    name
}

/// A list: how to open it, and what its count is said as (none for the fixed list of times).
type Surface = (&'static str, fn() -> Runtime<State>, Option<&'static str>);

#[test]
fn down_in_each_list_reads_the_active_row_and_its_count_is_said() {
    let surfaces: [Surface; 13] = [
        ("search menu", search_menu, Some("suggestions")),
        ("channel browser", channel_browser, Some("results")),
        ("forward", forward, Some("results")),
        ("new message", new_message, Some("results")),
        ("add people", add_people, Some("results")),
        ("vip", vip, Some("results")),
        ("from filter", from_filter, Some("results")),
        ("in filter", in_filter, Some("results")),
        ("files from", files_from, Some("results")),
        ("people view", people_view, Some("results")),
        ("app select", app_select, Some("suggestions")),
        ("app time", app_time, None),
        // Again: opening says it anew.
        ("search menu", search_menu, Some("suggestions")),
    ];
    for (what, open, noun) in surfaces {
        let mut rt = open();
        // The wake-up a new view brings in the running app.
        rt.update(|s, tx| s.wake_refresh(tx, false));
        settle(&mut rt);
        press(&mut rt, Key::Down, Mods::NONE);
        settle(&mut rt);
        let first = active(&rt, what);
        press(&mut rt, Key::Down, Mods::NONE);
        settle(&mut rt);
        assert_ne!(active(&rt, what), first, "{what}");
        if let Some(noun) = noun {
            let said = rt.state.list_said().unwrap_or_default();
            assert!(said.ends_with(noun), "{what}: said {said:?}");
        }
    }
}

#[test]
fn the_search_menu_says_its_count_at_each_opening() {
    let mut rt = demo_runtime_keys();
    wait(&mut rt, "sections", |s| s.view_state().sections_editable);
    rt.state.take_list_said();
    let open = |rt: &mut Runtime<State>| {
        press(rt, Key::Command('k'), Mods::CMD);
        settle(rt);
        rt.state.take_list_said().unwrap_or_default()
    };
    let first = open(&mut rt);
    assert!(first.ends_with("suggestions"), "said {first:?}");
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert_eq!(open(&mut rt), first);
}
