//! The commands that open something, typed in a box and sent with Enter.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{
    ActivityFilter, Appearance, Command, DraftsTab, FEEDBACK_URL, FilesCommand, LaterTab, ViewKind,
};
use support::{demo_runtime_keys, focused_key, has_key, press, settle, type_text, wait};

/// The app's runtime: the targets open in its poll.
fn demo_runtime() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    rt.poll = Some(rusty_slack::ui::poll);
    rt
}

/// Types `line` (the space closes the suggestions), sends it and waits until it was carried
/// out.
fn run_line(rt: &mut Runtime<State>, line: &str) {
    let seq = |s: &State| s.view_state().slash_open.as_ref().map_or(0, |o| o.seq);
    let before = seq(&rt.state);
    type_text(rt, &format!("{line} "));
    press(rt, Key::Enter, Mods::NONE);
    // The frames after the answer run the app's poll.
    wait(rt, line, |s| seq(s) > before);
}

/// Nothing of it went to Slack or out as a message, and the box is empty.
fn nothing_sent(rt: &Runtime<State>) {
    let posted = rt.state.sent_commands().iter().any(|c| {
        matches!(
            c,
            Command::SendDoc { .. } | Command::OpenDmAndSendDoc { .. }
        )
    });
    assert!(!posted, "not a message");
    assert!(rt.state.view_state().ephemerals.is_empty());
}

fn view(rt: &Runtime<State>) -> Option<ViewKind> {
    let v = rt.state.view_state();
    v.view
        .as_ref()
        .map(|d| d.kind)
        .or(v.side.as_ref().map(|d| d.kind))
}

#[test]
fn dialogs_open_focused_and_give_the_box_back() {
    for (line, field) in [
        ("/browse", "browser-input"),
        ("/create channel", "form-input"),
        ("/shortcuts", "shortcuts-find"),
        ("/snippet", "snippet-content"),
    ] {
        let mut rt = demo_runtime();
        run_line(&mut rt, line);
        assert_eq!(focused_key(&rt).as_deref(), Some(field), "{line}");
        nothing_sent(&rt);
        press(&mut rt, Key::Escape, Mods::NONE);
        settle(&mut rt);
        assert!(!has_key(&rt, field), "{line}");
        assert!(rt.state.composer_focused(), "{line}");
        assert_eq!(rt.state.composer_text(), "", "{line}");
    }
}

#[test]
fn views_open() {
    for (line, kind) in [
        ("/browse files", ViewKind::Files),
        ("/people", ViewKind::People),
        ("/dm", ViewKind::Dms),
        ("/drafts", ViewKind::Drafts(DraftsTab::Drafts)),
        ("/mentions", ViewKind::Activity(ActivityFilter::Mentions)),
        ("/saved", ViewKind::Later(LaterTab::InProgress)),
    ] {
        let mut rt = demo_runtime();
        run_line(&mut rt, line);
        wait(&mut rt, line, |s| {
            let v = s.view_state();
            v.view.is_some() || v.side.is_some()
        });
        assert_eq!(view(&rt), Some(kind), "{line}");
        nothing_sent(&rt);
    }
}

#[test]
fn a_search_runs_with_its_terms_and_a_bare_one_opens_the_menu() {
    let mut rt = demo_runtime();
    run_line(&mut rt, "/search ship it");
    wait(&mut rt, "the results", |s| s.view_state().search.is_some());
    let query = rt.state.view_state().search.as_ref().unwrap().query.clone();
    assert_eq!(query, "ship it");
    nothing_sent(&rt);

    let mut rt = demo_runtime();
    run_line(&mut rt, "/search");
    assert_eq!(focused_key(&rt).as_deref(), Some("search-field"));
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(rt.state.composer_focused());
}

#[test]
fn send_opens_new_message_and_the_menu_of_notifications_takes_keys() {
    let mut rt = demo_runtime();
    run_line(&mut rt, "/send");
    assert_eq!(focused_key(&rt).as_deref(), Some("new-message-to"));
    nothing_sent(&rt);

    let mut rt = demo_runtime();
    run_line(&mut rt, "/notifications");
    assert!(has_key(&rt, "bell-menu"));
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, "bell-menu"));
    assert!(rt.state.composer_focused());
    nothing_sent(&rt);
}

#[test]
fn darkmode_downloads_and_feedback_act_at_once() {
    let mut rt = demo_runtime();
    rt.take_url_requests();
    // The runtime's system is dark, and nothing is picked yet.
    run_line(&mut rt, "/darkmode");
    assert_eq!(rt.state.appearance(), Appearance::Light);
    run_line(&mut rt, "/DARKMODE");
    assert_eq!(rt.state.appearance(), Appearance::Dark);
    run_line(&mut rt, "/downloads");
    let folder = |c: &Command| matches!(c, Command::Files(FilesCommand::OpenDownloadsFolder));
    assert_eq!(support::count(&rt, folder), 1);
    run_line(&mut rt, "/feedback");
    let urls = format!("{:?}", rt.take_url_requests());
    assert!(urls.contains(FEEDBACK_URL), "{urls}");
    nothing_sent(&rt);
    assert!(rt.state.composer_focused());
}

#[test]
fn a_command_from_the_thread_box_opens_over_it() {
    let mut rt = demo_runtime();
    rt.click("CDEMOGEN");
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOGEN")
    });
    let root = rt
        .state
        .view_state()
        .messages
        .iter()
        .find(|m| m.reply_count > 0)
        .map(|m| m.ts.clone())
        .expect("a thread in the demo");
    rt.click(&format!("replies-{root}"));
    wait(&mut rt, "the thread", |s| s.view_state().thread.is_some());
    rt.click("thread-composer-input");
    run_line(&mut rt, "/snippet");
    assert_eq!(focused_key(&rt).as_deref(), Some("snippet-content"));
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some("thread-composer-input"));
    nothing_sent(&rt);
}

#[test]
fn a_command_in_new_message_is_no_message() {
    let mut rt = demo_runtime();
    run_line(&mut rt, "/send");
    rt.click("composer-input");
    type_text(&mut rt, "/snippet ");
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(rt.state.new_message_text(), Some("/snippet "));
    for _ in 0.."/snippet ".len() {
        press(&mut rt, Key::Backspace, Mods::NONE);
    }
    type_text(&mut rt, "/drafts ");
    press(&mut rt, Key::Enter, Mods::NONE);
    wait(&mut rt, "drafts", |s| s.view_state().view.is_some());
    assert_eq!(rt.state.new_message_text(), None);
    assert_eq!(view(&rt), Some(ViewKind::Drafts(DraftsTab::Drafts)));
    nothing_sent(&rt);
}
