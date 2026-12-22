//! A workspace changing under an open search menu (a notification, a sign-out): the focus stays
//! with the field the target workspace has marked focused. Headless, on demo data.

mod support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, Status};
use std::sync::Arc;
use support::{focused_key, has_key, launch, press, settle, type_text, wait};

const CMD_SHIFT: Mods = Mods {
    cmd: true,
    shift: true,
    ..Mods::NONE
};
const THREAD: &str = "thread-composer-input";

fn cmd(rt: &mut Runtime<State>, key: char) {
    press(rt, Key::Command(key), Mods::CMD);
    settle(rt);
}

/// Two demo workspaces, the second one shown with its channel.
fn in_second() -> Runtime<State> {
    let mut state = State::demo(None, false, chrono_tz::Tz::UTC, None);
    state.record_commands();
    let mut rt = launch(state, true);
    press(&mut rt, Key::Command('2'), Mods::CMD);
    wait(&mut rt, "its channel", |s| {
        s.view_state().selected.as_deref() == Some("CNWLGEN")
    });
    rt
}

/// Opens the channel's thread; returns its root ts.
fn open_thread(rt: &mut Runtime<State>) -> String {
    wait(rt, "messages", |s| !s.view_state().messages.is_empty());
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
    wait(rt, "the thread", |s| s.view_state().thread.is_some());
    assert_eq!(focused_key(rt).as_deref(), Some(THREAD));
    root
}

/// Back in the first workspace with the search menu open and typed in.
fn menu_in_first(rt: &mut Runtime<State>) {
    cmd(rt, '1');
    cmd(rt, 'k');
    type_text(rt, "engi");
    assert!(has_key(rt, "search-menu"));
}

fn notify(rt: &mut Runtime<State>, thread: Option<&str>) {
    rt.state
        .notification_clicked_in("TDEMO2", "CNWLGEN", thread);
    // The app draws before the core publishes.
    rt.invalidate();
    rt.frame(1.0 / 60.0);
    wait(rt, "the second workspace", |s| {
        s.view_state().selected.as_deref() == Some("CNWLGEN")
    });
}

/// Signs out of the first workspace with the menu opened while the core works on it.
fn sign_out_under_menu(rt: &mut Runtime<State>) {
    rt.click("workspace-tile-TDEMO");
    settle(rt);
    rt.click("workspace-menu-signout");
    settle(rt);
    rt.click("sign-out-confirm-signout");
    settle(rt);
    press(rt, Key::Command('k'), Mods::CMD);
    type_text(rt, "engi");
    assert!(has_key(rt, "search-menu"));
    wait(rt, "the first workspace gone", |s| {
        s.workspace_teams().0 == ["TDEMO2"]
    });
}

