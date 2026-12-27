//! What the message box does beyond text: typed list markers, `+:emoji:`, and the snippet offer
//! of a long paste. Headless, on demo data, with real key events.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, Doc, DocBlock, Inline, PLUS_NONE, PLUS_UNKNOWN, Style};
use support::{
    click, count, demo_runtime_keys, focused_key, has_key, press, primary, settle, type_text, wait,
};

const GENERAL: &str = "CDEMOGEN";
const OFFER: &str = "long-paste";

fn open() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    rt.click(GENERAL);
    // `latest_ts` comes with the history, after the channel is selected.
    wait(&mut rt, "the channel", |s| {
        let view = s.view_state();
        view.selected.as_deref() == Some(GENERAL) && view.latest_ts.is_some()
    });
    // It has a draft in the demo.
    rt.state.set_composer_doc(&Doc::default());
    rt.invalidate();
    settle(&mut rt);
    rt.click("composer-input");
    settle(&mut rt);
    rt.state.record_commands();
    rt
}

/// Types `s` key by key, as typed.
fn keys(rt: &mut Runtime<State>, s: &str) {
    for c in s.chars() {
        type_text(rt, &c.to_string());
    }
}

fn clear(rt: &mut Runtime<State>) {
    press(rt, Key::Command('a'), primary());
    press(rt, Key::Backspace, Mods::NONE);
    press(rt, Key::Backspace, Mods::NONE);
    settle(rt);
}

fn text(t: &str) -> Inline {
    Inline::Text {
        text: t.into(),
        style: Style::default(),
    }
}

fn list(ordered: bool, item: &str) -> DocBlock {
    DocBlock::List {
        ordered,
        indent: 0,
        offset: 0,
        border: false,
        items: vec![vec![text(item)]],
    }
}

#[test]
fn a_typed_marker_starts_a_list_and_undo_gives_it_back() {
    let mut rt = open();
    for (marker, ordered) in [("- ", false), ("* ", false), ("1. ", true)] {
        clear(&mut rt);
        keys(&mut rt, &format!("{marker}milk"));
        assert_eq!(
            rt.state.composer_doc().blocks,
            vec![list(ordered, "milk")],
            "{marker}"
        );
        clear(&mut rt);
        keys(&mut rt, marker);
        press(&mut rt, Key::Command('z'), primary());
        settle(&mut rt);
        assert_eq!(rt.state.composer_text(), marker, "one undo");
        keys(&mut rt, "eggs");
        assert_eq!(rt.state.composer_text(), format!("{marker}eggs"));
    }
}

#[test]
fn no_list_after_text_or_for_another_number() {
    let mut rt = open();
    for typed in ["a - b", "2. b", "1) b"] {
        clear(&mut rt);
        keys(&mut rt, typed);
        assert_eq!(rt.state.composer_text(), typed);
    }
}

fn reactions(rt: &Runtime<State>, ts: &str) -> Vec<(String, u32, bool)> {
    let rows = &rt.state.view_state().messages;
    let row = rows.iter().find(|m| m.ts == ts).expect("the message");
    let all = row.reactions.iter();
    all.map(|r| (r.emoji.name.clone(), r.count, r.mine))
        .collect()
}

fn added(rt: &Runtime<State>) -> Vec<(String, String)> {
    let all = rt.state.sent_commands().iter();
    all.filter_map(|c| match c {
        Command::AddReaction(_, ts, name) => Some((ts.clone(), name.clone())),
        _ => None,
    })
    .collect()
}

fn sends(rt: &Runtime<State>) -> usize {
    count(rt, |c| matches!(c, Command::SendDoc { .. }))
}

#[test]
fn plus_emoji_reacts_to_the_latest_message_and_never_takes_it_off() {
    let mut rt = open();
    let ts = rt.state.view_state().latest_ts.clone().expect("a message");
    let mine = |rt: &Runtime<State>| {
        let all = reactions(rt, &ts);
        all.into_iter().find(|(n, ..)| n == "tada")
    };
    keys(&mut rt, "+:tada:");
    // The autocomplete of `:tada` is closed by the second colon.
    press(&mut rt, Key::Enter, Mods::NONE);
    wait(&mut rt, "the reaction", |s| {
        let rows = &s.view_state().messages;
        let row = rows.iter().find(|m| m.ts == ts);
        row.is_some_and(|m| m.reactions.iter().any(|r| r.emoji.name == "tada" && r.mine))
    });
    assert_eq!(rt.state.composer_text(), "");
    assert_eq!(added(&rt), vec![(ts.clone(), "tada".to_string())]);
    let before = mine(&rt);
    keys(&mut rt, "+:tada:");
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.composer_text(), "");
    assert_eq!(mine(&rt), before, "your own reaction stays");
    assert_eq!(sends(&rt), 0);
}

#[test]
fn an_unknown_emoji_is_sent_as_text() {
    let mut rt = open();
    keys(&mut rt, "+:nosuchthing:");
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    assert_eq!(added(&rt), vec![]);
    assert_eq!(sends(&rt), 1);
}

/// Only join lines are loaded: as core says it, with `older` messages above them or none.
fn joins_only(rt: &mut Runtime<State>, older: bool) {
    rt.state.edit_view(|v| {
        v.latest_ts = None;
        v.has_older = older;
    });
    rt.invalidate();
}

fn said(rt: &Runtime<State>, words: &str) -> bool {
    count(
        rt,
        |c| matches!(c, Command::ShowToast { text } if text == words),
    ) == 1
}

fn asked_older(rt: &Runtime<State>) -> usize {
    count(rt, |c| matches!(c, Command::LoadOlder))
}

