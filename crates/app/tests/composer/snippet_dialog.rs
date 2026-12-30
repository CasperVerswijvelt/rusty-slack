//! "Create a text snippet": what opens it, what is sent and which text is kept. Headless, on demo
//! data.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{
    Command, Doc, SNIPPET_MAX_BYTES, SnippetCommand, SnippetDraft, SnippetPhase, SnippetSend,
    composer_key,
};
use std::sync::Arc;
use support::{
    click, count, demo_runtime_keys, focused_key, has_key, has_text, info, press, primary, settle,
    type_text, wait,
};

const GENERAL: &str = "CDEMOGEN";
const DIALOG: &str = "snippet-dialog";
const CONTENT: &str = "snippet-content";
const UNKNOWN: &str = "Slack did not answer. Check the conversation before you try again.";

fn general() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    rt.click(GENERAL);
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some(GENERAL)
    });
    // It has a draft in the demo.
    rt.state.set_composer_doc(&Doc::default());
    rt.invalidate();
    settle(&mut rt);
    rt
}

/// #general with a thread open and its reply box focused; the thread's composer key.
fn in_thread() -> (Runtime<State>, String) {
    let mut rt = general();
    let messages = &rt.state.view_state().messages;
    let root = messages.iter().find(|m| m.reply_count > 0).unwrap();
    let root = root.ts.clone();
    rt.click(&format!("replies-{root}"));
    wait(&mut rt, "the thread", |s| s.view_state().thread.is_some());
    (rt, composer_key(GENERAL, Some(&root)))
}

/// Cmd+Shift+Return, Ctrl+Shift+Return off macOS.
fn shortcut(rt: &mut Runtime<State>) {
    press(rt, Key::Enter, with_shift(primary()));
    settle(rt);
}

fn with_shift(m: Mods) -> Mods {
    Mods { shift: true, ..m }
}

fn snippets(rt: &Runtime<State>) -> Vec<SnippetCommand> {
    let all = rt.state.sent_commands().iter();
    all.filter_map(|c| match c {
        Command::Snippet(c) => Some(c.clone()),
        _ => None,
    })
    .collect()
}

fn sent(rt: &Runtime<State>) -> Vec<(String, SnippetDraft)> {
    let all = snippets(rt).into_iter();
    all.filter_map(|c| match c {
        SnippetCommand::Send { key, draft, .. } => Some((key, draft)),
        _ => None,
    })
    .collect()
}

fn content(rt: &Runtime<State>) -> String {
    let fields = rt.state.snippet_fields();
    fields.expect("the dialog is open").2.to_string()
}

fn disabled(rt: &Runtime<State>, key: &str) -> bool {
    info(rt, key).unwrap_or_else(|| panic!("{key}")).disabled
}

/// Presses Create; only [`publish`] answers.
fn create(rt: &mut Runtime<State>) {
    support::windows::hold_core(rt);
    press(rt, Key::Enter, primary());
}

/// The core says so of the last snippet sent, from #general. The demo's own core is out of it.
fn publish(rt: &mut Runtime<State>, seq: u64, phase: SnippetPhase) {
    let mut v = rt.state.view_state().clone();
    let from = sent(rt).len() as u64;
    let send = SnippetSend { seq, from, phase };
    v.snippets = Arc::new([(GENERAL.to_string(), send)].into());
    rt.state.publish_view(Arc::new(v));
    rt.invalidate();
    settle(rt);
}

#[test]
fn the_shortcut_takes_the_box_s_text_and_creates_from_it() {
    let mut rt = general();
    type_text(&mut rt, "let a = 1;");
    shortcut(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some(CONTENT));
    assert_eq!(content(&rt), "let a = 1;");
    assert_eq!(rt.state.composer_text(), "let a = 1;");
    // Return and Tab are text.
    press(&mut rt, Key::Enter, Mods::NONE);
    press(&mut rt, Key::Tab, Mods::NONE);
    type_text(&mut rt, "b");
    assert_eq!(content(&rt), "let a = 1;\n\tb");
    press(&mut rt, Key::Enter, primary());
    let all = sent(&rt);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].0, GENERAL);
    assert_eq!(all[0].1.text, "let a = 1;\n\tb");
    assert_eq!(all[0].1.kind.id, "text");
    wait(&mut rt, "the snippet", |s| s.snippet_fields().is_none());
    assert!(!has_key(&rt, DIALOG));
    assert_eq!(rt.state.composer_text(), "");
    assert!(rt.state.composer_focused());
    let seen = |c: &Command| matches!(c, Command::Snippet(SnippetCommand::Seen { .. }));
    assert_eq!(count(&rt, seen), 1);
    // The next one starts empty.
    shortcut(&mut rt);
    assert_eq!(content(&rt), "");
}