/// Types a reply and Enter: the thread each sent message went to.
fn reply(rt: &mut Runtime<State>) -> Vec<Option<String>> {
    type_text(rt, "on it");
    press(rt, Key::Enter, Mods::NONE);
    rt.state
        .sent_commands()
        .iter()
        .filter_map(|c| match c {
            Command::SendDoc { thread, .. } => Some(thread.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_notification_leaves_the_focus_with_the_thread_reply() {
    // For the thread itself, and for the channel it belongs to.
    for to_thread in [true, false] {
        let mut rt = in_second();
        let root = open_thread(&mut rt);
        menu_in_first(&mut rt);
        notify(&mut rt, to_thread.then_some(root.as_str()));
        assert!(!has_key(&rt, "search-menu"), "{to_thread}");
        assert_eq!(focused_key(&rt).as_deref(), Some(THREAD), "{to_thread}");
        assert_eq!(reply(&mut rt), [Some(root)], "{to_thread}");
    }
}

#[test]
fn a_sign_out_leaves_the_focus_with_the_thread_reply() {
    let mut rt = in_second();
    let root = open_thread(&mut rt);
    cmd(&mut rt, '1');
    sign_out_under_menu(&mut rt);
    assert!(!has_key(&rt, "search-menu"));
    assert_eq!(focused_key(&rt).as_deref(), Some(THREAD));
    assert_eq!(reply(&mut rt), [Some(root)]);
}

/// Edits a message of your own in place: the focus moves to the edit field.
fn edit_own(rt: &mut Runtime<State>) {
    send_own(rt);
    press(rt, Key::Up, Mods::CMD);
    settle(rt);
    assert_eq!(focused_key(rt).as_deref(), Some("edit-input"));
}

/// Sends a message from the channel composer and waits for its row; returns its ts.
fn send_own(rt: &mut Runtime<State>) -> String {
    wait(rt, "messages", |s| !s.view_state().messages.is_empty());
    type_text(rt, "mine");
    press(rt, Key::Enter, Mods::NONE);
    wait(rt, "it", |s| {
        s.view_state().messages.last().is_some_and(|m| m.is_own)
    });
    rt.state.view_state().messages.last().unwrap().ts.clone()
}

#[test]
fn a_notification_leaves_the_focus_with_an_inline_edit() {
    let mut rt = in_second();
    edit_own(&mut rt);
    menu_in_first(&mut rt);
    notify(&mut rt, None);
    assert_eq!(focused_key(&rt).as_deref(), Some("edit-input"));
}

#[test]
fn a_sign_out_leaves_the_focus_with_an_inline_edit_or_new_message() {
    for key in ["edit-input", "new-message-to"] {
        let mut rt = in_second();
        if key == "edit-input" {
            edit_own(&mut rt);
        } else {
            cmd(&mut rt, 'n');
            assert_eq!(focused_key(&rt).as_deref(), Some(key));
        }
        cmd(&mut rt, '1');
        sign_out_under_menu(&mut rt);
        assert_eq!(focused_key(&rt).as_deref(), Some(key));
    }
}

#[test]
fn a_notification_leaves_the_focus_with_a_dialog() {
    // One with a text field and one with only buttons.
    for dialog in ["status", "delete"] {
        let mut rt = in_second();
        if dialog == "status" {
            press(&mut rt, Key::Command('y'), CMD_SHIFT);
        } else {
            let ts = send_own(&mut rt);
            support::hover(&mut rt, &ts);
            rt.click(&format!("more-{ts}"));
            rt.click("menu-delete");
        }
        settle(&mut rt);
        let inside = focused_key(&rt);
        assert_ne!(inside.as_deref(), Some("composer-input"), "{dialog}");
        cmd(&mut rt, '1');
        cmd(&mut rt, 'k');
        type_text(&mut rt, "engi");
        notify(&mut rt, None);
        assert!(!has_key(&rt, "search-menu"), "{dialog}");
        assert_eq!(focused_key(&rt), inside, "{dialog}");
    }
}

#[test]
fn a_notification_focuses_the_channel_composer_when_nothing_else_is_marked() {
    // Its composer marked, then left by a click on nothing.
    for left in [false, true] {
        let mut rt = in_second();
        if left {
            rt.click("title-drag");
            settle(&mut rt);
            assert_eq!(focused_key(&rt), None);
        }
        menu_in_first(&mut rt);
        notify(&mut rt, None);
        assert_eq!(
            focused_key(&rt).as_deref(),
            Some("composer-input"),
            "{left}"
        );
    }
}

#[test]
fn a_recovered_session_forgets_the_menu_it_lost() {
    // The sign-out after it, with no menu open, moves the focus as it would have without.
    let focus_after = |expired: bool| {
        let mut rt = in_second();
        rt.click("title-drag");
        cmd(&mut rt, '1');
        if expired {
            cmd(&mut rt, 'k');
            let ready = Arc::new(rt.state.view_state().clone());
            let mut out = rt.state.view_state().clone();
            out.status = Status::SignedOut { by_user: false };
            rt.state.publish_view(Arc::new(out));
            rt.invalidate();
            settle(&mut rt);
            rt.state.publish_view(ready);
            rt.invalidate();
            settle(&mut rt);
        }
        assert!(!has_key(&rt, "search-menu"));
        rt.click("workspace-tile-TDEMO");
        settle(&mut rt);
        rt.click("workspace-menu-signout");
        settle(&mut rt);
        rt.click("sign-out-confirm-signout");
        wait(&mut rt, "the first workspace gone", |s| {
            s.workspace_teams().0 == ["TDEMO2"]
        });
        focused_key(&rt)
    };
    assert_eq!(focus_after(true), focus_after(false));
}
