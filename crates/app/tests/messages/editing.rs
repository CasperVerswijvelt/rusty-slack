//! Hover toolbar, inline edit and delete. Headless, on demo data with two rows made to look like
//! yours (the last) and someone else's (the one before).

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, Doc};
use std::sync::Arc;
use support::{
    channel, demo_state, focused_key, has_key, has_text, hover, info, launch, press, settle,
    type_text, wait,
};

const OWN_TEXT: &str = "my words & more";

struct Rows {
    own: String,
    other: String,
}

fn demo_runtime() -> (Runtime<State>, Rows) {
    let mut state = demo_state();
    let mut rows = None;
    state.edit_view(|v| {
        let n = v.messages.len();
        let own = Arc::make_mut(&mut v.messages[n - 1]);
        own.is_own = true;
        own.edit_text = Some(OWN_TEXT.into());
        own.edit_doc = Some(Doc::from_mrkdwn(OWN_TEXT));
        let own = own.ts.clone();
        let other = Arc::make_mut(&mut v.open.messages[n - 2]);
        other.is_own = false;
        other.edit_text = None;
        other.edit_doc = None;
        v.open.last_own_ts = Some(own.clone());
        rows = Some(Rows {
            own,
            other: other.ts.clone(),
        });
    });
    let rt = launch(state, true);
    (rt, rows.unwrap())
}

/// The modifiers the host reports for its primary key: Cmd is `cmd` and `logo` on macOS, Ctrl is
/// `cmd` and `ctrl` elsewhere.
fn host_primary() -> Mods {
    Mods {
        logo: cfg!(target_os = "macos"),
        ctrl: cfg!(not(target_os = "macos")),
        ..Mods::CMD
    }
}

#[test]
fn the_hosts_primary_up_edits_last_own_message() {
    let (mut rt, rows) = demo_runtime();
    press(&mut rt, Key::Up, host_primary());
    settle(&mut rt);
    assert_eq!(rt.state.editing(), Some(rows.own.as_str()));
}

#[test]
fn up_in_empty_composer_edits_last_own_message() {
    let (mut rt, rows) = demo_runtime();
    // With text in the composer, the arrows are the caret's.
    type_text(&mut rt, "draft");
    press(&mut rt, Key::Up, Mods::NONE);
    assert_eq!(rt.state.editing(), None);
    assert_eq!(rt.state.focused_message(), None);
    press(&mut rt, Key::Up, Mods::CMD);
    assert_eq!(rt.state.editing(), None);
    press(&mut rt, Key::End, Mods::NONE);
    for _ in 0..5 {
        press(&mut rt, Key::Backspace, Mods::NONE);
    }
    assert_eq!(rt.state.composer_text(), "");

    press(&mut rt, Key::Up, Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.editing(), Some(rows.own.as_str()));
    assert_eq!(rt.state.edit_field_text(), Some(OWN_TEXT));
    assert_eq!(focused_key(&rt).as_deref(), Some("edit-input"));
    assert!(has_key(&rt, "edit-save") && has_key(&rt, "edit-cancel"));
    assert!(rt.state.sent_commands().is_empty());
}

#[test]
fn up_with_nothing_to_edit_does_nothing() {
    let (mut rt, _) = demo_runtime();
    rt.state.edit_view(|v| v.last_own_ts = None);
    rt.invalidate();
    settle(&mut rt);
    for mods in [Mods::NONE, Mods::CMD] {
        press(&mut rt, Key::Up, mods);
        assert_eq!(rt.state.editing(), None);
        assert_eq!(rt.state.focused_message(), None);
    }
    assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"));
}

#[test]
fn shift_up_in_empty_composer_focuses_newest_message() {
    let (mut rt, rows) = demo_runtime();
    // Text in the composer: Up is the caret's.
    type_text(&mut rt, "x");
    press(&mut rt, Key::Up, Mods::NONE);
    assert_eq!(rt.state.focused_message(), None);
    press(&mut rt, Key::End, Mods::NONE);
    press(&mut rt, Key::Backspace, Mods::NONE);

    press(&mut rt, Key::Up, Mods::SHIFT);
    settle(&mut rt);
    assert_eq!(rt.state.focused_message(), Some(rows.own.as_str()));
    assert_eq!(rt.state.editing(), None);
    assert_ne!(focused_key(&rt).as_deref(), Some("composer-input"));
    // Up and Down move between messages.
    press(&mut rt, Key::Up, Mods::NONE);
    assert_eq!(rt.state.focused_message(), Some(rows.other.as_str()));
    press(&mut rt, Key::Down, Mods::NONE);
    assert_eq!(rt.state.focused_message(), Some(rows.own.as_str()));
    // Esc returns to the composer.
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.focused_message(), None);
    assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"));
    assert!(rt.state.sent_commands().is_empty());
}

