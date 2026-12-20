//! The composer autocomplete popover: opening, keys and clicks. Headless, on demo data.

mod support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::autocomplete::AcKind;
use slack_core::{Command, Inline};
use support::{demo_runtime, has_key, press, type_text};

/// The mention pills (user ids) of the open composer's first paragraph.
fn users(rt: &Runtime<State>) -> Vec<String> {
    let doc = rt.state.composer_doc();
    let slack_core::DocBlock::Paragraph(inlines) = &doc.blocks[0] else {
        panic!("a paragraph")
    };
    inlines
        .iter()
        .filter_map(|i| match i {
            Inline::User(id) => Some(id.clone()),
            _ => None,
        })
        .collect()
}

/// Id of the person in the list's row `i`, as the pill will carry it.
fn row_user(rt: &Runtime<State>, i: usize) -> String {
    let ac = rt.state.autocomplete_list().expect("an open list");
    let row = &ac.rows()[i];
    assert_eq!(row.kind, AcKind::Person, "row {i} is a person");
    row.key.trim_start_matches("user:").to_string()
}

fn sent_doc(rt: &Runtime<State>) -> bool {
    rt.state
        .sent_commands()
        .iter()
        .any(|c| matches!(c, Command::SendDoc { .. }))
}

#[test]
fn typing_at_opens_people_list() {
    let mut rt = demo_runtime();
    assert!(rt.state.autocomplete_list().is_none());
    type_text(&mut rt, "hi @");
    let ac = rt.state.autocomplete_list().expect("the list opens");
    assert_eq!(ac.rows()[0].kind, AcKind::Person);
    assert!(has_key(&rt, "autocomplete") && has_key(&rt, "ac-row-0"));
}

#[test]
fn down_and_enter_insert_pill() {
    let mut rt = demo_runtime();
    type_text(&mut rt, "hi @");
    let second = row_user(&rt, 1);
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(users(&rt), [second]);
    assert!(rt.state.autocomplete_list().is_none());
    assert!(!sent_doc(&rt), "Enter did not send");
}

#[test]
fn tab_accepts() {
    let mut rt = demo_runtime();
    type_text(&mut rt, "@");
    let first = row_user(&rt, 0);
    press(&mut rt, Key::Tab, Mods::NONE);
    assert_eq!(users(&rt), [first]);
    assert!(rt.state.autocomplete_list().is_none());
}

#[test]
fn esc_closes_then_enter_sends() {
    let mut rt = demo_runtime();
    type_text(&mut rt, "hello @");
    assert!(rt.state.autocomplete_list().is_some());
    press(&mut rt, Key::Escape, Mods::NONE);
    assert!(rt.state.autocomplete_list().is_none());
    assert!(!has_key(&rt, "autocomplete"));
    assert!(!sent_doc(&rt));
    press(&mut rt, Key::Enter, Mods::NONE);
    assert!(sent_doc(&rt), "Enter sends once the list is closed");
}

#[test]
fn colon_two_chars_opens_emoji() {
    let mut rt = demo_runtime();
    type_text(&mut rt, ":s");
    assert!(
        rt.state.autocomplete_list().is_none(),
        "one letter: no list"
    );
    type_text(&mut rt, "m");
    let ac = rt.state.autocomplete_list().expect("two letters open it");
    assert!(ac.rows().iter().all(|r| r.kind == AcKind::Emoji));
}

#[test]
fn slash_at_start_opens_commands() {
    let mut rt = demo_runtime();
    type_text(&mut rt, "/");
    let ac = rt.state.autocomplete_list().expect("the list opens");
    assert!(ac.rows().iter().all(|r| r.kind == AcKind::Command));
    assert!(has_key(&rt, "ac-row-0"));
}

#[test]
fn click_row_inserts() {
    let mut rt = demo_runtime();
    type_text(&mut rt, "@");
    let second = row_user(&rt, 1);
    rt.click("ac-row-1");
    assert_eq!(users(&rt), [second]);
    assert!(rt.state.autocomplete_list().is_none());
}