#[test]
fn plus_emoji_under_joins_asks_for_older_messages_and_reacts_after_them() {
    let mut rt = open();
    let ts = rt.state.view_state().latest_ts.clone().expect("a message");
    keys(&mut rt, "+:tada:");
    joins_only(&mut rt, true);
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(rt.state.composer_text(), "+:tada:");
    assert!(said(&rt, PLUS_UNKNOWN));
    assert_eq!((sends(&rt), asked_older(&rt)), (0, 1));
    assert_eq!(added(&rt), vec![]);

    // The page arrived.
    rt.state.edit_view(|v| v.latest_ts = Some(ts.clone()));
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    assert_eq!(added(&rt), vec![(ts, "tada".to_string())]);
    assert_eq!(rt.state.composer_text(), "");
}

#[test]
fn plus_emoji_with_no_message_at_all_keeps_the_text() {
    let mut rt = open();
    keys(&mut rt, "+:tada:");
    joins_only(&mut rt, false);
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(rt.state.composer_text(), "+:tada:");
    assert!(said(&rt, PLUS_NONE));
    assert_eq!((sends(&rt), asked_older(&rt)), (0, 0));
}

fn long() -> String {
    "line of a long log ".repeat(250)
}

fn paste_after(rt: &mut Runtime<State>, typed: &str) {
    keys(rt, typed);
    rt.paste(long());
    settle(rt);
}

#[test]
fn a_short_paste_gets_no_offer() {
    let mut rt = open();
    rt.paste("a".repeat(3999));
    settle(&mut rt);
    assert!(!has_key(&rt, OFFER));
}

#[test]
fn cancelling_the_snippet_leaves_the_box() {
    let mut rt = open();
    paste_after(&mut rt, "see: ");
    assert!(has_key(&rt, OFFER));
    let all = format!("see: {}", long());
    assert_eq!(rt.state.composer_text(), all, "the paste is immediate");
    click(&mut rt, "long-paste-create");
    settle(&mut rt);
    assert_eq!(rt.state.snippet_fields().expect("the dialog").2, long());
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.composer_text(), all);
    assert!(has_key(&rt, OFFER));
}

#[test]
fn a_sent_snippet_takes_out_exactly_the_pasted_part() {
    let mut rt = open();
    paste_after(&mut rt, "see: ");
    keys(&mut rt, " thanks");
    click(&mut rt, "long-paste-create");
    settle(&mut rt);
    press(&mut rt, Key::Enter, primary());
    wait(&mut rt, "the snippet", |s| s.snippet_fields().is_none());
    settle(&mut rt);
    assert_eq!(rt.state.composer_text(), "see:  thanks");
    assert!(!has_key(&rt, OFFER));
}

#[test]
fn the_offer_goes_when_dismissed_deleted_or_left() {
    let mut rt = open();
    paste_after(&mut rt, "");
    click(&mut rt, "long-paste-keep");
    settle(&mut rt);
    assert!(!has_key(&rt, OFFER));
    assert_eq!(rt.state.composer_text(), long());

    clear(&mut rt);
    paste_after(&mut rt, "");
    clear(&mut rt);
    assert!(!has_key(&rt, OFFER), "deleted");

    paste_after(&mut rt, "");
    rt.click("CDEMOENG");
    wait(&mut rt, "another channel", |s| {
        s.view_state().selected.as_deref() != Some(GENERAL)
    });
    rt.click(GENERAL);
    wait(&mut rt, "back", |s| {
        s.view_state().selected.as_deref() == Some(GENERAL)
    });
    settle(&mut rt);
    assert!(!has_key(&rt, OFFER), "left");
}

#[test]
fn esc_in_the_offer_dismisses_it() {
    let mut rt = open();
    paste_after(&mut rt, "");
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(has_key(&rt, OFFER), "Esc in the box leaves the offer");
    let back = Mods {
        shift: true,
        ..Mods::NONE
    };
    for _ in 0..30 {
        if focused_key(&rt).as_deref() == Some("long-paste-keep") {
            break;
        }
        press(&mut rt, Key::Tab, back);
        settle(&mut rt);
    }
    assert_eq!(focused_key(&rt).as_deref(), Some("long-paste-keep"));
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, OFFER));
    assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"));
}

#[test]
fn in_a_thread_box_the_reaction_goes_to_the_threads_latest_message() {
    let mut rt = open();
    let rows = &rt.state.view_state().messages;
    let root = rows.iter().find(|m| m.reply_count > 0).expect("a thread");
    let root = root.ts.clone();
    rt.click(&format!("replies-{root}"));
    wait(&mut rt, "the thread", |s| {
        let thread = s.view_state().thread.as_ref();
        thread.is_some_and(|t| t.rows.len() > 1)
    });
    settle(&mut rt);
    let thread = rt.state.view_state().thread.as_ref().unwrap();
    let last = thread.rows.last().unwrap().ts.clone();
    rt.click("thread-composer-input");
    keys(&mut rt, "+:tada:");
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    assert_eq!(added(&rt), vec![(last, "tada".to_string())]);
    assert_eq!(rt.state.thread_composer_text(), "");
}

/// The address becomes a link on the selected words, which are the writer's own: nothing
/// offers to take them out.
#[test]
fn a_long_address_over_a_selection_links_it_and_offers_nothing() {
    let mut rt = open();
    keys(&mut rt, "my own words");
    press(&mut rt, Key::Command('a'), primary());
    rt.paste(format!("https://example.com/{}", "a".repeat(4000)));
    settle(&mut rt);
    assert_eq!(rt.state.composer_text(), "my own words");
    assert!(!has_key(&rt, OFFER));
}
