//! A rich text date in the edit box shows its words and is saved as it was.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{
    Command, Doc, DocBlock, Inline, ScheduledRow, ScheduledView, Style, ViewBody, ViewData,
    ViewKind, ViewStatus,
};
use std::sync::Arc;
use support::{demo_state, hover, info, launch, press, primary, reader, settle, type_text};

const LABEL: &str = "2014-02-18";

fn date() -> Inline {
    Inline::Other(serde_json::json!({
        "type": "date", "timestamp": 1_392_724_800, "format": "{date_num}", "fallback": "then"
    }))
}

fn text(t: &str) -> Inline {
    Inline::Text {
        text: t.into(),
        style: Style::default(),
    }
}

/// The edit box of your own message holding `blocks`.
fn editing(blocks: Vec<DocBlock>) -> Runtime<State> {
    let doc = Doc { blocks };
    let mut state = demo_state();
    state.edit_view(|v| {
        let n = v.messages.len();
        let own = Arc::make_mut(&mut v.messages[n - 1]);
        own.is_own = true;
        own.edit_text = Some("ignored".into());
        own.edit_doc = Some(doc);
        v.last_own_ts = Some(own.ts.clone());
    });
    let mut rt = launch(state, true);
    press(&mut rt, Key::Up, Mods::CMD);
    settle(&mut rt);
    assert!(rt.state.editing().is_some());
    rt.state.record_commands();
    rt
}

fn saved(rt: &mut Runtime<State>) -> Doc {
    press(rt, Key::Enter, Mods::NONE);
    settle(rt);
    let Some(Command::EditDoc { doc, .. }) = rt.state.sent_commands().first() else {
        panic!("an EditDoc was sent: {:?}", rt.state.sent_commands());
    };
    doc.clone()
}

#[test]
fn a_date_shows_its_words_and_an_edit_beside_it_keeps_the_element() {
    let mut rt = editing(vec![DocBlock::Paragraph(vec![text("due "), date()])]);
    assert_eq!(rt.state.edit_field_text(), Some("due 2014-02-18"));
    // The screen reader hears the same words.
    let said = reader(&rt).value().map(str::to_string);
    assert_eq!(said.as_deref(), Some("due 2014-02-18"));
    type_text(&mut rt, "!");
    let want = vec![text("due "), date(), text("!")];
    assert_eq!(saved(&mut rt).blocks, vec![DocBlock::Paragraph(want)]);
}

#[test]
fn the_dates_words_typed_by_hand_stay_text() {
    let mut rt = editing(vec![DocBlock::Paragraph(vec![date()])]);
    type_text(&mut rt, " or ");
    type_text(&mut rt, LABEL);
    assert!(!info(&rt, "edit-save").unwrap().disabled);
    let want = vec![date(), text(" or 2014-02-18")];
    assert_eq!(saved(&mut rt).blocks, vec![DocBlock::Paragraph(want)]);
}

/// Backspace joins the date's line into the code line above: Rune drops the pill and leaves its
/// words.
#[test]
fn a_date_that_became_text_refuses_the_save() {
    let mut rt = editing(vec![DocBlock::code("x"), DocBlock::Paragraph(vec![date()])]);
    press(&mut rt, Key::Left, Mods::NONE);
    press(&mut rt, Key::Backspace, Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.edit_field_text(), Some("x2014-02-18"));
    assert!(info(&rt, "edit-save").unwrap().disabled);
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    assert!(rt.state.sent_commands().is_empty());
}

/// The user's own words, typed after the date went, are text like any other.
#[test]
fn a_deleted_dates_words_typed_again_save() {
    let mut rt = editing(vec![DocBlock::Paragraph(vec![text("due "), date()])]);
    press(&mut rt, Key::Backspace, Mods::NONE);
    type_text(&mut rt, LABEL);
    assert!(!info(&rt, "edit-save").unwrap().disabled);
    let want = vec![text("due 2014-02-18")];
    assert_eq!(saved(&mut rt).blocks, vec![DocBlock::Paragraph(want)]);
}

fn refused(rt: &mut Runtime<State>) {
    assert!(info(rt, "edit-save").unwrap().disabled);
    press(rt, Key::Enter, Mods::NONE);
    settle(rt);
    assert!(rt.state.sent_commands().is_empty());
}

