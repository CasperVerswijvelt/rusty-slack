//! A rich text date in the edit box shows its words and is saved as it was.

use crate::support;
use rune::{Ime, Key, Mods, Runtime};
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

/// The edit box with its date just deleted, "due " left.
fn date_deleted() -> Runtime<State> {
    let mut rt = editing(vec![DocBlock::Paragraph(vec![text("due "), date()])]);
    press(&mut rt, Key::Backspace, Mods::NONE);
    rt
}

fn saves_as_text(rt: &mut Runtime<State>, want: &str) {
    settle(rt);
    assert_eq!(rt.state.edit_field_text(), Some(want));
    assert!(!info(rt, "edit-save").unwrap().disabled);
    let want = vec![text(want)];
    assert_eq!(saved(rt).blocks, vec![DocBlock::Paragraph(want)]);
}

/// The words need not be typed front to back.
#[test]
fn a_deleted_dates_words_finished_in_the_middle_save() {
    let mut rt = date_deleted();
    type_text(&mut rt, "2014-2-18");
    for _ in 0..4 {
        press(&mut rt, Key::Left, Mods::NONE);
    }
    type_text(&mut rt, "0");
    saves_as_text(&mut rt, "due 2014-02-18");
}

#[test]
fn a_deleted_dates_words_left_by_a_delete_save() {
    let mut rt = date_deleted();
    type_text(&mut rt, "2014-022-18");
    for _ in 0..3 {
        press(&mut rt, Key::Left, Mods::NONE);
    }
    press(&mut rt, Key::Backspace, Mods::NONE);
    saves_as_text(&mut rt, "due 2014-02-18");
}

#[test]
fn a_deleted_dates_words_committed_by_an_input_method_save() {
    let mut rt = date_deleted();
    rt.ime(Ime::Commit("2014-02-18 ok".into()));
    saves_as_text(&mut rt, "due 2014-02-18 ok");
}

/// The words typed beside the date first, the date deleted after.
#[test]
fn words_typed_beside_a_date_save_once_it_is_deleted() {
    let mut rt = editing(vec![DocBlock::Paragraph(vec![text("due "), date()])]);
    type_text(&mut rt, " 2014-02-18");
    for _ in 0..11 {
        press(&mut rt, Key::Left, Mods::NONE);
    }
    press(&mut rt, Key::Backspace, Mods::NONE);
    saves_as_text(&mut rt, "due  2014-02-18");
}

/// Redo puts the words back without anyone typing them.
#[test]
fn a_deleted_dates_words_redone_refuse_the_save() {
    let mut rt = date_deleted();
    // A caret move, so that the typing is its own undo step.
    press(&mut rt, Key::Left, Mods::NONE);
    press(&mut rt, Key::Right, Mods::NONE);
    type_text(&mut rt, LABEL);
    for _ in 0..20 {
        if rt.state.edit_field_text() == Some("due ") {
            break;
        }
        press(&mut rt, Key::Command('z'), primary());
    }
    assert_eq!(rt.state.edit_field_text(), Some("due "));
    let redo = Mods {
        shift: true,
        ..primary()
    };
    for _ in 0..20 {
        press(&mut rt, Key::Command('z'), redo);
    }
    settle(&mut rt);
    assert_eq!(rt.state.edit_field_text(), Some("due 2014-02-18"));
    refused(&mut rt);
}

/// Pasted words stay refused when undo brings them back.
#[test]
fn a_pasted_date_back_by_undo_refuses_the_save() {
    let mut rt = date_deleted();
    rt.paste(LABEL);
    settle(&mut rt);
    for _ in 0..LABEL.len() {
        press(&mut rt, Key::Backspace, Mods::NONE);
    }
    assert_eq!(rt.state.edit_field_text(), Some("due "));
    press(&mut rt, Key::Command('z'), primary());
    settle(&mut rt);
    assert!(rt.state.edit_field_text().unwrap().contains("2014"));
    for _ in 0..LABEL.len() {
        if rt.state.edit_field_text() == Some("due 2014-02-18") {
            break;
        }
        press(&mut rt, Key::Command('z'), primary());
    }
    settle(&mut rt);
    assert_eq!(rt.state.edit_field_text(), Some("due 2014-02-18"));
    refused(&mut rt);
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

/// The date moved by copy and paste: the pasted words stood beside the pill, which then went.
#[test]
fn words_pasted_beside_a_date_refuse_the_save_once_it_is_deleted() {
    let mut rt = editing(vec![DocBlock::Paragraph(vec![text("due "), date()])]);
    type_text(&mut rt, " ");
    rt.paste(LABEL);
    settle(&mut rt);
    for _ in 0..=LABEL.len() {
        press(&mut rt, Key::Left, Mods::NONE);
    }
    press(&mut rt, Key::Backspace, Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.edit_field_text(), Some("due  2014-02-18"));
    refused(&mut rt);
}

/// Words pasted over the date, shortened and brought back by undo, are still the pasted ones.
#[test]
fn words_pasted_over_a_date_stay_refused_after_backspace_and_undo() {
    let mut rt = editing(vec![DocBlock::Paragraph(vec![text("due "), date()])]);
    press(&mut rt, Key::Left, Mods::SHIFT);
    rt.paste(LABEL);
    settle(&mut rt);
    refused(&mut rt);
    press(&mut rt, Key::Backspace, Mods::NONE);
    settle(&mut rt);
    press(&mut rt, Key::Command('z'), primary());
    settle(&mut rt);
    assert_eq!(rt.state.edit_field_text(), Some("due 2014-02-18"));
    refused(&mut rt);
}

/// Undo gives the pill its words back: the ones typed beside it stay the user's own.
#[test]
fn words_typed_beside_a_date_stay_typed_after_it_was_text_and_undone() {
    let mut rt = editing(vec![DocBlock::code("x"), DocBlock::Paragraph(vec![date()])]);
    type_text(&mut rt, " 2014-02-18");
    for _ in 0..=11 {
        press(&mut rt, Key::Left, Mods::NONE);
    }
    press(&mut rt, Key::Backspace, Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.edit_field_text(), Some("x2014-02-18 2014-02-18"));
    press(&mut rt, Key::Command('z'), primary());
    settle(&mut rt);
    assert_eq!(rt.state.edit_field_text(), Some("x\n2014-02-18 2014-02-18"));
    press(&mut rt, Key::Right, Mods::NONE);
    press(&mut rt, Key::Backspace, Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.edit_field_text(), Some("x\n 2014-02-18"));
    assert!(!info(&rt, "edit-save").unwrap().disabled);
}