/// E on your own message that cannot be edited here (Block Kit) leaves it focused.
#[test]
fn e_on_an_uneditable_own_message_keeps_the_focus() {
    let (mut rt, rows) = demo_runtime();
    rt.state.edit_view(|v| {
        let n = v.messages.len();
        let own = Arc::make_mut(&mut v.messages[n - 1]);
        own.edit_text = None;
        own.edit_doc = None;
    });
    rt.invalidate();
    press(&mut rt, Key::Up, Mods::SHIFT);
    assert_eq!(rt.state.focused_message(), Some(rows.own.as_str()));
    press(&mut rt, Key::Text("e".into()), Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.editing(), None);
    assert_eq!(rt.state.focused_message(), Some(rows.own.as_str()));
}

#[test]
fn down_past_newest_returns_to_composer() {
    let (mut rt, rows) = demo_runtime();
    press(&mut rt, Key::Up, Mods::SHIFT);
    assert_eq!(rt.state.focused_message(), Some(rows.own.as_str()));
    press(&mut rt, Key::Down, Mods::NONE);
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
    press(&mut rt, Key::Up, Mods::SHIFT);
    press(&mut rt, Key::Text("e".into()), Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.editing(), Some(rows.own.as_str()));
    assert_eq!(rt.state.focused_message(), None);

    // Delete and Backspace ask to delete it.
    for k in [Key::Delete, Key::Backspace] {
        let (mut rt, rows) = demo_runtime();
        press(&mut rt, Key::Up, Mods::SHIFT);
        press(&mut rt, k, Mods::NONE);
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
    press(&mut rt, Key::Up, Mods::SHIFT);
    press(&mut rt, Key::Text("r".into()), Mods::NONE);
    settle(&mut rt);
    assert!(rt.state.overlay_open());
    assert!(has_key(&rt, "emoji-search"));
    assert_eq!(rt.state.picker_message(), Some(rows.own.as_str()));

    // T opens its thread.
    let (mut rt, rows) = demo_runtime();
    press(&mut rt, Key::Up, Mods::SHIFT);
    press(&mut rt, Key::Text("t".into()), Mods::NONE);
    assert_eq!(
        rt.state.sent_commands(),
        [Command::OpenThread {
            channel: channel(&rt),
            ts: rows.own.clone(),
        }]
    );

    // Someone else's message: E and Delete do nothing; R and T still work.
    let (mut rt, rows) = demo_runtime();
    press(&mut rt, Key::Up, Mods::SHIFT);
    press(&mut rt, Key::Up, Mods::NONE);
    assert_eq!(rt.state.focused_message(), Some(rows.other.as_str()));
    press(&mut rt, Key::Text("e".into()), Mods::NONE);
    press(&mut rt, Key::Delete, Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.editing(), None);
    assert!(!has_key(&rt, "delete-confirm"));
    assert_eq!(rt.state.focused_message(), Some(rows.other.as_str()));
    assert!(rt.state.sent_commands().is_empty());
}

#[test]
fn focus_cleared_when_message_deleted() {
    let (mut rt, rows) = demo_runtime();
    press(&mut rt, Key::Up, Mods::SHIFT);
    assert_eq!(rt.state.focused_message(), Some(rows.own.as_str()));
    // Someone deletes it: the view loses the row.
    let mut v = rt.state.view_state().clone();
    v.messages.retain(|m| m.ts != rows.own);
    v.last_own_ts = None;
    rt.state.publish_view(std::sync::Arc::new(v));
    rt.invalidate();
    settle(&mut rt);
    assert_eq!(rt.state.focused_message(), None);
    assert!(info(&rt, "emoji-search").is_none());
    assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"));
    type_text(&mut rt, "hi");
    assert_eq!(rt.state.composer_text(), "hi");
}

#[test]
fn focus_dropped_on_conversation_change() {
    let (mut rt, rows) = demo_runtime();
    press(&mut rt, Key::Up, Mods::SHIFT);
    assert_eq!(rt.state.focused_message(), Some(rows.own.as_str()));
    let open = channel(&rt);
    let other = ["CDEMOGEN", "CDEMOENG"]
        .into_iter()
        .find(|id| *id != open)
        .unwrap();
    rt.click(other);
    wait(&mut rt, "the other channel", |s| {
        s.view_state().selected.as_deref() == Some(other)
    });
    assert_eq!(rt.state.view_state().selected.as_deref(), Some(other));
    assert_eq!(rt.state.focused_message(), None);
    assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"));
    // Back in the first conversation the old focus does not come back.
    rt.click(&open);
    wait(&mut rt, "the first channel", |s| {
        s.view_state().selected.as_deref() == Some(open.as_str())
    });
    assert_eq!(
        rt.state.view_state().selected.as_deref(),
        Some(open.as_str())
    );
    // Reopening focuses the composer, which hides a message focus: blur it first.
    press(&mut rt, Key::Tab, Mods::NONE);
    assert_ne!(focused_key(&rt).as_deref(), Some("composer-input"));
    assert_eq!(rt.state.focused_message(), None);
}

#[test]
fn inline_edit_enter_saves_and_esc_cancels() {
    let (mut rt, rows) = demo_runtime();
    press(&mut rt, Key::Up, Mods::CMD);
    settle(&mut rt);

    // Shift+Enter is a new line, not a save.
    press(&mut rt, Key::Enter, Mods::SHIFT);
    type_text(&mut rt, "two");
    assert_eq!(rt.state.edit_field_text(), Some("my words & more\ntwo"));
    assert!(rt.state.sent_commands().is_empty());

    // Enter saves the text as typed (Core escapes it) and closes the field.
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(
        rt.state.sent_commands(),
        [Command::EditDoc {
            conversation: channel(&rt),
            ts: rows.own.clone(),
            doc: Doc::from_mrkdwn("my words & more\ntwo"),
        }]
    );
    assert_eq!(rt.state.editing(), None);
    settle(&mut rt);
    assert!(!has_key(&rt, "edit-input"));

    // Esc cancels without a command.
    press(&mut rt, Key::Up, Mods::CMD);
    settle(&mut rt);
    type_text(&mut rt, "lost");
    press(&mut rt, Key::Escape, Mods::NONE);
    assert_eq!(rt.state.editing(), None);
    assert_eq!(rt.state.sent_commands().len(), 1);

    // Cancel and Save buttons.
    press(&mut rt, Key::Up, Mods::CMD);
    settle(&mut rt);
    rt.click("edit-cancel");
    assert_eq!(rt.state.editing(), None);
    press(&mut rt, Key::Up, Mods::CMD);
    settle(&mut rt);
    type_text(&mut rt, "!");
    rt.click("edit-save");
    assert_eq!(rt.state.editing(), None);
    assert_eq!(rt.state.sent_commands().len(), 2);

    // Saving what it already said sends nothing.
    press(&mut rt, Key::Up, Mods::CMD);
    settle(&mut rt);
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(rt.state.editing(), None);
    assert_eq!(rt.state.sent_commands().len(), 2);
}

#[test]
fn empty_edit_asks_to_delete() {
    let (mut rt, rows) = demo_runtime();
    press(&mut rt, Key::Up, Mods::CMD);
    settle(&mut rt);
    for _ in 0..OWN_TEXT.len() {
        press(&mut rt, Key::Backspace, Mods::NONE);
    }
    assert_eq!(rt.state.edit_field_text(), Some(""));

    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    assert!(rt.state.sent_commands().is_empty(), "nothing is sent yet");
    assert!(has_key(&rt, "delete-confirm"));
    assert!(rt.state.overlay_open());

    // Esc closes the modal and leaves the field being edited.
    press(&mut rt, Key::Escape, Mods::NONE);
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
    press(&mut rt, Key::Escape, Mods::NONE);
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
    press(&mut rt, Key::Enter, Mods::NONE);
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
    // Someone else's row has Reply, Add reaction and More, but its menu has no Edit or Delete.
    hover(&mut rt, &rows.other);
    assert!(has_key(&rt, &format!("reply-{}", rows.other)));
    assert!(has_key(&rt, &format!("react-{}", rows.other)));
    assert!(has_key(&rt, &format!("more-{}", rows.other)));
    rt.click(&format!("more-{}", rows.other));
    settle(&mut rt);
    assert!(has_key(&rt, "menu-save") && has_key(&rt, "menu-remind"));
    assert!(!has_key(&rt, "menu-edit") && !has_key(&rt, "menu-delete"));
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);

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
    assert!(info(&rt, &toolbar).is_none(), "not built at rest");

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
    press(&mut rt, Key::Up, Mods::CMD);
    settle(&mut rt);
    assert_eq!(rt.state.editing(), Some(rows.own.as_str()));
    let mut v = rt.state.view_state().clone();
    v.messages.retain(|m| m.ts != rows.own);
    rt.state.publish_view(Arc::new(v));
    assert_eq!(rt.state.editing(), None);
}