#[test]
fn from_the_thread_box_it_goes_to_the_thread() {
    let (mut rt, key) = in_thread();
    type_text(&mut rt, "reply");
    shortcut(&mut rt);
    assert_eq!(content(&rt), "reply");
    press(&mut rt, Key::Enter, primary());
    assert_eq!(sent(&rt)[0].0, key);
    wait(&mut rt, "the snippet", |s| s.snippet_fields().is_none());
    assert_eq!(rt.state.thread_composer_text(), "");
    assert_eq!(
        focused_key(&rt).as_deref(),
        Some("thread-composer-input"),
        "the focus goes back to the thread's box"
    );
}

#[test]
fn a_box_changed_meanwhile_keeps_its_text() {
    let mut rt = general();
    type_text(&mut rt, "one");
    shortcut(&mut rt);
    create(&mut rt);
    // Too late: it was posted.
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    type_text(&mut rt, " two");
    publish(&mut rt, 1, SnippetPhase::Sent);
    assert_eq!(rt.state.composer_text(), "one two");
}

#[test]
fn a_box_whose_text_was_rewritten_here_keeps_it() {
    let mut rt = general();
    type_text(&mut rt, "one");
    shortcut(&mut rt);
    press(&mut rt, Key::Command('a'), primary());
    type_text(&mut rt, "other");
    assert_eq!(content(&rt), "other");
    create(&mut rt);
    publish(&mut rt, 1, SnippetPhase::Sent);
    assert!(!has_key(&rt, DIALOG));
    assert_eq!(rt.state.composer_text(), "one", "it was posted nowhere");
}

#[test]
fn closing_keeps_what_was_written() {
    let mut rt = general();
    shortcut(&mut rt);
    type_text(&mut rt, "kept");
    click(&mut rt, "snippet-title");
    type_text(&mut rt, "notes");
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, DIALOG));
    assert!(rt.state.composer_focused());
    // Text typed in the box later does not replace it.
    type_text(&mut rt, "hello");
    shortcut(&mut rt);
    let kept = Some(("notes", "text", "kept"));
    assert_eq!(rt.state.snippet_fields(), kept);
    click(&mut rt, "snippet-cancel");
    settle(&mut rt);
    assert_eq!(rt.state.composer_text(), "hello");
}

#[test]
fn a_copy_nobody_changed_follows_the_box() {
    let mut rt = general();
    type_text(&mut rt, "one");
    shortcut(&mut rt);
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    type_text(&mut rt, " two");
    shortcut(&mut rt);
    assert_eq!(content(&rt), "one two");
}

#[test]
fn a_failure_or_no_answer_keeps_the_text_and_can_be_tried_again() {
    let mut rt = general();
    type_text(&mut rt, "text");
    shortcut(&mut rt);
    let failed = SnippetPhase::Failed("Slack is not reachable.".into());
    for (seq, phase, words) in [
        (1, failed, "Slack is not reachable."),
        (2, SnippetPhase::Unknown, UNKNOWN),
    ] {
        create(&mut rt);
        publish(&mut rt, seq, SnippetPhase::Sending { can_cancel: true });
        assert!(disabled(&rt, "snippet-create"));
        type_text(&mut rt, "locked");
        press(&mut rt, Key::Tab, Mods::NONE);
        click(&mut rt, CONTENT);
        publish(&mut rt, seq, phase);
        assert!(has_text(&rt, words), "{words}");
        assert_eq!(content(&rt), "text");
        assert_eq!(rt.state.composer_text(), "text");
        assert!(!disabled(&rt, "snippet-create"));
        let seen = SnippetCommand::Seen {
            key: GENERAL.into(),
            seq,
        };
        assert_eq!(snippets(&rt).last(), Some(&seen));
    }
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    shortcut(&mut rt);
    assert!(has_text(&rt, UNKNOWN));
}

#[test]
fn a_failure_after_closing_is_told_in_a_toast() {
    let mut rt = general();
    type_text(&mut rt, "text");
    shortcut(&mut rt);
    create(&mut rt);
    publish(&mut rt, 1, SnippetPhase::Sending { can_cancel: false });
    assert!(disabled(&rt, "snippet-cancel"));
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, DIALOG));
    let cancel = |c: &Command| matches!(c, Command::Snippet(SnippetCommand::Cancel { .. }));
    assert_eq!(count(&rt, cancel), 0, "Slack is already asked to post it");
    publish(&mut rt, 1, SnippetPhase::Unknown);
    let toast = |c: &Command| matches!(c, Command::ShowToast { text } if text == UNKNOWN);
    assert_eq!(count(&rt, toast), 1);
}

