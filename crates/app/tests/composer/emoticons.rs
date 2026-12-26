//! Typed emoticons turn into emoji as you type and as you send. Headless, on demo data, with
//! real key events.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{
    Command, ComposerCleared, Doc, DocBlock, Inline, ShareCommand, Style, composer_key,
};
use std::sync::Arc;
use support::{channel, count, demo_runtime_keys, press, settle, type_text, wait};

const CMD: Mods = Mods::CMD;
const SHIFT: Mods = Mods::SHIFT;
const CMD_SHIFT: Mods = Mods {
    shift: true,
    ..Mods::CMD
};

fn open() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    wait(&mut rt, "sections", |s| s.view_state().sections_editable);
    rt.click("CDEMOGEN");
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOGEN")
    });
    settle(&mut rt);
    rt.click("composer-input");
    press(&mut rt, Key::Command('a'), CMD);
    press(&mut rt, Key::Backspace, Mods::NONE);
    settle(&mut rt);
    rt.state.record_commands();
    rt
}

fn text(t: &str) -> Inline {
    Inline::Text {
        text: t.into(),
        style: Style::default(),
    }
}

fn emoji(name: &str) -> Inline {
    Inline::Emoji {
        name: name.into(),
        skin_tone: None,
        style: Style::default(),
    }
}

fn smile() -> Inline {
    emoji("slightly_smiling_face")
}

fn para(i: Vec<Inline>) -> Doc {
    Doc {
        blocks: vec![DocBlock::Paragraph(i)],
    }
}

fn sent(rt: &Runtime<State>) -> Vec<Doc> {
    rt.state
        .sent_commands()
        .iter()
        .filter_map(|c| match c {
            Command::SendDoc { doc, .. }
            | Command::OpenDmAndSendDoc { doc, .. }
            | Command::EditDoc { doc, .. } => Some(doc.clone()),
            _ => None,
        })
        .collect()
}

/// Types `s` key by key, as typed.
fn keys(rt: &mut Runtime<State>, s: &str) {
    for c in s.chars() {
        type_text(rt, &c.to_string());
    }
}

/// Preferences > Messages, the switch clicked, closed again.
fn toggle(rt: &mut Runtime<State>) {
    press(rt, Key::Command(','), CMD);
    settle(rt);
    rt.click("prefs-nav-messages");
    settle(rt);
    rt.update(|_, tx| tx.scroll_into_view("prefs-emoticons"));
    settle(rt);
    rt.click("prefs-emoticons");
    press(rt, Key::Escape, Mods::NONE);
    settle(rt);
    rt.click("composer-input");
}

#[test]
fn a_space_converts_and_one_undo_gives_the_text_back_for_good() {
    let mut rt = open();
    keys(&mut rt, "hi :) ");
    let want = para(vec![text("hi "), smile(), text(" ")]);
    assert_eq!(rt.state.composer_doc(), want);
    press(&mut rt, Key::Command('z'), CMD);
    assert_eq!(rt.state.composer_text(), "hi :) ");
    keys(&mut rt, " x ");
    assert_eq!(rt.state.composer_text(), "hi :)  x ");

    // Redo and undo never convert.
    press(&mut rt, Key::Command('z'), CMD);
    press(&mut rt, Key::Command('z'), CMD_SHIFT);
    assert_eq!(rt.state.composer_text(), "hi :)  x ");
}

#[test]
fn a_new_line_converts_in_both_modes_and_the_mention_before_stays() {
    let mut rt = open();
    type_text(&mut rt, "@");
    press(&mut rt, Key::Enter, Mods::NONE);
    keys(&mut rt, ":(");
    press(&mut rt, Key::Enter, SHIFT);
    let DocBlock::Paragraph(first) = &rt.state.composer_doc().blocks[0] else {
        panic!("a paragraph");
    };
    assert!(
        matches!(first[0], Inline::User(..) | Inline::Broadcast(..)),
        "{first:?}"
    );
    assert_eq!(first.last(), Some(&emoji("disappointed")), "{first:?}");

    let mut rt = open();
    press(&mut rt, Key::Command(','), CMD);
    settle(&mut rt);
    rt.click("prefs-nav-messages");
    settle(&mut rt);
    rt.update(|_, tx| tx.scroll_into_view("prefs-enter-newline"));
    settle(&mut rt);
    rt.click("prefs-enter-newline");
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    rt.click("composer-input");
    keys(&mut rt, "<3");
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(
        rt.state.composer_doc().blocks[0],
        DocBlock::Paragraph(vec![emoji("heart")])
    );
    assert!(sent(&rt).is_empty());
}

