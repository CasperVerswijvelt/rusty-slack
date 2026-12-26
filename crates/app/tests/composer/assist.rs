//! What the message box does beyond text: typed list markers, `+:emoji:`. Headless, on demo data, with real key events.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, Doc, DocBlock, Inline, Style};
use support::{count, demo_runtime_keys, press, primary, settle, type_text, wait};

const GENERAL: &str = "CDEMOGEN";

fn open() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    rt.click(GENERAL);
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some(GENERAL)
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