#[test]
fn cancel_stops_a_send_that_can_be_stopped() {
    let mut rt = general();
    type_text(&mut rt, "text");
    shortcut(&mut rt);
    create(&mut rt);
    publish(&mut rt, 1, SnippetPhase::Sending { can_cancel: true });
    click(&mut rt, "snippet-cancel");
    settle(&mut rt);
    let cancel = SnippetCommand::Cancel {
        key: GENERAL.into(),
    };
    assert_eq!(snippets(&rt).last(), Some(&cancel));
    assert!(!has_key(&rt, DIALOG));
}

#[test]
fn create_needs_content_and_says_when_it_is_too_large() {
    let mut rt = general();
    shortcut(&mut rt);
    assert!(disabled(&rt, "snippet-create"));
    press(&mut rt, Key::Enter, primary());
    assert!(sent(&rt).is_empty());
    let line = "let value = compute(some, words);\n";
    let mut full = line.repeat(SNIPPET_MAX_BYTES / line.len() + 1);
    full.truncate(SNIPPET_MAX_BYTES);
    rt.paste(&full);
    settle(&mut rt);
    assert_eq!(content(&rt).len(), SNIPPET_MAX_BYTES);
    assert!(!disabled(&rt, "snippet-create"));
    type_text(&mut rt, "x");
    settle(&mut rt);
    assert!(disabled(&rt, "snippet-create"));
    assert!(has_text(&rt, "The snippet is over 1 MB."));
}

#[test]
fn the_type_is_picked_with_the_keyboard() {
    let mut rt = general();
    shortcut(&mut rt);
    assert!(has_text(&rt, "Untitled.txt"));
    press(&mut rt, Key::Tab, with_shift(Mods::NONE));
    assert_eq!(focused_key(&rt).as_deref(), Some("snippet-type"));
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    assert!(has_key(&rt, "snippet-type-menu"));
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, "snippet-type-menu") && has_key(&rt, DIALOG));
    assert_eq!(focused_key(&rt).as_deref(), Some("snippet-type"));
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    assert_ne!(rt.state.snippet_fields().unwrap().1, "text");
    assert!(!has_text(&rt, "Untitled.txt"));
    assert_eq!(focused_key(&rt).as_deref(), Some("snippet-type"));
}

/// The type menu opens at the choice, in sight, and a letter goes to the next type with it.
#[test]
fn the_type_menu_starts_at_the_choice_and_takes_letters() {
    let mut rt = general();
    shortcut(&mut rt);
    press(&mut rt, Key::Tab, with_shift(Mods::NONE));
    let kind = |rt: &Runtime<State>| rt.state.snippet_fields().unwrap().1.to_string();
    let mut pick = |letters: &str| {
        press(&mut rt, Key::Enter, Mods::NONE);
        settle(&mut rt);
        for l in letters.chars() {
            type_text(&mut rt, &l.to_string());
        }
        press(&mut rt, Key::Enter, Mods::NONE);
        settle(&mut rt);
        kind(&rt)
    };
    assert_eq!(pick(""), "text", "the choice");
    assert_eq!(pick("y"), "yaml");
    assert_eq!(pick(""), "yaml");
    assert_eq!(pick("cc"), "csharp");
    assert_eq!(pick("s"), "sass");
    assert_eq!(pick("y"), "yaml");
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    let list = info(&rt, "snippet-type-menu").unwrap().rect;
    let row = info(&rt, "snippet-type-yaml").unwrap().rect;
    assert!(
        row[1] >= list[1] && row[1] + row[3] <= list[1] + list[3],
        "in sight: {row:?} in {list:?}"
    );
}

#[test]
fn the_plus_menu_opens_it_but_not_in_a_new_message() {
    let mut rt = general();
    click(&mut rt, "composer-plus");
    settle(&mut rt);
    click(&mut rt, "create-snippet");
    settle(&mut rt);
    assert!(has_key(&rt, DIALOG));
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    press(&mut rt, Key::Command('n'), primary());
    settle(&mut rt);
    click(&mut rt, "composer-plus");
    settle(&mut rt);
    assert!(disabled(&rt, "create-snippet"));
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    click(&mut rt, "composer-input");
    type_text(&mut rt, "new");
    shortcut(&mut rt);
    assert!(!has_key(&rt, DIALOG));
}

#[test]
fn the_shortcut_does_nothing_in_an_edit_box() {
    let mut rt = general();
    type_text(&mut rt, "mine");
    press(&mut rt, Key::Enter, Mods::NONE);
    support::wait_sent(&mut rt, "mine", |s| &s.view_state().messages);
    press(&mut rt, Key::Up, Mods::NONE);
    settle(&mut rt);
    assert!(rt.state.editing().is_some());
    shortcut(&mut rt);
    assert!(!has_key(&rt, DIALOG));
    assert_eq!(rt.state.edit_field_text(), Some("mine"));
}
