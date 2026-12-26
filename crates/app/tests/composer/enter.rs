//! What Enter does in each message box, in both modes of Preferences > Messages. Headless, on
//! demo data, with real key events.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{
    Command, Doc, DocBlock, Inline, ScheduledCommand, ScheduledRow, ScheduledView, ShareCommand,
    ViewBody, ViewData, ViewKind, ViewStatus,
};
use std::sync::Arc;
use support::{
    count, demo_runtime_keys, has_key, hover, press, settle, type_text, wait, wait_sent,
};

const GENERAL: &str = "CDEMOGEN";
const SHIFT: Mods = Mods::SHIFT;
const CMD: Mods = Mods::CMD;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Box_ {
    Channel,
    Thread,
    New,
    Edit,
    Scheduled,
}

const BOXES: [Box_; 5] = [
    Box_::Channel,
    Box_::Thread,
    Box_::New,
    Box_::Edit,
    Box_::Scheduled,
];

fn sends(rt: &Runtime<State>) -> usize {
    count(rt, |c| {
        matches!(
            c,
            Command::SendDoc { .. }
                | Command::OpenDmAndSendDoc { .. }
                | Command::EditDoc { .. }
                | Command::Scheduled(ScheduledCommand::EditScheduled { .. })
        )
    })
}

fn text(rt: &Runtime<State>, at: Box_) -> String {
    let s = &rt.state;
    match at {
        Box_::Channel => s.composer_text().to_string(),
        Box_::Thread => s.thread_composer_text().to_string(),
        Box_::New => s.new_message_text().expect("New message").to_string(),
        Box_::Edit => s.edit_field_text().expect("an edit").to_string(),
        Box_::Scheduled => s.scheduled_edit_text().expect("an edit").to_string(),
    }
}

fn clear(rt: &mut Runtime<State>) {
    press(rt, Key::Command('a'), CMD);
    press(rt, Key::Backspace, Mods::NONE);
    // An empty list or code block stays one: Backspace again makes it a paragraph.
    press(rt, Key::Backspace, Mods::NONE);
}

/// Picks the mode in Preferences and closes them again.
fn set_mode(rt: &mut Runtime<State>, newline: bool) {
    press(rt, Key::Command(','), CMD);
    settle(rt);
    rt.click("prefs-nav-messages");
    settle(rt);
    let row = if newline {
        "prefs-enter-newline"
    } else {
        "prefs-enter-send"
    };
    rt.update(|_, tx| tx.scroll_into_view(row));
    settle(rt);
    rt.click(row);
    press(rt, Key::Escape, Mods::NONE);
    settle(rt);
}

/// A runtime with box `at` empty and focused.
fn open(at: Box_, newline: bool) -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    wait(&mut rt, "sections", |s| s.view_state().sections_editable);
    if newline {
        set_mode(&mut rt, true);
    }
    rt.click(GENERAL);
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some(GENERAL)
    });
    settle(&mut rt);
    match at {
        Box_::Channel => {
            rt.click("composer-input");
            clear(&mut rt);
        }
        Box_::Thread => {
            let root = rt.state.view_state().messages.iter();
            let root = { root }.find(|m| m.reply_count > 0).unwrap().ts.clone();
            rt.click(&format!("replies-{root}"));
            wait(&mut rt, "the thread", |s| s.view_state().thread.is_some());
            rt.click("thread-composer-input");
        }
        Box_::New => {
            press(&mut rt, Key::Command('n'), CMD);
            type_text(&mut rt, "gr");
            wait(&mut rt, "the people", |s| !s.view_state().people.is_empty());
            press(&mut rt, Key::Enter, Mods::NONE);
            rt.click("composer-input");
        }
        Box_::Edit => {
            rt.click("composer-input");
            clear(&mut rt);
            type_text(&mut rt, "mine");
            let send = if newline { CMD } else { Mods::NONE };
            press(&mut rt, Key::Enter, send);
            wait_sent(&mut rt, "mine", |s| &s.view_state().messages);
            press(&mut rt, Key::Up, Mods::NONE);
            settle(&mut rt);
            clear(&mut rt);
        }
        Box_::Scheduled => {
            // Scheduling is off (#70), so the view is published by hand.
            let row = ScheduledRow {
                id: "Q1".into(),
                channel: GENERAL.into(),
                channel_label: "#general".into(),
                destination: "in #general".into(),
                author: "You".into(),
                avatar: None,
                spans: Vec::new(),
                edit_doc: Doc::from_mrkdwn("later"),
                when_label: "tomorrow at 9:00".into(),
                editable: true,
            };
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
            clear(&mut rt);
        }
    }
    settle(&mut rt);
    rt.state.record_commands();
    assert_eq!(text(&rt, at), "", "{at:?}");
    rt
}

