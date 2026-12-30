//! A dialog or the search menu closed over an open message edit: the focus returns to the edit
//! box. Headless, on demo data.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::{self, State};
use support::{
    demo_runtime_keys, focused_key, has_key, info, press, settle, type_text, wait, wait_sent,
};

const CMD_SHIFT: Mods = Mods {
    cmd: true,
    shift: true,
    ..Mods::NONE
};
const EDIT: Option<&str> = Some("edit-input");

/// Sends a message and edits it in place: the focus is in the edit box.
fn editing() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    open_channel(&mut rt);
    edit_own(&mut rt);
    rt
}

fn edit_text(rt: &Runtime<State>) -> &str {
    rt.state.edit_field_text().unwrap_or_default()
}

fn open_channel(rt: &mut Runtime<State>) {
    rt.click("CDEMOGEN");
    wait(rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOGEN")
    });
    settle(rt);
}

/// The rows of the open thread, else of the channel.
fn rows(s: &State) -> &[std::sync::Arc<slack_core::MessageRow>] {
    let v = s.view_state();
    v.thread.as_ref().map_or(&v.messages, |t| &t.rows)
}

/// Sends a message from the focused composer and edits it.
fn edit_own(rt: &mut Runtime<State>) {
    wait(rt, "messages", |s| !s.view_state().messages.is_empty());
    type_text(rt, "mine");
    press(rt, Key::Enter, Mods::NONE);
    wait_sent(rt, "mine", rows);
    press(rt, Key::Up, Mods::CMD);
    settle(rt);
    assert_eq!(focused_key(rt).as_deref(), EDIT);
    assert!(edit_text(rt).ends_with("mine"));
}

fn open_thread(rt: &mut Runtime<State>) {
    open_channel(rt);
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
    settle(rt);
}

fn esc(rt: &mut Runtime<State>) {
    press(rt, Key::Escape, Mods::NONE);
    settle(rt);
}

/// The search menu, preferences, set status, the channel browser and the channel details.
const DIALOGS: [(char, Mods, &str); 5] = [
    ('k', Mods::CMD, "search-menu"),
    (',', Mods::CMD, "prefs"),
    ('y', CMD_SHIFT, "status"),
    ('l', CMD_SHIFT, "browser"),
    ('i', CMD_SHIFT, "details"),
];

fn open_and_close(rt: &mut Runtime<State>, key: char, mods: Mods, what: &str) {
    press(rt, Key::Command(key), mods);
    settle(rt);
    assert_ne!(focused_key(rt).as_deref(), EDIT, "{what} opened");
    if what == "details" {
        wait(rt, "the details", |s| s.view_state().details.is_some());
    }
    esc(rt);
    if what == "details" {
        wait(rt, "no details", |s| s.view_state().details.is_none());
    }
}

#[test]
fn closing_a_dialog_returns_to_the_edit_box() {
    for (key, mods, what) in DIALOGS {
        let mut rt = editing();
        open_and_close(&mut rt, key, mods, what);
        assert_eq!(focused_key(&rt).as_deref(), EDIT, "{what}");
        assert!(!rt.state.composer_focused(), "{what}");
        type_text(&mut rt, "!");
        assert!(edit_text(&rt).ends_with("mine!"), "{what}");
        assert_eq!(rt.state.composer_text(), "", "{what}");
    }
}

#[test]
fn closing_a_dialog_returns_to_an_edit_in_the_thread() {
    for (key, mods, what) in DIALOGS {
        let mut rt = demo_runtime_keys();
        open_thread(&mut rt);
        edit_own(&mut rt);
        open_and_close(&mut rt, key, mods, what);
        assert_eq!(focused_key(&rt).as_deref(), EDIT, "{what}");
    }
}

#[test]
fn a_click_on_the_search_bar_returns_to_the_edit_box_too() {
    let mut rt = editing();
    rt.click("search-box");
    settle(&mut rt);
    assert!(has_key(&rt, "search-menu"));
    esc(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), EDIT);
}

