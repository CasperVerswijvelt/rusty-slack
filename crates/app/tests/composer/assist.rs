//! What the message box does beyond text: typed list markers. Headless, on demo data, with real key events.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Doc, DocBlock, Inline, Style};
use support::{demo_runtime_keys, press, primary, settle, type_text, wait};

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
