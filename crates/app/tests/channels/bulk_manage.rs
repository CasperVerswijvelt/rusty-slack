//! "Bulk manage conversations": check conversations in the dialog and move
//! them together. Headless, on the demo workspace (Starred, Projects, Channels, DMs).

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, SectionKind};
use support::{
    demo_runtime_keys, focused_key, has_key, has_text, info, press, settle, type_text, wait,
    wait_synced,
};

const PROJECTS: &str = "LDEMOPROJ";

fn open() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    wait_synced(&mut rt);
    click(&mut rt, "sidebar-manage");
    click(&mut rt, "manage-bulk");
    assert!(has_key(&rt, "bulk-manage"));
    rt
}

fn click(rt: &mut Runtime<State>, key: &str) {
    rt.click(key);
    settle(rt);
}

/// The first two conversations outside Starred and custom sections, as (id, name).
fn two(rt: &Runtime<State>) -> [(String, String); 2] {
    let view = rt.state.view_state();
    let mut rows = (view.sections.iter())
        .filter(|s| s.kind == SectionKind::Channels)
        .flat_map(|s| &s.rows)
        .map(|r| (r.id.clone(), r.name.clone()));
    [rows.next().unwrap(), rows.next().unwrap()]
}

/// Types `name` in the find field, over what is there.
fn find(rt: &mut Runtime<State>, name: &str) {
    click(rt, "bulk-find");
    press(rt, Key::Command('a'), Mods::CMD);
    type_text(rt, name);
    settle(rt);
}

/// Checks both, the second while the first is filtered out; returns their ids.
fn check_two(rt: &mut Runtime<State>) -> Vec<String> {
    let both = two(rt);
    for (id, name) in &both {
        find(rt, name);
        click(rt, &format!("bulk-row-{id}"));
    }
    assert!(has_text(rt, "2 selected"));
    both.into_iter().map(|(id, _)| id).collect()
}

fn in_section(s: &State, section: &str, id: &str) -> bool {
    (s.view_state().sections.iter())
        .filter(|s| s.id == section)
        .any(|s| s.rows.iter().any(|r| r.id == id))
}

#[test]
fn check_two_and_move_them() {
    let mut rt = open();
    let ids = check_two(&mut rt);
    click(&mut rt, "bulk-move");
    click(&mut rt, &format!("bulk-move-{PROJECTS}"));
    assert_eq!(
        rt.state.sent_commands(),
        [Command::MoveToSection {
            channels: ids.clone(),
            section: PROJECTS.into()
        }]
    );
    assert!(!has_key(&rt, "bulk-manage"));
    wait(&mut rt, "both moved", |s| {
        ids.iter().all(|id| in_section(s, PROJECTS, id))
    });
}

#[test]
fn a_new_section_takes_the_checked_ones() {
    let mut rt = open();
    let ids = check_two(&mut rt);
    click(&mut rt, "bulk-move");
    click(&mut rt, "bulk-move-new");
    assert!(!has_key(&rt, "bulk-manage"));
    type_text(&mut rt, "Later on");
    click(&mut rt, "form-submit");
    assert_eq!(
        rt.state.sent_commands(),
        [Command::CreateSection {
            name: "Later on".into(),
            emoji: String::new(),
            channels: ids
        }]
    );
}

#[test]
fn nothing_checked_or_no_section_list_disables_move() {
    let mut rt = open();
    assert!(info(&rt, "bulk-move").unwrap().disabled);
    assert!(has_text(&rt, "0 selected"));
    let id = two(&rt)[0].0.clone();
    click(&mut rt, &format!("bulk-row-{id}"));
    assert!(!info(&rt, "bulk-move").unwrap().disabled);
    rt.state.edit_view(|v| v.sections_editable = false);
    rt.invalidate();
    settle(&mut rt);
    assert!(info(&rt, "bulk-move").unwrap().disabled);
}

#[test]
fn a_find_without_a_match_says_so() {
    let mut rt = open();
    find(&mut rt, "zzzz");
    assert!(has_text(&rt, "No conversations match \u{201c}zzzz\u{201d}"));
    assert_eq!(rt.state.list_said(), Some("No matches"));
}

#[test]
fn tab_reaches_a_row_space_checks_it_and_escape_closes() {
    let mut rt = open();
    assert_eq!(focused_key(&rt).as_deref(), Some("bulk-find"));
    for _ in 0..4 {
        if focused_key(&rt).is_some_and(|k| k.starts_with("bulk-row-")) {
            break;
        }
        press(&mut rt, Key::Tab, Mods::NONE);
    }
    let first = focused_key(&rt).unwrap();
    assert!(first.starts_with("bulk-row-"));
    // One Tab stop: the arrows move over the rows.
    press(&mut rt, Key::Down, Mods::NONE);
    let second = focused_key(&rt).unwrap();
    assert!(second.starts_with("bulk-row-") && second != first);
    press(&mut rt, Key::Text(" ".into()), Mods::NONE);
    settle(&mut rt);
    assert!(has_text(&rt, "1 selected"));
    assert_eq!(rt.state.list_said(), Some("1 selected"));
    press(&mut rt, Key::Tab, Mods::NONE);
    assert!(!focused_key(&rt).unwrap().starts_with("bulk-row-"));
    click(&mut rt, "bulk-move");
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, "bulk-move-new"), "the menu closes first");
    assert!(has_key(&rt, "bulk-manage"));
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, "bulk-manage"));
    assert_eq!(rt.state.sent_commands(), []);
}