#[test]
fn an_edit_that_is_gone_falls_back_to_the_channel_composer() {
    for (key, mods, what) in DIALOGS {
        let mut rt = demo_runtime_keys();
        open_thread(&mut rt);
        edit_own(&mut rt);
        press(&mut rt, Key::Command(key), mods);
        settle(&mut rt);
        if what == "details" {
            wait(&mut rt, "the details", |s| s.view_state().details.is_some());
        }
        // The edited reply is deleted elsewhere under the dialog.
        let mut view = rt.state.view_state().clone();
        view.thread.as_mut().expect("the thread").rows.pop();
        rt.state.publish_view(std::sync::Arc::new(view));
        assert_eq!(rt.state.editing(), None, "{what}");
        rt.invalidate();
        settle(&mut rt);
        esc(&mut rt);
        if what == "details" {
            wait(&mut rt, "no details", |s| s.view_state().details.is_none());
        }
        assert_eq!(
            focused_key(&rt).as_deref(),
            Some("composer-input"),
            "{what}"
        );
    }
}

#[test]
fn closing_the_details_returns_to_the_composer_they_were_opened_from() {
    for (thread, composer) in [(false, "composer-input"), (true, "thread-composer-input")] {
        let mut rt = demo_runtime_keys();
        if thread {
            open_thread(&mut rt);
        } else {
            open_channel(&mut rt);
        }
        assert_eq!(focused_key(&rt).as_deref(), Some(composer));
        open_and_close(&mut rt, 'i', CMD_SHIFT, "details");
        assert_eq!(focused_key(&rt).as_deref(), Some(composer), "{thread}");
    }
}

/// New message hides the edit box: a dialog over it gives the focus back to its field that had it.
#[test]
fn closing_a_dialog_over_new_message_returns_to_its_field_not_the_hidden_edit() {
    for field in ["new-message-to", "composer-input"] {
        for what in ["search-menu", "prefs", "search-box"] {
            let mut rt = editing();
            let before = edit_text(&rt).to_string();
            press(&mut rt, Key::Command('n'), Mods::CMD);
            settle(&mut rt);
            if field == "composer-input" {
                rt.click(field);
                settle(&mut rt);
            }
            match what {
                "search-menu" => press(&mut rt, Key::Command('k'), Mods::CMD),
                "prefs" => press(&mut rt, Key::Command(','), Mods::CMD),
                _ => rt.click(what),
            }
            settle(&mut rt);
            esc(&mut rt);
            assert_eq!(focused_key(&rt).as_deref(), Some(field), "{what}");
            type_text(&mut rt, "hello");
            assert_eq!(edit_text(&rt), before, "{what}");
            esc(&mut rt);
            assert!(!has_key(&rt, "new-message-to"), "{what}");
        }
    }
}

/// An edit in a thread beside the channel, with New message open next to it.
fn new_message_beside_a_thread_edit() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    open_thread(&mut rt);
    edit_own(&mut rt);
    press(&mut rt, Key::Command('n'), Mods::CMD);
    settle(&mut rt);
    assert!(has_key(&rt, "edit-input"), "the edit stays beside it");
    rt
}

fn click_bar_and_esc(rt: &mut Runtime<State>) {
    rt.click("search-box");
    settle(rt);
    assert!(has_key(rt, "search-menu"));
    esc(rt);
}