#[test]
fn a_list_item_keeps_its_format() {
    let mut rt = open();
    press(&mut rt, Key::Command('8'), CMD_SHIFT);
    keys(&mut rt, "a ;) ");
    let DocBlock::List { items, .. } = &rt.state.composer_doc().blocks[0] else {
        panic!("a list");
    };
    assert_eq!(items[0], [text("a "), emoji("wink"), text(" ")]);
}

#[test]
fn code_links_slash_lines_and_pastes_stay_as_typed() {
    let code_mark = |rt: &mut Runtime<State>| press(rt, Key::Command('c'), CMD_SHIFT);
    let code_block = |rt: &mut Runtime<State>| {
        let mods = Mods {
            alt: true,
            ..CMD_SHIFT
        };
        press(rt, Key::Command('c'), mods);
    };
    for before in [code_mark as fn(&mut Runtime<State>), code_block] {
        let mut rt = open();
        before(&mut rt);
        keys(&mut rt, ":) ");
        assert_eq!(rt.state.composer_text(), ":) ");
    }
    for typed in ["/shrug :) ", "10:30 ", "a:) "] {
        let mut rt = open();
        keys(&mut rt, typed);
        assert_eq!(rt.state.composer_text(), typed);
    }
    let mut rt = open();
    rt.paste(":) ");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.composer_text(), ":) ");
    // A link over the words.
    let mut rt = open();
    keys(&mut rt, ":)");
    press(&mut rt, Key::Command('a'), CMD);
    rt.paste("https://x.test");
    rt.frame(1.0 / 60.0);
    press(&mut rt, Key::Right, Mods::NONE);
    keys(&mut rt, " ");
    assert_eq!(rt.state.composer_text(), ":) ");
}

#[test]
fn sending_converts_the_tail_and_empties_the_box() {
    // By Enter, only an emoticon.
    let mut rt = open();
    keys(&mut rt, ":)");
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(sent(&rt), [para(vec![smile()])]);
    assert_eq!(rt.state.composer_text(), "");

    // By the button.
    let mut rt = open();
    keys(&mut rt, "ok :D");
    settle(&mut rt);
    rt.click("composer-send");
    assert_eq!(sent(&rt), [para(vec![text("ok "), emoji("smile")])]);
    assert_eq!(rt.state.composer_text(), "");

    // In a thread.
    let mut rt = open();
    let root = rt.state.view_state().messages.iter();
    let root = { root }.find(|m| m.reply_count > 0).unwrap().ts.clone();
    rt.click(&format!("replies-{root}"));
    wait(&mut rt, "the thread", |s| s.view_state().thread.is_some());
    rt.click("thread-composer-input");
    rt.state.record_commands();
    keys(&mut rt, ":P");
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(sent(&rt), [para(vec![emoji("stuck_out_tongue")])]);
    assert_eq!(rt.state.thread_composer_text(), "");

    // As a new message.
    let mut rt = open();
    press(&mut rt, Key::Command('n'), CMD);
    type_text(&mut rt, "gr");
    wait(&mut rt, "the people", |s| !s.view_state().people.is_empty());
    press(&mut rt, Key::Enter, Mods::NONE);
    rt.click("composer-input");
    keys(&mut rt, ":)");
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(sent(&rt), [para(vec![smile()])]);
    assert_eq!(rt.state.new_message_text().unwrap_or(""), "");
}

#[test]
fn enter_on_a_dash_emoticon_sends_it_and_not_a_flag() {
    let mut rt = open();
    keys(&mut rt, ":-D");
    assert!(rt.state.autocomplete_list().is_none());
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(sent(&rt), [para(vec![emoji("smile")])]);
    assert_eq!(rt.state.composer_text(), "");
}