/// Cut and pasted back, the date is only its words: nobody typed them.
#[test]
fn a_date_cut_and_pasted_back_refuses_the_save() {
    let mut rt = editing(vec![DocBlock::Paragraph(vec![text("due "), date()])]);
    press(&mut rt, Key::Left, Mods::SHIFT);
    press(&mut rt, Key::Command('x'), primary());
    settle(&mut rt);
    assert_eq!(rt.state.edit_field_text(), Some("due "));
    let cut = rt.take_copy_request().expect("the cut words");
    rt.paste(cut.to_string());
    settle(&mut rt);
    assert_eq!(rt.state.edit_field_text(), Some("due 2014-02-18"));
    refused(&mut rt);
}

/// A letter typed over the line break joins the date into the code line: typed, but not its words.
#[test]
fn a_date_typed_into_a_code_line_refuses_the_save() {
    let mut rt = editing(vec![DocBlock::code("x"), DocBlock::Paragraph(vec![date()])]);
    press(&mut rt, Key::Left, Mods::NONE);
    press(&mut rt, Key::Left, Mods::SHIFT);
    type_text(&mut rt, "y");
    assert_eq!(rt.state.edit_field_text(), Some("xy2014-02-18"));
    refused(&mut rt);
}

/// Undo brings the pill back: what happens to it afterwards is judged afresh.
#[test]
fn a_date_back_by_undo_is_watched_again() {
    let mut rt = editing(vec![DocBlock::code("x"), DocBlock::Paragraph(vec![date()])]);
    press(&mut rt, Key::Backspace, Mods::NONE);
    type_text(&mut rt, LABEL);
    assert!(!info(&rt, "edit-save").unwrap().disabled);
    for _ in 0..20 {
        press(&mut rt, Key::Command('z'), primary());
    }
    settle(&mut rt);
    assert_eq!(rt.state.edit_field_text(), Some("x\n2014-02-18"));
    assert!(!info(&rt, "edit-save").unwrap().disabled);
    press(&mut rt, Key::Left, Mods::NONE);
    press(&mut rt, Key::Backspace, Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.edit_field_text(), Some("x2014-02-18"));
    refused(&mut rt);
}

/// Deleting it on purpose saves.
#[test]
fn a_deleted_date_saves_without_it() {
    let mut rt = editing(vec![DocBlock::Paragraph(vec![text("due "), date()])]);
    press(&mut rt, Key::Backspace, Mods::NONE);
    assert_eq!(
        saved(&mut rt).blocks,
        vec![DocBlock::Paragraph(vec![text("due ")])]
    );
}

/// The edit box of a scheduled message holding `blocks`.
fn scheduled_editing(blocks: Vec<DocBlock>) -> Runtime<State> {
    let doc = Doc { blocks };
    // Scheduling is off (#70), so the view is published by hand.
    let row = ScheduledRow {
        id: "Q1".into(),
        channel: "CDEMOGEN".into(),
        channel_label: "#general".into(),
        destination: "in #general".into(),
        author: "You".into(),
        avatar: None,
        spans: Vec::new(),
        edit_doc: doc,
        when_label: "tomorrow at 9:00".into(),
        editable: true,
    };
    let mut rt = launch(demo_state(), true);
    rt.state.edit_view(|v| {
        v.view = Some(Arc::new(ViewData {
            kind: ViewKind::Scheduled,
            state: ViewStatus::Ready,
            body: ViewBody::Scheduled(ScheduledView {
                rows: vec![row],
                status: ViewStatus::Ready,
                edit: None,
            }),
        }));
    });
    rt.invalidate();
    settle(&mut rt);
    hover(&mut rt, "scheduled-row-Q1");
    rt.click("scheduled-edit-Q1");
    settle(&mut rt);
    rt
}

/// The scheduled edit asks the same: a date that became text is not saved.
#[test]
fn a_scheduled_date_that_became_text_refuses_the_save() {
    let mut rt = scheduled_editing(vec![DocBlock::code("x"), DocBlock::Paragraph(vec![date()])]);
    assert_eq!(rt.state.scheduled_edit_text(), Some("x\n2014-02-18"));
    rt.state.record_commands();
    press(&mut rt, Key::Left, Mods::NONE);
    press(&mut rt, Key::Backspace, Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.scheduled_edit_text(), Some("x2014-02-18"));
    assert!(info(&rt, "scheduled-edit-save").unwrap().disabled);
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    assert!(rt.state.sent_commands().is_empty());
}

/// The scheduled edit takes the typed words the same way.
#[test]
fn a_scheduled_dates_words_typed_again_save() {
    let mut rt = scheduled_editing(vec![DocBlock::Paragraph(vec![text("due "), date()])]);
    press(&mut rt, Key::Backspace, Mods::NONE);
    type_text(&mut rt, LABEL);
    assert!(!info(&rt, "scheduled-edit-save").unwrap().disabled);
}
