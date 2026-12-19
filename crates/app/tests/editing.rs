//! Hover toolbar, inline edit and delete. Headless, on demo data with two rows made to look like
//! yours (the last) and someone else's (the one before).

use rune::{Env, Key, KeyEvent, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{Command, DemoWorkspace, Source};
use std::sync::Arc;

const OWN_TEXT: &str = "my words & more";

struct Rows {
    own: String,
    other: String,
}

fn demo_runtime() -> (Runtime<State>, Rows) {
    let mut state = State::new(
        None,
        Some(Source::Demo {
            live: false,
            workspace: DemoWorkspace::Main,
        }),
        chrono_tz::Tz::UTC,
    );
    state.record_commands();
    let mut rows = None;
    state.edit_view(|v| {
        let n = v.messages.len();
        let own = Arc::make_mut(&mut v.messages[n - 1]);
        own.is_own = true;
        own.edit_text = Some(OWN_TEXT.into());
        let own = own.ts.clone();
        let other = Arc::make_mut(&mut v.messages[n - 2]);
        other.is_own = false;
        other.edit_text = None;
        v.last_own_ts = Some(own.clone());
        rows = Some(Rows {
            own,
            other: other.ts.clone(),
        });
    });
    let mut rt = Runtime::new(state, ui::view, (1200.0, 800.0), Env::new(true, 1.0));
    // What Rune's host does: the app's `on_key` sees every key nothing focused handled.
    rt.on_key = Some(ui::on_key);
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    (rt, rows.unwrap())
}

fn key(rt: &mut Runtime<State>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    rt.frame(1.0 / 60.0);
}

fn type_text(rt: &mut Runtime<State>, s: &str) {
    key(rt, Key::Text(s.into()), Mods::NONE);
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..30 {
        rt.frame(0.05);
    }
}

fn info(rt: &Runtime<State>, k: &str) -> Option<rune::ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(k) && !e.exiting)
}

fn has_key(rt: &Runtime<State>, k: &str) -> bool {
    info(rt, k).is_some()
}

fn has_text(rt: &Runtime<State>, t: &str) -> bool {
    rt.elements()
        .into_iter()
        .any(|e| e.text.as_deref() == Some(t) && !e.exiting)
}

fn focused_key(rt: &Runtime<State>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused)
        .and_then(|e| e.key)
}

