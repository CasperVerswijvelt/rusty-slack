//! The active option of a list under a text field, for a screen reader and the arrow keys:
//! the suggestions and the emoji picker.

use crate::support;
use rune::a11y::{Node, Role};
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::autocomplete::{AcIcon, AcKind};
use support::{demo_runtime, has_key, hover, info, press, settle, type_text};

fn key(rt: &mut Runtime<State>, key: Key) {
    press(rt, key, Mods::NONE);
    settle(rt);
}

/// The node the screen reader is on.
fn reader(rt: &Runtime<State>) -> Node {
    let tree = rt.accessibility_tree();
    let found = tree.nodes.into_iter().find(|(id, _)| *id == tree.focus);
    found.expect("the reader focus").1
}

fn selected_options(rt: &Runtime<State>) -> usize {
    let nodes = rt.accessibility_tree().nodes;
    let options = nodes
        .iter()
        .filter(|(_, n)| n.role() == Role::ListBoxOption);
    options
        .filter(|(_, n)| n.is_selected() == Some(true))
        .count()
}

/// The one active option's name: selected, named and where the reader is.
fn active(rt: &Runtime<State>) -> String {
    assert_eq!(selected_options(rt), 1);
    let node = reader(rt);
    assert_eq!(node.role(), Role::ListBoxOption);
    assert_eq!(node.is_selected(), Some(true));
    let name = node.label().unwrap_or_default().to_string();
    assert!(!name.is_empty());
    name
}

fn on_field(rt: &Runtime<State>) -> bool {
    matches!(
        reader(rt).role(),
        Role::TextInput | Role::MultilineTextInput
    )
}

#[test]
fn down_in_each_suggestion_list_reads_the_row_enter_inserts() {
    for typed in ["@", "#", ":smi", "/"] {
        let mut rt = demo_runtime();
        type_text(&mut rt, typed);
        settle(&mut rt);
        key(&mut rt, Key::Down);
        let name = active(&rt);
        let list = rt.state.autocomplete_list().expect("an open list");
        let row = list.rows()[list.selected()].clone();
        assert_eq!(name, row.spoken(), "{typed}");
        let inserted = match (&row.kind, &row.icon) {
            (
                AcKind::Emoji,
                AcIcon::Emoji {
                    unicode: Some(u), ..
                },
            ) => u.clone(),
            _ => row.primary.trim_start_matches(['@', '#']).to_string(),
        };
        key(&mut rt, Key::Enter);
        assert!(rt.state.autocomplete_list().is_none(), "{typed}");
        assert!(
            rt.state.composer_text().contains(&inserted),
            "{typed}: {inserted} in {:?}",
            rt.state.composer_text()
        );
        assert!(on_field(&rt), "{typed}: {:?}", reader(&rt));
        assert_eq!(selected_options(&rt), 0);
    }
}

#[test]
fn closing_the_suggestions_gives_the_reader_back_to_the_field() {
    let mut rt = demo_runtime();
    type_text(&mut rt, "@");
    settle(&mut rt);
    active(&rt);
    key(&mut rt, Key::Escape);
    assert!(on_field(&rt), "{:?}", reader(&rt));
}

fn footer(rt: &Runtime<State>) -> Option<String> {
    info(rt, "emoji-footer-name").and_then(|e| e.text)
}

/// The footer shows `:name:` of the cell the reader is on.
fn on_footer_cell(rt: &Runtime<State>) -> String {
    let name = active(rt);
    let shown = footer(rt).expect("a name in the footer");
    assert_eq!(slack_core::spoken_emoji(&shown), name);
    assert!(!name.contains('_'), "{name}");
    shown
}

fn open_picker() -> Runtime<State> {
    open_picker_after("")
}

/// The composer's picker, opened with `typed` in the box.
fn open_picker_after(typed: &str) -> Runtime<State> {
    let mut rt = demo_runtime();
    type_text(&mut rt, typed);
    rt.click("composer-emoji");
    settle(&mut rt);
    assert!(has_key(&rt, "emoji-search"));
    rt.pointer_move(1.0, 1.0);
    settle(&mut rt);
    rt
}

#[test]
fn arrows_move_a_read_cell_and_enter_picks_it() {
    let mut rt = open_picker_after("hi ");
    assert_eq!(selected_options(&rt), 0);
    assert!(on_field(&rt));
    key(&mut rt, Key::Down);
    let first = on_footer_cell(&rt);
    key(&mut rt, Key::Right);
    let second = on_footer_cell(&rt);
    assert_ne!(first, second);
    key(&mut rt, Key::Left);
    assert_eq!(on_footer_cell(&rt), first);
    // Far down: the rows scroll into view and stay read.
    for _ in 0..25 {
        key(&mut rt, Key::Down);
    }
    let far = on_footer_cell(&rt);
    assert_ne!(far, first);
    key(&mut rt, Key::Up);
    let picked = on_footer_cell(&rt);
    assert_ne!(picked, far);
    key(&mut rt, Key::Enter);
    assert!(!rt.state.overlay_open());
    let name = picked.trim_matches(':');
    let doc = rt.state.composer_doc();
    assert_eq!(doc, support::emoji_doc("hi ", name));
    assert!(on_field(&rt));
}

#[test]
fn arrows_move_the_caret_until_a_cell_is_active_and_a_new_query_drops_it() {
    let mut rt = open_picker();
    type_text(&mut rt, "hm");
    key(&mut rt, Key::Left);
    type_text(&mut rt, "u");
    settle(&mut rt);
    assert_eq!(reader(&rt).value(), Some("hum"));
    key(&mut rt, Key::Down);
    let found = on_footer_cell(&rt);
    assert!(found.contains("hum"), "{found}");
    type_text(&mut rt, "a");
    settle(&mut rt);
    assert_eq!(selected_options(&rt), 0);
    assert!(on_field(&rt));
}

#[test]
fn a_hover_does_not_move_the_active_cell() {
    let mut rt = open_picker();
    key(&mut rt, Key::Down);
    let first = on_footer_cell(&rt);
    hover(&mut rt, "emoji-demo-ship");
    settle(&mut rt);
    assert_eq!(footer(&rt).as_deref(), Some(":demo-ship:"));
    assert_eq!(active(&rt), slack_core::spoken_emoji(&first));
    key(&mut rt, Key::Right);
    assert_ne!(on_footer_cell(&rt), first);
}