#[test]
fn plain_shift_and_cmd_enter_in_every_box_and_mode() {
    for newline in [false, true] {
        for at in BOXES {
            let case = format!("{at:?} newline={newline}");
            let mut rt = open(at, newline);
            type_text(&mut rt, "a");
            press(&mut rt, Key::Enter, SHIFT);
            type_text(&mut rt, "b");
            assert_eq!(text(&rt, at).lines().count(), 2, "{case} Shift+Enter");
            assert_eq!(sends(&rt), 0, "{case}");
            if newline {
                press(&mut rt, Key::Enter, Mods::NONE);
                type_text(&mut rt, "c");
                assert_eq!(text(&rt, at).lines().count(), 3, "{case} Enter");
                assert_eq!(sends(&rt), 0, "{case}");
                press(&mut rt, Key::Enter, CMD);
            } else {
                press(&mut rt, Key::Enter, Mods::NONE);
            }
            assert_eq!(sends(&rt), 1, "{case}");

            // Cmd+Enter sends in the default mode too, and once.
            let mut rt = open(at, newline);
            type_text(&mut rt, "d");
            press(&mut rt, Key::Enter, CMD);
            assert_eq!(sends(&rt), 1, "{case} Cmd+Enter");
        }
    }
}

#[test]
fn a_list_a_quote_and_a_code_block_keep_enter_and_send_on_cmd_enter() {
    let chords = [
        ("list", '8', Mods { shift: true, ..CMD }),
        ("quote", '9', Mods { shift: true, ..CMD }),
        (
            "code",
            'c',
            Mods {
                shift: true,
                alt: true,
                ..CMD
            },
        ),
    ];
    for newline in [false, true] {
        for at in BOXES {
            for (name, key, mods) in chords {
                let case = format!("{at:?} {name} newline={newline}");
                let mut rt = open(at, newline);
                press(&mut rt, Key::Command(key), mods);
                type_text(&mut rt, "a");
                press(&mut rt, Key::Enter, Mods::NONE);
                type_text(&mut rt, "b");
                assert_eq!(text(&rt, at).lines().count(), 2, "{case} Enter");
                assert_eq!(sends(&rt), 0, "{case}");
                press(&mut rt, Key::Enter, CMD);
                assert_eq!(sends(&rt), 1, "{case} Cmd+Enter");
            }
        }
    }
}

#[test]
fn with_suggestions_open_enter_accepts_and_cmd_enter_sends_what_is_typed() {
    for newline in [false, true] {
        for at in [Box_::Channel, Box_::Thread, Box_::New] {
            let case = format!("{at:?} newline={newline}");
            let mut rt = open(at, newline);
            type_text(&mut rt, "hi @");
            assert!(rt.state.autocomplete_list().is_some(), "{case}");
            press(&mut rt, Key::Enter, Mods::NONE);
            assert!(rt.state.autocomplete_list().is_none(), "{case}");
            assert_eq!(sends(&rt), 0, "{case} Enter accepts");

            let mut rt = open(at, newline);
            type_text(&mut rt, "hi @");
            press(&mut rt, Key::Enter, CMD);
            assert_eq!(sends(&rt), 1, "{case} Cmd+Enter");
            settle(&mut rt);
            assert!(rt.state.autocomplete_list().is_none(), "{case} list left");
        }
    }
}

#[test]
fn an_open_draft_follows_a_change_of_mode() {
    let mut rt = open(Box_::Channel, false);
    type_text(&mut rt, "a");
    set_mode(&mut rt, true);
    rt.click("composer-input");
    press(&mut rt, Key::Enter, Mods::NONE);
    type_text(&mut rt, "b");
    assert_eq!(rt.state.composer_text().lines().count(), 2);
    assert_eq!(sends(&rt), 0);
    set_mode(&mut rt, false);
    rt.click("composer-input");
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(sends(&rt), 1);
}

