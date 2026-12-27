//! Where the focus goes beside a bar in the message box's place: what closes, is deleted or is
//! left near it.

use crate::join_bar::{
    archive, click, join_here, key, on_a_message, on_a_reply, reply_in, take, visit, woken,
};
use crate::support;
use rune::{Env, Key, Mods, Runtime};
use rusty_slack::ui::{self, State};
use support::{demo_runtime_keys, demo_state, focused_key, info, settle, type_text, wait};

/// A 640 px window: an open thread covers the channel.
fn narrow() -> Runtime<State> {
    let mut rt = Runtime::new(demo_state(), ui::view, (640.0, 600.0), Env::new(true, 1.0));
    rt.on_key = Some(ui::on_key);
    rt.frame(0.0);
    rt
}

/// The pane that covers the channel closes first, so the bar shows a frame later.
#[test]
fn left_from_a_thread_that_covers_the_channel_lands_on_join() {
    let (mut rt, channel) = reply_in(narrow());
    let width = |key: &str| info(&rt, key).map_or(0.0, |e| e.rect[2]);
    assert!(
        width("thread") > width("message-list"),
        "the thread covers it"
    );
    rt.state.edit_view(|v| {
        let root = v.thread.as_ref().unwrap().root_ts.clone();
        v.messages.retain(|m| m.ts != root);
        v.composer_bar = join_here(&channel);
    });
    rt.invalidate();
    settle(&mut rt);
    key(&mut rt, Key::Left, Mods::NONE);
    // The core's answer to the close, a moment later.
    let mut next = rt.state.view_state().clone();
    next.thread = None;
    take(&mut rt, next);
    assert_eq!(focused_key(&rt).as_deref(), Some("join-button"));
}

#[test]
fn tab_on_a_run_of_join_lines_lands_on_the_bar() {
    let mut rt = demo_runtime_keys();
    rt.click("CDEMOANN");
    wait(&mut rt, "the channel", |s| {
        s.view_state().messages.iter().any(|m| m.run.is_some())
    });
    settle(&mut rt);
    let runs = rt.state.view_state().messages.iter();
    let run = runs.rev().find(|m| m.run.is_some()).expect("a run");
    let run = run.ts.clone();
    on_message(&mut rt, &run);
    archive(&mut rt);
    key(&mut rt, Key::Tab, Mods::NONE);
    assert_eq!(focused_key(&rt).as_deref(), Some("join-button"));
    assert_eq!(rt.state.focused_message(), None);
}

/// The arrows from the newest message until the keyboard is on message `ts`.
fn on_message(rt: &mut Runtime<State>, ts: &str) {
    key(rt, Key::Up, Mods::SHIFT);
    while rt.state.focused_message() != Some(ts) {
        let at = rt.state.focused_message().map(str::to_string);
        key(rt, Key::Up, Mods::NONE);
        assert_ne!(rt.state.focused_message(), at.as_deref(), "never reached");
    }
}

#[test]
fn a_focused_message_deleted_elsewhere_leaves_the_focus_on_the_bar() {
    let mut rt = visit(demo_runtime_keys());
    on_a_message(&mut rt);
    let held = rt.state.focused_message().map(str::to_string);
    let mut next = rt.state.view_state().clone();
    next.messages.retain(|m| Some(&m.ts) != held.as_ref());
    take(&mut rt, next);
    assert_eq!(focused_key(&rt).as_deref(), Some("join-button"));
    assert_eq!(rt.state.focused_message(), None);
}

/// What opens over a barred channel or beside it gives the focus back to its bar.
#[test]
fn what_closes_over_a_bar_leaves_the_focus_on_it() {
    let cmd = |c| (Key::Command(c), Mods::CMD);
    for (what, open) in [("switcher", cmd('k')), ("new message", cmd('n'))] {
        let mut rt = visit(demo_runtime_keys());
        key(&mut rt, open.0, open.1);
        key(&mut rt, Key::Escape, Mods::NONE);
        assert_eq!(focused_key(&rt).as_deref(), Some("join-button"), "{what}");
    }
}

#[test]
fn closing_a_thread_beside_a_bar_leaves_the_focus_on_it() {
    let (mut rt, channel) = on_a_reply();
    rt.state.edit_view(|v| v.composer_bar = join_here(&channel));
    rt.invalidate();
    settle(&mut rt);
    click(&mut rt, "thread-close");
    settle(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some("join-button"));
}

#[test]
fn closing_search_results_over_a_bar_leaves_the_focus_on_it() {
    let mut rt = visit(demo_runtime_keys());
    key(&mut rt, Key::Command('f'), Mods::CMD);
    type_text(&mut rt, "the");
    key(&mut rt, Key::Enter, Mods::NONE);
    woken(&mut rt, "the results", |s| s.view_state().search.is_some());
    key(&mut rt, Key::Escape, Mods::NONE);
    key(&mut rt, Key::Escape, Mods::NONE);
    woken(&mut rt, "the close", |s| s.view_state().search.is_none());
    assert_eq!(focused_key(&rt).as_deref(), Some("join-button"));
}
