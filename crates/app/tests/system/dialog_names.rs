//! What a dialog says about itself: its heading, a confirmation's text, which choice is
//! selected, and that the button in its title is reachable.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use support::{demo_runtime_keys, focused_key, info, press, primary, settle, type_text, wait};

/// The accessibility node named `label` with role text `role`.
fn node(rt: &Runtime<State>, role: &str, label: &str) -> rune::a11y::Node {
    let found = (rt.accessibility_tree().nodes.into_iter())
        .find(|(_, n)| format!("{:?}", n.role()) == role && n.label() == Some(label));
    found.unwrap_or_else(|| panic!("no {role} {label}")).1
}

fn heading(rt: &Runtime<State>, title: &str) {
    let found = (rt.elements().into_iter())
        .any(|e| e.role == "heading" && e.text.as_deref() == Some(title));
    assert!(found, "no heading {title}");
}

#[test]
fn a_confirmation_is_described_by_its_text_under_a_heading() {
    let mut rt = demo_runtime_keys();
    press(&mut rt, Key::Up, primary());
    settle(&mut rt);
    press(&mut rt, Key::Command('a'), primary());
    press(&mut rt, Key::Backspace, Mods::NONE);
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    let dialog = node(&rt, "AlertDialog", "Delete message");
    assert_eq!(
        dialog.description(),
        Some("Are you sure you want to delete this message? This cannot be undone.")
    );
    heading(&rt, "Delete message");
}

#[test]
fn the_question_of_a_command_is_described_and_gives_focus_back() {
    let mut rt = demo_runtime_keys();
    rt.poll = Some(rusty_slack::ui::poll);
    rt.click("CDEMORND");
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMORND")
    });
    rt.click("composer-input");
    type_text(&mut rt, "/msg #general @chan");
    press(&mut rt, Key::Enter, Mods::NONE);
    press(&mut rt, Key::Enter, Mods::NONE);
    wait(&mut rt, "the question", |s| {
        s.view_state().slash_open.is_some()
    });
    let asked = (rt.accessibility_tree().nodes.into_iter())
        .map(|(_, n)| n)
        .find(|n| format!("{:?}", n.role()) == "AlertDialog")
        .expect("the question");
    let title = asked.label().expect("a name").to_owned();
    assert!(asked.description().is_some_and(|d| !d.is_empty()));
    heading(&rt, &title);
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"));
}

#[test]
fn the_theme_tile_in_use_says_so() {
    let mut rt = demo_runtime_keys();
    press(&mut rt, Key::Command(','), primary());
    settle(&mut rt);
    heading(&rt, "Preferences");
    let on: Vec<String> = (rt.accessibility_tree().nodes.into_iter())
        .filter(|(_, n)| format!("{:?}", n.toggled()) == "Some(True)")
        .filter_map(|(_, n)| n.label().map(str::to_owned))
        .collect();
    assert!(on.iter().any(|l| l == "Aubergine"), "{on:?}");
    assert!(!on.iter().any(|l| l == "Ochin"), "{on:?}");
}

#[test]
fn the_open_details_tab_is_selected() {
    let mut rt = demo_runtime_keys();
    let shift = Mods {
        shift: true,
        ..primary()
    };
    press(&mut rt, Key::Command('i'), shift);
    wait(&mut rt, "the details", |s| s.view_state().details.is_some());
    assert_eq!(node(&rt, "Tab", "About").is_selected(), Some(true));
    let other = node(&rt, "Tab", "Integrations");
    assert_eq!(other.is_selected(), Some(false));
}

#[test]
fn the_button_in_a_title_takes_focus_but_not_first() {
    let mut rt = demo_runtime_keys();
    rt.update(|s, tx| s.open_demo_form(false, tx));
    settle(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some("form-input"));
    assert!(info(&rt, "form-close").expect("the X").focusable);
}