/// The message goes while the edit box's emoji picker is open: the picker closes with the edit and
/// the composer has the focus, so typing is not swallowed.
#[test]
fn edit_picker_closes_with_a_message_deleted_elsewhere() {
    let (mut rt, rows) = demo_runtime();
    press(&mut rt, Key::Up, Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.editing(), Some(rows.own.as_str()));
    rt.click("edit-emoji");
    settle(&mut rt);
    assert!(has_key(&rt, "emoji-search"));
    let mut v = rt.state.view_state().clone();
    v.messages.retain(|m| m.ts != rows.own);
    v.last_own_ts = None;
    rt.state.publish_view(Arc::new(v));
    rt.invalidate();
    settle(&mut rt);
    assert_eq!(rt.state.editing(), None);
    assert!(!rt.state.overlay_open());
    assert!(rt.state.composer_focused());
    assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"));
    type_text(&mut rt, "hi");
    assert_eq!(rt.state.composer_text(), "hi");
}

/// The edited message goes while you type in the other pane: the focus and text stay there.
#[test]
fn deleted_edit_leaves_the_typing_in_the_thread() {
    let mut rt = support::demo_runtime_keys();
    rt.click("CDEMOGEN");
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOGEN")
    });
    settle(&mut rt);
    let root = rt
        .state
        .view_state()
        .messages
        .iter()
        .find(|m| m.reply_count > 0)
        .expect("a thread root")
        .ts
        .clone();
    rt.click(&format!("replies-{root}"));
    wait(&mut rt, "the thread", |s| s.view_state().thread.is_some());
    settle(&mut rt);
    // Your newest message, edited in the channel.
    let mut own = String::new();
    rt.state.edit_view(|v| {
        let m = Arc::make_mut(v.messages.last_mut().unwrap());
        m.is_own = true;
        m.edit_text = Some(OWN_TEXT.into());
        m.edit_doc = Some(Doc::from_mrkdwn(OWN_TEXT));
        own = m.ts.clone();
        v.last_own_ts = Some(own.clone());
    });
    rt.invalidate();
    settle(&mut rt);
    // The demo channel holds a draft: empty it, so Up edits.
    rt.click("composer-input");
    press(&mut rt, Key::Command('a'), Mods::CMD);
    press(&mut rt, Key::Backspace, Mods::NONE);
    press(&mut rt, Key::Up, Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.editing(), Some(own.as_str()));
    // Typing is in the thread reply while the edit stays open.
    rt.click("thread-composer-input");
    settle(&mut rt);
    type_text(&mut rt, "reply");
    assert_eq!(focused_key(&rt).as_deref(), Some("thread-composer-input"));

    let mut v = rt.state.view_state().clone();
    v.messages.retain(|m| m.ts != own);
    v.last_own_ts = None;
    rt.state.publish_view(Arc::new(v));
    assert_eq!(rt.state.editing(), None);
    assert!(
        !rt.state.composer_focused(),
        "the channel composer did not take the focus"
    );
    rt.invalidate();
    settle(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some("thread-composer-input"));
    type_text(&mut rt, "!");
    assert_eq!(
        rt.state.thread_composer_doc().to_mrkdwn(),
        "reply!",
        "the thread kept the typing"
    );
}

/// A conversation opened from outside the window (a notification click) leaves no stale composer
/// focus behind: Up from the emptied composer then focuses a message.
#[test]
fn up_after_notification_switch_focuses_a_message() {
    let mut rt = launch(demo_state(), true);
    settle(&mut rt);
    let open = channel(&rt);
    let other = ["CDEMOGEN", "CDEMOENG"]
        .into_iter()
        .find(|id| *id != open)
        .unwrap();
    rt.state.notification_clicked(other, None);
    wait(&mut rt, "other", |s| {
        s.view_state().selected.as_deref() == Some(other)
    });
    press(&mut rt, Key::End, Mods::NONE);
    while !rt.state.composer_text().is_empty() {
        press(&mut rt, Key::Backspace, Mods::NONE);
    }
    press(&mut rt, Key::Up, Mods::SHIFT);
    settle(&mut rt);
    assert!(
        rt.state.focused_message().is_some(),
        "Up focused no message"
    );
}
