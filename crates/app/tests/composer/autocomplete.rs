//! The composer autocomplete popover: opening, keys and clicks. Headless, on demo data.

use crate::support;
use rune::{Env, Key, Mods, Runtime};
use rusty_slack::ui::{self, State, theme::MIN_WINDOW};
use slack_core::autocomplete::AcKind;
use slack_core::{Command, Inline};
use support::{
    demo_runtime, demo_state, has_key, info, message_rows, overlap_points, press, settle, step,
    topmost_in, type_text, wait,
};

/// The mention pills (user ids) of the open composer's first paragraph.
fn users(rt: &Runtime<State>) -> Vec<String> {
    let doc = rt.state.composer_doc();
    let slack_core::DocBlock::Paragraph(inlines) = &doc.blocks[0] else {
        panic!("a paragraph")
    };
    inlines
        .iter()
        .filter_map(|i| match i {
            Inline::User(id, _) => Some(id.clone()),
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

/// The hover toolbar of a message under the open suggestion list is below it: the list is the
/// topmost element wherever the two meet, so its rows take the clicks.
#[test]
fn the_toolbar_of_a_message_stays_under_the_suggestions() {
    for size in [MIN_WINDOW, (900.0, 700.0)] {
        let mut rt = Runtime::new(demo_state(), ui::view, size, Env::new(true, 1.0));
        rt.frame(0.0);
        rt.frame(1.0 / 60.0);
        rt.state.open_channel("CDEMOFIRE");
        wait(&mut rt, "messages", |s| {
            s.view_state().selected.as_deref() == Some("CDEMOFIRE")
                && s.view_state().messages.len() > 20
        });
        settle(&mut rt);
        type_text(&mut rt, "@");
        settle(&mut rt);
        let list = info(&rt, "autocomplete").expect("the list").rect;
        let mut checked = 0;
        for i in 0..60 {
            rt.update(|_, tx| tx.scroll_to_y("message-list", 300.0 + i as f32 * 29.0));
            step(&mut rt, 1.0 / 60.0);
            step(&mut rt, 1.0 / 60.0);
            // A row the list covers in height, hovered at its right end, clear of the list.
            let Some((ts, row)) = message_rows(&rt)
                .into_iter()
                .find(|(_, r)| r[1] > list[1] + 4.0 && r[1] < list[1] + list[3] - 30.0)
            else {
                continue;
            };
            rt.pointer_move(row[0] + row[2] - 4.0, row[1] + 4.0);
            settle(&mut rt);
            let Some(bar) = info(&rt, &format!("actions-{ts}")).map(|e| e.rect) else {
                continue;
            };
            for (x, y) in overlap_points(bar, list) {
                assert!(
                    topmost_in(&rt, x, y, "autocomplete"),
                    "{size:?}: toolbar of {ts} over the suggestions at ({x}, {y})"
                );
                checked += 1;
            }
        }
        assert!(checked > 0, "{size:?}: no toolbar met the suggestions");
    }
}
