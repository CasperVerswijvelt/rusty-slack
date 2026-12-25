//! "Send to N people?" before a mention of everyone goes out. Headless, on demo data. The demo's
//! channels hold six people, so the tests publish a view that counts more.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, Doc};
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
fn five_people_and_code_send_at_once() {
    let mut rt = demo_runtime();
    audience(&mut rt, 5);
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
fn the_count_that_arrives_shows_and_the_dialog_stays() {
    let mut rt = demo_runtime();
    audience(&mut rt, 0);
    type_mention(&mut rt);
    enter(&mut rt);
    audience(&mut rt, 12);
    assert!(has_text(&rt, "Send to 12 people?"));
    audience(&mut rt, 3);
    assert!(asked(&rt) && has_text(&rt, "Send to 3 people?"));
}

#[test]
fn shrug_asks_before_it_posts() {
    let mut rt = demo_runtime();
    audience(&mut rt, 12);
    type_text(&mut rt, "/shrug ");
    type_mention(&mut rt);
    enter(&mut rt);
    assert!(asked(&rt));
    assert_eq!(runs(&rt), 0);
    enter(&mut rt);
    assert_eq!(runs(&rt), 1);
}

fn runs(rt: &Runtime<State>) -> usize {
    count(rt, |c| matches!(c, Command::RunSlash { .. }))
}

#[test]
fn me_asks_before_it_posts() {
    let mut rt = demo_runtime();
    audience(&mut rt, 12);
    type_text(&mut rt, "/me ");
    type_mention(&mut rt);
    enter(&mut rt);
    assert!(asked(&rt));
    assert_eq!(runs(&rt), 0);
    enter(&mut rt);
    assert_eq!(runs(&rt), 1);
}

/// `/me` in a thread's reply box still posts to the channel.
#[test]
fn me_in_the_thread_pane_asks_too() {
    let mut rt = demo_runtime();
    open_thread(&mut rt);
    type_text(&mut rt, "/me ");
    type_mention(&mut rt);
    enter(&mut rt);
    assert!(asked(&rt));
    assert_eq!(runs(&rt), 0);
    enter(&mut rt);
    assert_eq!(runs(&rt), 1);
}

/// Opens a thread of #general and types a mention in its reply box. Returns the root's ts.
fn mention_in_thread(rt: &mut Runtime<State>) -> String {
    let ts = open_thread(rt);
    type_mention(rt);
    ts
}

/// Opens a thread of #general, counted at 12. Returns the root's ts.
fn open_thread(rt: &mut Runtime<State>) -> String {
    rt.click("CDEMOGEN");
    wait(rt, "the channel", |s| {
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
    wait(rt, "the thread", |s| s.view_state().thread.is_some());
    audience(rt, 12);
    ts
}

#[test]
fn a_thread_reply_sends_at_once() {
    let mut rt = demo_runtime();
    let ts = mention_in_thread(&mut rt);
    enter(&mut rt);
    assert!(!asked(&rt));
    let reply = |c: &Command| matches!(c, Command::SendDoc { thread: Some(t), .. } if *t == ts);
    assert_eq!(count(&rt, reply), 1);
}

#[test]
fn a_reply_also_sent_to_the_channel_asks_and_closes_with_its_thread() {
    let mut rt = demo_runtime();
    mention_in_thread(&mut rt);
    rt.click("thread-broadcast");
    enter(&mut rt);
    assert!(asked(&rt));
    assert_eq!(sends(&rt), 0);
    let mut view = rt.state.view_state().clone();
    view.thread = None;
    rt.state.publish_view(Arc::new(view));
    rt.invalidate();
    settle(&mut rt);
    assert!(!asked(&rt));
    type_text(&mut rt, "back");
    let text = rt.state.composer_doc().to_draft();
    assert!(
        text.ends_with("back"),
        "the channel box has the focus: {text}"
    );
}