#[test]
fn the_search_bar_returns_to_the_new_message_body_not_the_thread_edit() {
    let mut rt = new_message_beside_a_thread_edit();
    let before = edit_text(&rt).to_string();
    rt.click("composer-input");
    settle(&mut rt);
    type_text(&mut rt, "hello");
    click_bar_and_esc(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"));
    type_text(&mut rt, " there");
    settle(&mut rt);
    let body = info(&rt, "composer-input").and_then(|e| e.text);
    assert_eq!(body.as_deref(), Some("hello there"));
    assert_eq!(edit_text(&rt), before);
    esc(&mut rt);
    assert!(!has_key(&rt, "new-message-to"), "Esc closes New message");
    assert_eq!(edit_text(&rt), before);
}

#[test]
fn the_search_bar_returns_to_the_new_message_recipient_field() {
    let mut rt = new_message_beside_a_thread_edit();
    rt.click("composer-input");
    settle(&mut rt);
    rt.click("new-message-to");
    settle(&mut rt);
    click_bar_and_esc(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some("new-message-to"));
}

#[test]
fn a_thread_edit_clicked_again_beside_new_message_gets_the_focus_back() {
    let mut rt = new_message_beside_a_thread_edit();
    rt.click("composer-input");
    settle(&mut rt);
    rt.click("edit-input");
    settle(&mut rt);
    click_bar_and_esc(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), EDIT);
}

fn narrow(rt: &mut Runtime<State>) {
    rt.set_viewport((1000.0, 800.0), 1.0);
    settle(rt);
}

/// A field the covering thread hides is not where the focus was.
#[test]
fn narrowing_over_new_message_returns_to_the_thread_edit() {
    let mut rt = new_message_beside_a_thread_edit();
    rt.click("edit-input");
    settle(&mut rt);
    narrow(&mut rt);
    click_bar_and_esc(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), EDIT);
}

#[test]
fn a_covered_composer_or_body_falls_back_to_the_reply_field() {
    for new_message in [false, true] {
        let mut rt = demo_runtime_keys();
        open_thread(&mut rt);
        if new_message {
            press(&mut rt, Key::Command('n'), Mods::CMD);
            settle(&mut rt);
        }
        rt.click("composer-input");
        settle(&mut rt);
        narrow(&mut rt);
        click_bar_and_esc(&mut rt);
        let focused = focused_key(&rt);
        assert_eq!(
            focused.as_deref(),
            Some("thread-composer-input"),
            "{new_message}"
        );
    }
}

/// The focus that narrowing passes around does not outlast the width.
#[test]
fn narrowing_and_widening_returns_to_the_new_message_field() {
    for field in ["composer-input", "new-message-to"] {
        let mut rt = new_message_beside_a_thread_edit();
        rt.click("composer-input");
        settle(&mut rt);
        if field == "new-message-to" {
            rt.click(field);
            settle(&mut rt);
        }
        narrow(&mut rt);
        rt.set_viewport((1200.0, 800.0), 1.0);
        settle(&mut rt);
        click_bar_and_esc(&mut rt);
        assert_eq!(focused_key(&rt).as_deref(), Some(field));
    }
}

/// The edited row scrolled out of view is brought back with the focus.
#[test]
fn closing_a_dialog_brings_a_scrolled_away_edit_back_into_view() {
    for (key, mods, what) in DIALOGS {
        let mut rt = editing();
        rt.poll = Some(ui::poll);
        for _ in 0..5 {
            rt.wheel(600.0, 400.0, 2000.0);
            settle(&mut rt);
        }
        assert!(!has_key(&rt, "edit-input"), "{what} scrolled away");
        open_and_close(&mut rt, key, mods, what);
        assert_eq!(focused_key(&rt).as_deref(), EDIT, "{what}");
        type_text(&mut rt, "!");
        assert!(edit_text(&rt).ends_with("mine!"), "{what}");
    }
}

/// An edit that a view hides leaves the view its keys.
#[test]
fn a_view_over_an_open_edit_takes_the_arrows_and_esc() {
    let mut rt = editing();
    press(&mut rt, Key::Command('a'), CMD_SHIFT);
    wait(&mut rt, "unreads", |s| {
        let view = s.view_state().view.as_ref();
        view.is_some_and(|d| !d.unreads().is_empty())
    });
    settle(&mut rt);
    rt.state.record_commands();
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    let sent = rt.state.sent_commands();
    assert!(
        sent.iter()
            .any(|c| matches!(c, slack_core::Command::MarkGroupRead { .. })),
        "{sent:?}"
    );
}
