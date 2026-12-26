//! The commands that write or send: what asks first, what stays in the box, and the New message
//! pane.

use crate::support;
use rune::{ClipboardContent, ClipboardImage, Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, NEW_MESSAGE_KEY};
use support::{demo_runtime_keys, focused_key, has_key, press, settle, type_text, wait};

/// A channel of the demo that can be archived.
const CHANNEL: &str = "CDEMORND";

fn in_channel() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    rt.poll = Some(rusty_slack::ui::poll);
    rt.click(CHANNEL);
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some(CHANNEL) && !s.view_state().messages.is_empty()
    });
    rt.click("composer-input");
    rt
}

fn enter(rt: &mut Runtime<State>, line: &str) {
    type_text(rt, line);
    press(rt, Key::Enter, Mods::NONE);
}

/// Runs frames until `done`, which reads the screen.
fn frames_until(rt: &mut Runtime<State>, what: &str, done: impl Fn(&Runtime<State>) -> bool) {
    let start = std::time::Instant::now();
    while !done(rt) {
        assert!(start.elapsed().as_secs() < 30, "timed out: {what}");
        std::thread::sleep(std::time::Duration::from_millis(10));
        rt.state.refresh();
        rt.invalidate();
        settle(rt);
    }
}

/// Waits for the confirm, which takes the focus.
fn asked(rt: &mut Runtime<State>, line: &str) {
    frames_until(rt, line, |rt| has_key(rt, "details-confirm"));
    settle(rt);
    assert_eq!(
        focused_key(rt).as_deref(),
        Some("details-confirm-ok"),
        "{line}"
    );
}

/// A PNG header with a valid size, as the clipboard checks it.
fn png() -> Vec<u8> {
    let mut b = b"\x89PNG\r\n\x1a\n".to_vec();
    b.extend([0, 0, 0, 13]);
    b.extend(b"IHDR");
    b.extend(8u32.to_be_bytes());
    b.extend(8u32.to_be_bytes());
    b.extend([8, 6, 0, 0, 0, 0, 0, 0, 0]);
    b
}

fn says(s: &State, text: &str) -> bool {
    s.view_state().messages.iter().any(|m| {
        let doc = m.edit_doc.as_ref();
        doc.is_some_and(|d| d.to_draft().ends_with(text))
    })
}

#[test]
fn archive_and_remove_ask_without_the_details_and_a_no_gives_the_line_back() {
    for line in ["/archive ", "/remove ada ", "/kick Ada Lovelace "] {
        let mut rt = in_channel();
        enter(&mut rt, line);
        asked(&mut rt, line);
        press(&mut rt, Key::Escape, Mods::NONE);
        frames_until(&mut rt, line, |rt| rt.state.composer_text() == line);
        assert!(!has_key(&rt, "details-confirm"), "{line}");
        assert!(!rt.state.view_state().is_archived(CHANNEL), "{line}");
    }
}

#[test]
fn a_yes_archives() {
    let mut rt = in_channel();
    enter(&mut rt, "/archive ");
    asked(&mut rt, "/archive");
    rt.click("details-confirm-ok");
    wait(&mut rt, "archived", |s| s.view_state().is_archived(CHANNEL));
}

#[test]
fn a_bare_rename_or_description_opens_its_form() {
    for line in ["/rename ", "/description "] {
        let mut rt = in_channel();
        enter(&mut rt, line);
        frames_until(&mut rt, line, |rt| has_key(rt, "form-input"));
        settle(&mut rt);
        assert_eq!(focused_key(&rt).as_deref(), Some("form-input"), "{line}");
    }
}

#[test]
fn msg_sends_to_the_person_and_keeps_the_files_in_the_box() {
    let mut rt = in_channel();
    let image = ClipboardImage::from_png(png()).expect("a png");
    rt.frame(1.0 / 60.0);
    rt.paste_content(ClipboardContent::new("").with_image(image));
    let files = |s: &State| {
        let strips = &s.view_state().pending_files;
        let strip = strips.get(&slack_core::composer_key(CHANNEL, None));
        strip.map_or(0, |p| p.files.len())
    };
    frames_until(&mut rt, "the file", |rt| files(&rt.state) == 1);
    enter(&mut rt, "/msg @ada see you at noon");
    wait(&mut rt, "the message", |s| says(s, "see you at noon"));
    assert_ne!(rt.state.view_state().selected.as_deref(), Some(CHANNEL));
    assert_eq!(files(&rt.state), 1);
}

#[test]
fn msg_that_mentions_everyone_asks_and_a_no_sends_nothing() {
    let mut rt = in_channel();
    type_text(&mut rt, "/msg #general @chan");
    press(&mut rt, Key::Enter, Mods::NONE);
    press(&mut rt, Key::Enter, Mods::NONE);
    asked(&mut rt, "/msg");
    press(&mut rt, Key::Escape, Mods::NONE);
    frames_until(&mut rt, "the line", |rt| {
        rt.state.composer_text().starts_with("/msg #general")
    });
    assert_eq!(rt.state.view_state().selected.as_deref(), Some(CHANNEL));
}

/// The New message pane with Ada picked and its message box focused.
fn new_message() -> Runtime<State> {
    let mut rt = in_channel();
    enter(&mut rt, "/send ");
    frames_until(&mut rt, "the pane", |rt| {
        rt.state.new_message_text().is_some()
    });
    type_text(&mut rt, "ada");
    wait(&mut rt, "the people", |s| {
        let first = s.view_state().people.first();
        first.is_some_and(|p| p.id == "UDEMO1")
    });
    press(&mut rt, Key::Enter, Mods::NONE);
    rt.click("composer-input");
    rt
}

#[test]
fn new_message_runs_refuses_and_sends_but_never_posts_a_command() {
    let sent = |c: &Command| matches!(c, Command::OpenDmAndSendDoc { .. });
    for line in ["/me waves", "/nonsense", "/archive "] {
        let mut rt = new_message();
        enter(&mut rt, line);
        wait(&mut rt, line, |s| s.view_state().toast.is_some());
        assert_eq!(rt.state.new_message_text(), Some(line));
        assert_eq!(support::count(&rt, sent), 0, "{line}");
    }

    let mut rt = new_message();
    enter(&mut rt, "/status ");
    settle(&mut rt);
    assert_eq!(rt.state.new_message_text(), Some(""));
    let run = |c: &Command| matches!(c, Command::RunPaneSlash(..));
    assert_eq!(support::count(&rt, run), 1);
    assert_eq!(support::count(&rt, sent), 0);

    let mut rt = new_message();
    enter(&mut rt, "/shrug ");
    assert_eq!(support::count(&rt, sent), 1);
    assert!(
        !rt.state
            .view_state()
            .pending_files
            .contains_key(NEW_MESSAGE_KEY)
    );
}

#[test]
fn msg_from_new_message_leaves_the_pane() {
    let mut rt = new_message();
    enter(&mut rt, "/msg @grace hello from the pane");
    frames_until(&mut rt, "the message", |rt| {
        says(&rt.state, "hello from the pane") && rt.state.new_message_text().is_none()
    });
}