#[test]
fn cmd_enter_on_an_empty_box_sends_nothing() {
    for newline in [false, true] {
        for at in BOXES {
            let mut rt = open(at, newline);
            press(&mut rt, Key::Enter, CMD);
            assert_eq!(sends(&rt), 0, "{at:?} newline={newline}");
        }
    }
}

#[test]
fn the_forward_note_and_search_keep_enter_as_send() {
    let mut rt = open(Box_::Channel, true);
    press(&mut rt, Key::Up, SHIFT);
    settle(&mut rt);
    press(&mut rt, Key::Text("f".into()), Mods::NONE);
    wait(&mut rt, "the destinations", |s| {
        !s.view_state().forward_targets.is_empty()
    });
    let to = rt.state.view_state().forward_targets[0].id.clone();
    hover(&mut rt, &format!("forward-target-{to}"));
    rt.click(&format!("forward-target-{to}"));
    settle(&mut rt);
    type_text(&mut rt, "note");
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    let forwarded = |c: &Command| matches!(c, Command::Share(ShareCommand::Message { .. }));
    assert_eq!(count(&rt, forwarded), 1);
    assert!(!has_key(&rt, "forward-modal"));

    press(&mut rt, Key::Command('g'), CMD);
    type_text(&mut rt, "the");
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(count(&rt, |c| matches!(c, Command::Search { .. })), 1);
}

/// The document of the one send or save, made with Cmd+Enter.
fn sent_doc(rt: &mut Runtime<State>) -> Doc {
    press(rt, Key::Enter, CMD);
    assert_eq!(sends(rt), 1, "Cmd+Enter");
    let mut docs = rt.state.sent_commands().iter().filter_map(|c| match c {
        Command::SendDoc { doc, .. }
        | Command::OpenDmAndSendDoc { doc, .. }
        | Command::EditDoc { doc, .. }
        | Command::Scheduled(ScheduledCommand::EditScheduled { doc, .. }) => Some(doc.clone()),
        _ => None,
    });
    docs.next().expect("a document")
}

/// The blocks of `doc` as their kind and plain lines.
fn blocks(doc: &Doc) -> Vec<(&'static str, Vec<String>)> {
    let plain = |line: &[Inline]| {
        line.iter()
            .map(|i| match i {
                Inline::Text { text, .. } => text.as_str(),
                other => panic!("{other:?}"),
            })
            .collect::<String>()
    };
    doc.blocks
        .iter()
        .map(|b| match b {
            DocBlock::Paragraph(line) => ("text", vec![plain(line)]),
            DocBlock::List { ordered, items, .. } => (
                if *ordered { "numbered" } else { "bullet" },
                items.iter().map(|i| plain(i)).collect(),
            ),
            DocBlock::Code { text, .. } => ("code", text.lines().map(Into::into).collect()),
            other => panic!("{other:?}"),
        })
        .collect()
}

#[derive(Debug, Clone, Copy)]
enum Step {
    Type(&'static str),
    Press(Key0, Mods),
}

#[derive(Debug, Clone, Copy)]
enum Key0 {
    Enter,
    Numbered,
}

#[test]
fn enter_in_lists_and_code_in_every_box_and_mode() {
    use Key0::{Enter, Numbered};
    use Step::{Press, Type};
    const LIST: Step = Press(Numbered, Mods { shift: true, ..CMD });
    const ENTER: Step = Press(Enter, Mods::NONE);
    const SOFT: Step = Press(Enter, SHIFT);
    type Want = &'static [(&'static str, &'static [&'static str])];
    let table: [(&str, &[Step], Want); 7] = [
        (
            "a numbered list continues",
            &[LIST, Type("a"), ENTER, Type("b")],
            &[("numbered", &["a", "b"])],
        ),
        (
            "Enter on an empty item leaves the list",
            &[LIST, Type("a"), ENTER, ENTER, Type("b")],
            &[("numbered", &["a"]), ("text", &["b"])],
        ),
        (
            "Shift+Enter in a list",
            &[LIST, Type("a"), SOFT, Type("b")],
            &[("numbered", &["a", "b"])],
        ),
        (
            "Shift+Enter in code",
            &[Type("```"), Type("a"), SOFT, Type("b")],
            &[("code", &["a", "b"])],
        ),
        (
            "Enter after a typed fence",
            &[Type("```"), Type("a"), ENTER, Type("b")],
            &[("code", &["a", "b"])],
        ),
        (
            "Enter on an empty typed fence adds a line",
            &[Type("```"), ENTER, Type("b")],
            &[("code", &["", "b"])],
        ),
        (
            "Shift+Enter on an empty typed fence adds a line",
            &[Type("```"), SOFT, Type("b")],
            &[("code", &["", "b"])],
        ),
    ];
    for newline in [false, true] {
        for at in BOXES {
            for (name, steps, want) in &table {
                let case = format!("{at:?} {name} newline={newline}");
                let mut rt = open(at, newline);
                for step in *steps {
                    match *step {
                        Type(t) => type_text(&mut rt, t),
                        Press(Enter, mods) => press(&mut rt, Key::Enter, mods),
                        Press(Numbered, mods) => press(&mut rt, Key::Command('7'), mods),
                    }
                }
                assert_eq!(sends(&rt), 0, "{case}");
                let got = blocks(&sent_doc(&mut rt));
                let want: Vec<(&str, Vec<String>)> = want
                    .iter()
                    .map(|(kind, l)| (*kind, l.iter().map(|l| l.to_string()).collect()))
                    .collect();
                assert_eq!(got, want, "{case}");
            }
        }
    }
}