#[test]
fn the_switch_turns_it_off() {
    let mut rt = open();
    toggle(&mut rt);
    keys(&mut rt, "a :) :)");
    assert_eq!(rt.state.composer_text(), "a :) :)");
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(sent(&rt), [para(vec![text("a :) :)")])]);
    toggle(&mut rt);
    keys(&mut rt, ":) ");
    assert_eq!(rt.state.composer_doc(), para(vec![smile(), text(" ")]));
}

#[test]
fn a_scheduled_message_is_converted_and_the_box_clears() {
    let mut rt = open();
    keys(&mut rt, "bye :)");
    settle(&mut rt);
    let doc = rt.state.channel_schedule_doc().expect("schedulable");
    assert_eq!(doc, para(vec![text("bye "), smile()]));
    let key = composer_key(&channel(&rt), None);
    let mut v = rt.state.view_state().clone();
    v.composer_cleared = Some(ComposerCleared {
        key,
        text: String::new(),
        doc: Some(doc),
        seq: 1,
    });
    rt.state.publish_view(Arc::new(v));
    rt.invalidate();
    settle(&mut rt);
    assert_eq!(rt.state.composer_text(), "");
}

/// Waits for the newest message to be `doc`, as Slack took it.
fn wait_last(rt: &mut Runtime<State>, doc: Doc) {
    wait(rt, "the sent message", |s| {
        let last = s.view_state().messages.last();
        last.is_some_and(|m| m.local_id.is_none() && m.edit_doc.as_ref() == Some(&doc))
    });
}

#[test]
fn an_edit_keeps_an_old_tail_and_converts_a_new_one() {
    let mut rt = open();
    toggle(&mut rt);
    keys(&mut rt, "old :)");
    press(&mut rt, Key::Enter, Mods::NONE);
    wait_last(&mut rt, para(vec![text("old :)")]));
    toggle(&mut rt);
    rt.state.record_commands();
    press(&mut rt, Key::Up, Mods::NONE);
    settle(&mut rt);
    press(&mut rt, Key::Home, Mods::NONE);
    keys(&mut rt, "an ");
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(sent(&rt), [para(vec![text("an old :)")])]);

    wait_last(&mut rt, para(vec![text("an old :)")]));
    rt.state.record_commands();
    press(&mut rt, Key::Up, Mods::NONE);
    settle(&mut rt);
    // Pasted: typing the space would convert the `:)` before it.
    rt.paste(" ;)");
    rt.frame(1.0 / 60.0);
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(sent(&rt), [para(vec![text("an old :) "), emoji("wink")])]);
}

#[test]
fn the_forward_note_is_converted() {
    let mut rt = open();
    press(&mut rt, Key::Up, SHIFT);
    settle(&mut rt);
    press(&mut rt, Key::Text("f".into()), Mods::NONE);
    wait(&mut rt, "the destinations", |s| {
        !s.view_state().forward_targets.is_empty()
    });
    let to = rt.state.view_state().forward_targets[0].id.clone();
    support::hover(&mut rt, &format!("forward-target-{to}"));
    rt.click(&format!("forward-target-{to}"));
    settle(&mut rt);
    type_text(&mut rt, "see :)");
    press(&mut rt, Key::Enter, Mods::NONE);
    let note = |c: &Command| matches!(c, Command::Share(ShareCommand::Message { note, .. }) if note == "see :slightly_smiling_face:");
    assert_eq!(count(&rt, note), 1);
}

#[test]
fn a_broadcast_confirm_sends_the_converted_message_once() {
    let mut rt = open();
    let id = channel(&rt);
    let mut view = rt.state.view_state().clone();
    view.audiences.get_mut(&id).expect("a channel").members = 12;
    rt.state.publish_view(Arc::new(view));
    rt.invalidate();
    rt.frame(1.0 / 60.0);
    type_text(&mut rt, "@channel");
    press(&mut rt, Key::Enter, Mods::NONE);
    keys(&mut rt, ":)");
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    assert!(support::has_key(&rt, "broadcast-confirm"));
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    assert!(!support::has_key(&rt, "broadcast-confirm"));
    let got = sent(&rt);
    let [doc] = got.as_slice() else {
        panic!("{got:?}");
    };
    let DocBlock::Paragraph(line) = &doc.blocks[0] else {
        panic!("{doc:?}");
    };
    assert_eq!(line.last(), Some(&smile()));
    assert_eq!(rt.state.composer_text(), "");
}
