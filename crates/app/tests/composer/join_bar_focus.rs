//! Where the focus goes beside a bar in the message box's place: what closes, is deleted or is
//! left near it.

use crate::join_bar::{
    archive, click, join_here, key, on_a_message, on_a_reply, reply_in, running, take, visit, woken,
};
use crate::support;
use rune::{Env, Key, KeyEvent, Mods, Runtime, Tx};
use rusty_slack::ui::{self, State};
use slack_core::{ArchivedBar, Command, ComposerBar, ViewKind};
use support::{
    demo_runtime_keys, demo_state, focused_key, has_key, info, primary, settle, type_text, wait,
};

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

/// Cmd+comma and Esc, with the app's poll, which gives the focus back.
fn through_preferences(rt: &mut Runtime<State>) {
    key(rt, Key::Command(','), primary());
    key(rt, Key::Escape, Mods::NONE);
}

#[test]
fn a_dialog_gives_the_focus_back_to_what_had_it_beside_a_bar() {
    let mut rt = visit(demo_runtime_keys());
    rt.poll = Some(ui::poll);
    on_a_message(&mut rt);
    let held = rt.state.focused_message().map(str::to_string);
    through_preferences(&mut rt);
    assert_eq!(rt.state.focused_message(), held.as_deref());
    assert_eq!(focused_key(&rt), None);

    rt.update(|_, tx| tx.focus("CDEMOGEN", true));
    settle(&mut rt);
    through_preferences(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some("CDEMOGEN"));
}

/// The People view covers the channel: its bar is asked for nothing, now or later.
#[test]
fn a_covered_bar_does_not_take_the_focus_later() {
    for answer in ["cancel", "delete"] {
        let mut rt = visit(demo_runtime_keys());
        rt.poll = Some(ui::poll);
        rt.state.send(Command::OpenView(ViewKind::People));
        woken(&mut rt, "the view", |s| s.view_state().view.is_some());
        let header = "section-header-LDEMOPROJ";
        rt.update(|_, tx| tx.focus(header, true));
        settle(&mut rt);
        key(&mut rt, Key::Function(10), Mods::SHIFT);
        click(&mut rt, "section-menu-delete");
        settle(&mut rt);
        click(&mut rt, &format!("section-delete-confirm-{answer}"));
        settle(&mut rt);
        rt.state.open_channel("CDEMOENG");
        woken(&mut rt, "another channel", |s| {
            let v = s.view_state();
            v.view.is_none() && v.composer_bar.is_none()
        });
        rt.state.open_channel("CDEMOBOOK");
        woken(&mut rt, "the barred channel", |s| {
            s.view_state().composer_bar.is_some()
        });
        assert!(has_key(&rt, "join-bar"));
        assert_ne!(focused_key(&rt).as_deref(), Some("join-button"), "{answer}");
    }
}

/// The thread covers the channel until core answers the close: the bar is asked all the same.
#[test]
fn closing_a_thread_that_covers_a_bar_leaves_the_focus_on_it() {
    let (mut rt, channel) = reply_in(narrow());
    rt.state.edit_view(|v| v.composer_bar = join_here(&channel));
    rt.invalidate();
    settle(&mut rt);
    click(&mut rt, "thread-close");
    let mut next = rt.state.view_state().clone();
    next.thread = None;
    take(&mut rt, next);
    assert_eq!(focused_key(&rt).as_deref(), Some("join-button"));
}

/// Core may say "unarchiving" before the closed dialog has given the focus back, and may show
/// a Join bar for one round trip before the box.
#[test]
fn unarchiving_by_keyboard_ends_in_the_box() {
    for join_between in [false, true] {
        let mut rt = demo_runtime_keys();
        rt.poll = Some(ui::poll);
        wait(&mut rt, "sections", |s| s.view_state().sections_editable);
        let before = rt.state.view_state().clone();
        archive(&mut rt);
        let archived = rt.state.view_state().clone();
        rt.update(|_, tx| tx.focus("join-button", true));
        settle(&mut rt);
        key(&mut rt, Key::Enter, Mods::NONE);
        assert_eq!(focused_key(&rt).as_deref(), Some("details-confirm-ok"));
        rt.key(KeyEvent {
            key: Key::Enter,
            mods: Mods::NONE,
        });
        let busy = running(&archived, true);
        rt.update(|s, tx: &mut Tx| s.wake_with(busy, tx));
        settle(&mut rt);
        if join_between {
            let mut join = before.clone();
            join.composer_bar = join_here(join.selected.as_deref().unwrap());
            take(&mut rt, join);
            assert!(has_key(&rt, "join-bar"));
        }
        take(&mut rt, before);
        assert!(!has_key(&rt, "archived-bar") && !has_key(&rt, "join-bar"));
        let focused = focused_key(&rt);
        assert_eq!(focused.as_deref(), Some("composer-input"), "{join_between}");
    }
}

/// Without "Unarchive", someone else's unarchive takes "Close channel" from under the keyboard.
#[test]
fn an_unarchive_elsewhere_moves_close_channel_focus_to_the_box() {
    for k in [Key::Function(6), Key::Escape] {
        let mut rt = demo_runtime_keys();
        wait(&mut rt, "sections", |s| s.view_state().sections_editable);
        on_a_message(&mut rt);
        let before = rt.state.view_state().clone();
        let mut archived = before.clone();
        archived.composer_bar = Some(ComposerBar::Archived(ArchivedBar {
            channel: before.selected.clone().expect("a channel"),
            name: "here".into(),
            private: false,
            can_unarchive: false,
            unarchiving: false,
        }));
        take(&mut rt, archived);
        key(&mut rt, k.clone(), Mods::NONE);
        assert_eq!(focused_key(&rt).as_deref(), Some("archived-close"), "{k:?}");
        take(&mut rt, before);
        assert!(!has_key(&rt, "archived-bar"));
        assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"), "{k:?}");
    }
}

/// The unarchive elsewhere of a channel you are not in: the Join bar replaces the archived one.
#[test]
fn an_unarchive_elsewhere_moves_close_channel_focus_to_join() {
    let mut rt = demo_runtime_keys();
    wait(&mut rt, "sections", |s| s.view_state().sections_editable);
    on_a_message(&mut rt);
    let before = rt.state.view_state().clone();
    let channel = before.selected.clone().expect("a channel");
    let mut archived = before.clone();
    archived.composer_bar = Some(ComposerBar::Archived(ArchivedBar {
        channel: channel.clone(),
        name: "here".into(),
        private: false,
        can_unarchive: false,
        unarchiving: false,
    }));
    take(&mut rt, archived);
    key(&mut rt, Key::Function(6), Mods::NONE);
    assert_eq!(focused_key(&rt).as_deref(), Some("archived-close"));
    let mut next = before;
    next.composer_bar = join_here(&channel);
    take(&mut rt, next);
    assert!(!has_key(&rt, "archived-bar") && has_key(&rt, "join-bar"));
    assert_eq!(focused_key(&rt).as_deref(), Some("join-button"));
}