#[test]
fn cmd_shift_enter_does_not_send() {
    for newline in [false, true] {
        for at in BOXES {
            let mut rt = open(at, newline);
            type_text(&mut rt, "a");
            press(&mut rt, Key::Enter, Mods { shift: true, ..CMD });
            assert_eq!(sends(&rt), 0, "{at:?} newline={newline}");
        }
    }
}

#[test]
fn a_typed_fence_is_its_own_undo_step_and_takes_the_rest_of_the_line() {
    for at in BOXES {
        // Key by key, as typed.
        let mut rt = open(at, false);
        for _ in 0..3 {
            type_text(&mut rt, "`");
        }
        assert_eq!(text(&rt, at), "", "{at:?}");
        press(&mut rt, Key::Command('z'), CMD);
        assert_eq!(text(&rt, at), "```", "{at:?} one undo");
        assert_eq!(blocks(&sent_doc(&mut rt))[0].0, "text", "{at:?}");

        let mut rt = open(at, false);
        type_text(&mut rt, "tail");
        press(&mut rt, Key::Home, Mods::NONE);
        type_text(&mut rt, "```");
        let got = blocks(&sent_doc(&mut rt));
        assert_eq!(got, [("code", vec!["tail".to_string()])], "{at:?}");

        // On a line under another one only that line becomes code; inside it backticks stay.
        let mut rt = open(at, false);
        type_text(&mut rt, "a");
        press(&mut rt, Key::Enter, SHIFT);
        type_text(&mut rt, "```");
        type_text(&mut rt, "```");
        let got = blocks(&sent_doc(&mut rt));
        let want = [
            ("text", vec!["a".to_string()]),
            ("code", vec!["```".to_string()]),
        ];
        assert_eq!(got, want, "{at:?}");
    }
}

#[test]
fn enter_twice_in_a_typed_fence_leaves_it() {
    for at in BOXES {
        let mut rt = open(at, false);
        type_text(&mut rt, "```");
        press(&mut rt, Key::Enter, Mods::NONE);
        press(&mut rt, Key::Enter, Mods::NONE);
        type_text(&mut rt, "b");
        assert_eq!(sends(&rt), 0, "{at:?}");
        let got = blocks(&sent_doc(&mut rt));
        assert_eq!(got.last(), Some(&("text", vec!["b".to_string()])), "{at:?}");
    }
}

#[test]
fn a_typed_fence_block_is_left_with_backspace_or_down() {
    let mut rt = open(Box_::Channel, false);
    type_text(&mut rt, "```");
    press(&mut rt, Key::Backspace, Mods::NONE);
    type_text(&mut rt, "a");
    assert_eq!(blocks(&sent_doc(&mut rt))[0].0, "text");

    let mut rt = open(Box_::Channel, false);
    type_text(&mut rt, "```");
    type_text(&mut rt, "a");
    press(&mut rt, Key::Down, Mods::NONE);
    type_text(&mut rt, "b");
    let got = blocks(&sent_doc(&mut rt));
    let want = [
        ("code", vec!["a".to_string()]),
        ("text", vec!["b".to_string()]),
    ];
    assert_eq!(got, want);
}
