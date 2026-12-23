//! "Send to N people?" before a mention of everyone goes out. Headless, on demo data. The demo's
//! channels hold six people, so the tests publish a view that counts more.

mod support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Broadcast, Command, Doc, DocBlock, Inline, Style};
use std::sync::Arc;
use support::{channel, count, demo_runtime, has_key, has_text, press, settle, type_text, wait};

/// Says the open channel holds `members` people. No later frame refreshes the view.
fn audience(rt: &mut Runtime<State>, members: u32) {
    let id = channel(rt);
    let mut view = rt.state.view_state().clone();
    view.audiences.get_mut(&id).expect("a channel").members = members;
    rt.state.publish_view(Arc::new(view));
    rt.invalidate();
    rt.frame(1.0 / 60.0);
}

fn sends(rt: &Runtime<State>) -> usize {
    count(rt, |c| matches!(c, Command::SendDoc { .. }))
}

fn edits(rt: &Runtime<State>) -> usize {
    count(rt, |c| matches!(c, Command::EditDoc { .. }))
}

fn asked(rt: &Runtime<State>) -> bool {
    has_key(rt, "broadcast-confirm")
}

fn enter(rt: &mut Runtime<State>) {
    press(rt, Key::Enter, Mods::NONE);
    settle(rt);
}

/// "hi @channel now" in the focused box, the mention taken from the list.
fn type_mention(rt: &mut Runtime<State>) {
    type_text(rt, "hi @channel");
    press(rt, Key::Enter, Mods::NONE);
    type_text(rt, "now");
}

#[test]
fn a_big_channel_asks_and_escape_keeps_text_and_caret() {
    let mut rt = demo_runtime();
    audience(&mut rt, 12);
    type_mention(&mut rt);
    // The caret in the middle, to see it stay.
    press(&mut rt, Key::Left, Mods::NONE);
    press(&mut rt, Key::Left, Mods::NONE);
    let doc: Doc = rt.state.composer_doc();
    enter(&mut rt);
    assert!(asked(&rt) && has_text(&rt, "Send to 12 people?"));
    assert_eq!(sends(&rt), 0);
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!asked(&rt));
    assert_eq!(rt.state.composer_doc(), doc);
    assert_eq!(sends(&rt), 0);
    // The box has the focus again and the caret is where it was: before "ow".
    type_text(&mut rt, "X");
    let text = rt.state.composer_doc().to_draft();
    assert!(text.ends_with("nXow"), "{text}");
}

#[test]
fn confirm_sends_once_also_on_a_double_enter() {
    let mut rt = demo_runtime();
    audience(&mut rt, 12);
    type_mention(&mut rt);
    enter(&mut rt);
    assert!(asked(&rt));
    press(&mut rt, Key::Enter, Mods::NONE);
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    assert!(!asked(&rt));
    assert_eq!(sends(&rt), 1);
    assert!(rt.state.composer_doc().is_empty());
}

#[test]
fn six_people_and_code_send_at_once() {
    let mut rt = demo_runtime();
    audience(&mut rt, 6);
    type_mention(&mut rt);
    enter(&mut rt);
    assert!(!asked(&rt));
    assert_eq!(sends(&rt), 1);
    audience(&mut rt, 12);
    type_text(&mut rt, "``` ");
    type_text(&mut rt, "@channel");
    press(&mut rt, Key::Escape, Mods::NONE);
    enter(&mut rt);
    assert!(!asked(&rt), "code does not ask");
}

#[test]
fn an_unknown_count_asks_without_a_number() {
    let mut rt = demo_runtime();
    audience(&mut rt, 0);
    type_mention(&mut rt);
    enter(&mut rt);
    assert!(asked(&rt));
    assert!(!has_text(&rt, "people?"));
}

#[test]
fn a_thread_reply_asks_too() {
    let mut rt = demo_runtime();
    rt.click("CDEMOGEN");
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOGEN")
    });
    let root = rt
        .state
        .view_state()
        .messages
        .iter()
        .find(|m| m.reply_count > 0);
    let ts = root.expect("a thread root").ts.clone();
    rt.click(&format!("replies-{ts}"));
    wait(&mut rt, "the thread", |s| s.view_state().thread.is_some());
    audience(&mut rt, 12);
    type_mention(&mut rt);
    enter(&mut rt);
    assert!(asked(&rt));
    assert_eq!(sends(&rt), 0);
    enter(&mut rt);
    let broadcast = |c: &Command| matches!(c, Command::SendDoc { thread: Some(t), .. } if *t == ts);
    assert_eq!(count(&rt, broadcast), 1);
}

#[test]
fn an_edit_that_adds_a_mention_asks_before_saving() {
    let mut rt = demo_runtime();
    audience(&mut rt, 12);
    press(&mut rt, Key::Up, Mods::NONE);
    settle(&mut rt);
    let ts = rt.state.editing().expect("editing").to_string();
    // The edit box has no mention list, so the mention is put in as a paste would.
    rt.state.set_edit_doc(&Doc {
        blocks: vec![DocBlock::Paragraph(vec![Inline::Broadcast(
            Broadcast::Channel,
            Style::default(),
        )])],
    });
    rt.invalidate();
    settle(&mut rt);
    enter(&mut rt);
    assert!(asked(&rt));
    assert_eq!(edits(&rt), 0);
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.editing(), Some(ts.as_str()), "the box stays");
    enter(&mut rt);
    enter(&mut rt);
    assert_eq!(edits(&rt), 1);
    assert_eq!(rt.state.editing(), None);
}