fn hover(rt: &mut Runtime<State>, k: &str) {
    let r = info(rt, k).unwrap_or_else(|| panic!("{k} not shown")).rect;
    rt.pointer_move(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.frame(1.0 / 60.0);
}

fn channel(rt: &Runtime<State>) -> String {
    rt.state.view_state().selected.clone().unwrap()
}

#[test]
fn cmd_up_in_empty_composer_edits_last_own_message() {
    let (mut rt, rows) = demo_runtime();
    // With text in the composer, the arrows are the caret's.
    type_text(&mut rt, "draft");
    key(&mut rt, Key::Up, Mods::NONE);
    assert_eq!(rt.state.editing(), None);
    assert_eq!(rt.state.focused_message(), None);
    key(&mut rt, Key::Up, Mods::CMD);
    assert_eq!(rt.state.editing(), None);
    key(&mut rt, Key::End, Mods::NONE);
    for _ in 0..5 {
        key(&mut rt, Key::Backspace, Mods::NONE);
    }
    assert_eq!(rt.state.composer_text(), "");

    key(&mut rt, Key::Up, Mods::CMD);
    settle(&mut rt);
    assert_eq!(rt.state.editing(), Some(rows.own.as_str()));
    assert_eq!(rt.state.edit_field_text(), Some(OWN_TEXT));
    assert_eq!(focused_key(&rt).as_deref(), Some("edit-input"));
    assert!(has_key(&rt, "edit-save") && has_key(&rt, "edit-cancel"));
    assert!(rt.state.sent_commands().is_empty());
}

#[test]
fn up_in_empty_composer_focuses_newest_message() {
    let (mut rt, rows) = demo_runtime();
    // Text in the composer: Up is the caret's.
    type_text(&mut rt, "x");
    key(&mut rt, Key::Up, Mods::NONE);
    assert_eq!(rt.state.focused_message(), None);
    key(&mut rt, Key::End, Mods::NONE);
    key(&mut rt, Key::Backspace, Mods::NONE);

    key(&mut rt, Key::Up, Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.focused_message(), Some(rows.own.as_str()));
    assert_eq!(rt.state.editing(), None);
    assert_ne!(focused_key(&rt).as_deref(), Some("composer-input"));
    // Up and Down move between messages.
    key(&mut rt, Key::Up, Mods::NONE);
    assert_eq!(rt.state.focused_message(), Some(rows.other.as_str()));
    key(&mut rt, Key::Down, Mods::NONE);
    assert_eq!(rt.state.focused_message(), Some(rows.own.as_str()));
    // Esc returns to the composer.
    key(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.focused_message(), None);
    assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"));
    assert!(rt.state.sent_commands().is_empty());
}

#[test]
fn down_past_newest_returns_to_composer() {
    let (mut rt, rows) = demo_runtime();
    key(&mut rt, Key::Up, Mods::NONE);
    assert_eq!(rt.state.focused_message(), Some(rows.own.as_str()));
    key(&mut rt, Key::Down, Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.focused_message(), None);
    assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"));
    // Typing goes to the composer again.
    type_text(&mut rt, "hi");
    assert_eq!(rt.state.composer_text(), "hi");
}

#[test]
fn focused_message_keys_run_actions() {
    // E edits your own message.
    let (mut rt, rows) = demo_runtime();
    key(&mut rt, Key::Up, Mods::NONE);
    key(&mut rt, Key::Text("e".into()), Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.editing(), Some(rows.own.as_str()));
    assert_eq!(rt.state.focused_message(), None);

    // Delete and Backspace ask to delete it.
    for k in [Key::Delete, Key::Backspace] {
        let (mut rt, rows) = demo_runtime();
        key(&mut rt, Key::Up, Mods::NONE);
        key(&mut rt, k, Mods::NONE);
        settle(&mut rt);
        assert!(has_key(&rt, "delete-confirm"));
        rt.click("delete-confirm-delete");
        assert_eq!(
            rt.state.sent_commands(),
            [Command::Delete {
                channel: channel(&rt),
                ts: rows.own.clone(),
            }]
        );
    }

    // R opens the emoji picker for it.
    let (mut rt, rows) = demo_runtime();
    key(&mut rt, Key::Up, Mods::NONE);
    key(&mut rt, Key::Text("r".into()), Mods::NONE);
    settle(&mut rt);
    assert!(rt.state.overlay_open());
    assert!(has_key(&rt, "emoji-search"));
    assert_eq!(rt.state.picker_message(), Some(rows.own.as_str()));

    // T opens its thread.
    let (mut rt, rows) = demo_runtime();
    key(&mut rt, Key::Up, Mods::NONE);
    key(&mut rt, Key::Text("t".into()), Mods::NONE);
    assert_eq!(
        rt.state.sent_commands(),
        [Command::OpenThread {
            channel: channel(&rt),
            ts: rows.own.clone(),
        }]
    );

    // Someone else's message: E and Delete do nothing; R and T still work.
    let (mut rt, rows) = demo_runtime();
    key(&mut rt, Key::Up, Mods::NONE);
    key(&mut rt, Key::Up, Mods::NONE);
    assert_eq!(rt.state.focused_message(), Some(rows.other.as_str()));
    key(&mut rt, Key::Text("e".into()), Mods::NONE);
    key(&mut rt, Key::Delete, Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.editing(), None);
    assert!(!has_key(&rt, "delete-confirm"));
    assert_eq!(rt.state.focused_message(), Some(rows.other.as_str()));
    assert!(rt.state.sent_commands().is_empty());
}

#[test]
fn focus_cleared_when_message_deleted() {
    let (mut rt, rows) = demo_runtime();
    key(&mut rt, Key::Up, Mods::NONE);
    assert_eq!(rt.state.focused_message(), Some(rows.own.as_str()));
    // Someone deletes it: the view loses the row.
    let mut v = rt.state.view_state().clone();
    v.messages.retain(|m| m.ts != rows.own);
    v.last_own_ts = None;
    rt.state.publish_view(std::sync::Arc::new(v));
    rt.invalidate();
    settle(&mut rt);
    assert_eq!(rt.state.focused_message(), None);
    assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"));
    type_text(&mut rt, "hi");
    assert_eq!(rt.state.composer_text(), "hi");
}

#[test]
fn focus_dropped_on_conversation_change() {
    let (mut rt, rows) = demo_runtime();
    key(&mut rt, Key::Up, Mods::NONE);
    assert_eq!(rt.state.focused_message(), Some(rows.own.as_str()));
    let open = channel(&rt);
    let other = ["CDEMOGEN", "CDEMOENG"]
        .into_iter()
        .find(|id| *id != open)
        .unwrap();
    rt.click(other);
    for _ in 0..500 {
        if rt.state.view_state().selected.as_deref() == Some(other) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
        rt.state.refresh();
    }
    rt.invalidate();
    settle(&mut rt);
    assert_eq!(rt.state.view_state().selected.as_deref(), Some(other));
    assert_eq!(rt.state.focused_message(), None);
    assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"));
    // Back in the first conversation the old focus does not come back.
    rt.click(&open);
    for _ in 0..500 {
        if rt.state.view_state().selected.as_deref() == Some(open.as_str()) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
        rt.state.refresh();
    }
    rt.invalidate();
    settle(&mut rt);
    assert_eq!(
        rt.state.view_state().selected.as_deref(),
        Some(open.as_str())
    );
    assert_eq!(rt.state.focused_message(), None);
}

#[test]
fn inline_edit_enter_saves_and_esc_cancels() {
    let (mut rt, rows) = demo_runtime();
    key(&mut rt, Key::Up, Mods::CMD);
    settle(&mut rt);

    // Shift+Enter is a new line, not a save.
    key(&mut rt, Key::Enter, Mods::SHIFT);
    type_text(&mut rt, "two");
    assert_eq!(rt.state.edit_field_text(), Some("my words & more\ntwo"));
    assert!(rt.state.sent_commands().is_empty());

    // Enter saves the text as typed (Core escapes it) and closes the field.
    key(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(
        rt.state.sent_commands(),
        [Command::Edit {
            channel: channel(&rt),
            ts: rows.own.clone(),
            text: "my words & more\ntwo".into(),
        }]
    );
    assert_eq!(rt.state.editing(), None);
    settle(&mut rt);
    assert!(!has_key(&rt, "edit-input"));

    // Esc cancels without a command.
    key(&mut rt, Key::Up, Mods::CMD);
    settle(&mut rt);
    type_text(&mut rt, "lost");
    key(&mut rt, Key::Escape, Mods::NONE);
    assert_eq!(rt.state.editing(), None);
    assert_eq!(rt.state.sent_commands().len(), 1);

    // Cancel and Save buttons.
    key(&mut rt, Key::Up, Mods::CMD);
    settle(&mut rt);
    rt.click("edit-cancel");
    assert_eq!(rt.state.editing(), None);
    key(&mut rt, Key::Up, Mods::CMD);
    settle(&mut rt);
    type_text(&mut rt, "!");
    rt.click("edit-save");
    assert_eq!(rt.state.editing(), None);
    assert_eq!(rt.state.sent_commands().len(), 2);

    // Saving what it already said sends nothing.
    key(&mut rt, Key::Up, Mods::CMD);
    settle(&mut rt);
    key(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(rt.state.editing(), None);
    assert_eq!(rt.state.sent_commands().len(), 2);
}

#[test]
fn empty_edit_asks_to_delete() {
    let (mut rt, rows) = demo_runtime();
    key(&mut rt, Key::Up, Mods::CMD);
    settle(&mut rt);
    for _ in 0..OWN_TEXT.len() {
        key(&mut rt, Key::Backspace, Mods::NONE);
    }
    assert_eq!(rt.state.edit_field_text(), Some(""));

    key(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    assert!(rt.state.sent_commands().is_empty(), "nothing is sent yet");
    assert!(has_key(&rt, "delete-confirm"));
    assert!(rt.state.overlay_open());

    // Esc closes the modal and leaves the field being edited.
    key(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, "delete-confirm"));
    assert!(!rt.state.overlay_open());
    assert_eq!(rt.state.editing(), Some(rows.own.as_str()));
    assert!(rt.state.sent_commands().is_empty());

    // Save again, and confirm.
    rt.click("edit-save");
    settle(&mut rt);
    assert!(has_key(&rt, "delete-confirm"));
    rt.click("delete-confirm-delete");
    assert_eq!(
        rt.state.sent_commands(),
        [Command::Delete {
            channel: channel(&rt),
            ts: rows.own.clone(),
        }]
    );
    assert_eq!(rt.state.editing(), None);
    assert!(!rt.state.overlay_open());
}

#[test]
fn delete_asks_to_confirm() {
    let (mut rt, rows) = demo_runtime();
    hover(&mut rt, &rows.own);
    rt.click(&format!("more-{}", rows.own));
    settle(&mut rt);
    assert!(has_key(&rt, "message-menu"));
    assert!(rt.state.overlay_open());

    rt.click("menu-delete");
    settle(&mut rt);
    assert!(!has_key(&rt, "message-menu"));
    assert!(has_key(&rt, "delete-confirm"));
    assert!(has_text(&rt, "Delete message"));
    assert!(has_text(
        &rt,
        "Are you sure you want to delete this message? This cannot be undone."
    ));
    assert!(rt.state.sent_commands().is_empty(), "asks first");
    assert_eq!(
        focused_key(&rt).as_deref(),
        Some("delete-confirm-delete"),
        "Delete has focus, so Enter confirms"
    );

    // Esc and Cancel back out.
    key(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, "delete-confirm"));
    assert!(!rt.state.overlay_open());
    hover(&mut rt, &rows.own);
    rt.click(&format!("more-{}", rows.own));
    rt.click("menu-delete");
    settle(&mut rt);
    rt.click("delete-confirm-cancel");
    settle(&mut rt);
    assert!(!has_key(&rt, "delete-confirm"));
    assert!(rt.state.sent_commands().is_empty());

    // Enter on the focused Delete button confirms.
    hover(&mut rt, &rows.own);
    rt.click(&format!("more-{}", rows.own));
    rt.click("menu-delete");
    settle(&mut rt);
    key(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(
        rt.state.sent_commands(),
        [Command::Delete {
            channel: channel(&rt),
            ts: rows.own.clone(),
        }]
    );
}

#[test]
fn edit_and_delete_only_on_own_messages() {
    let (mut rt, rows) = demo_runtime();
    // Someone else's row has Reply and Add reaction, but no More menu.
    assert!(has_key(&rt, &format!("reply-{}", rows.other)));
    assert!(has_key(&rt, &format!("react-{}", rows.other)));
    assert!(!has_key(&rt, &format!("more-{}", rows.other)));
    assert!(has_key(&rt, &format!("more-{}", rows.own)));

    // Edit message from the menu starts the inline edit.
    hover(&mut rt, &rows.own);
    rt.click(&format!("more-{}", rows.own));
    settle(&mut rt);
    assert!(has_key(&rt, "menu-edit") && has_key(&rt, "menu-delete"));
    rt.click("menu-edit");
    settle(&mut rt);
    assert_eq!(rt.state.editing(), Some(rows.own.as_str()));
    assert!(!has_key(&rt, "message-menu"));
    assert!(!rt.state.overlay_open());
}

#[test]
fn reply_in_thread_sends_open_thread() {
    let (mut rt, rows) = demo_runtime();
    hover(&mut rt, &rows.other);
    rt.click(&format!("reply-{}", rows.other));
    assert_eq!(
        rt.state.sent_commands(),
        [Command::OpenThread {
            channel: channel(&rt),
            ts: rows.other.clone(),
        }]
    );
    let react = info(&rt, &format!("react-{}", rows.other)).unwrap();
    assert!(!react.disabled);
}

#[test]
fn toolbar_shows_on_hover_and_fades_out() {
    let (mut rt, rows) = demo_runtime();
    let toolbar = format!("actions-{}", rows.other);
    settle(&mut rt);
    assert!(
        info(&rt, &toolbar).unwrap().opacity < 0.01,
        "hidden at rest"
    );

    hover(&mut rt, &rows.other);
    rt.frame(1.0 / 60.0);
    assert!(
        info(&rt, &toolbar).unwrap().opacity > 0.9,
        "appears at once: {}",
        info(&rt, &toolbar).unwrap().opacity
    );

    // Leaving fades out, not at once.
    rt.pointer_move(5.0, 5.0);
    rt.frame(0.05);
    let mid = info(&rt, &toolbar).unwrap().opacity;
    assert!(mid > 0.05 && mid < 0.95, "fading out: {mid}");
    settle(&mut rt);
    assert!(info(&rt, &toolbar).unwrap().opacity < 0.01);
}

#[test]
fn edit_and_menu_close_when_message_is_deleted() {
    let (mut rt, rows) = demo_runtime();
    // The menu of your message, then the message goes (a realtime delete).
    hover(&mut rt, &rows.own);
    rt.click(&format!("more-{}", rows.own));
    settle(&mut rt);
    assert!(rt.state.overlay_open());
    let without = |rt: &Runtime<State>| {
        let mut v = rt.state.view_state().clone();
        v.messages.retain(|m| m.ts != rows.own);
        v.last_own_ts = None;
        Arc::new(v)
    };
    let next = without(&rt);
    rt.state.publish_view(next);
    assert!(!rt.state.overlay_open(), "the menu closed with its message");

    // The same for a message being edited.
    let (mut rt, rows) = demo_runtime();
    key(&mut rt, Key::Up, Mods::CMD);
    settle(&mut rt);
    assert_eq!(rt.state.editing(), Some(rows.own.as_str()));
    let mut v = rt.state.view_state().clone();
    v.messages.retain(|m| m.ts != rows.own);
    rt.state.publish_view(Arc::new(v));
    assert_eq!(rt.state.editing(), None);
}
