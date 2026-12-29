//! The reply box in the Threads view (plan daily-gaps E3). Headless, on demo data.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, ComposerBar, JoinBar, ThreadItem, ThreadsCommand, ViewBody};
use std::sync::Arc;
use support::{demo_runtime_keys, focused_key, has_key, press, settle, type_text, wait};

const BOX: &str = "card-composer-input";

fn open_threads() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    // Every card drawn.
    rt.set_viewport((1800.0, 4000.0), 1.0);
    let mods = Mods {
        cmd: true,
        shift: true,
        ..Mods::NONE
    };
    press(&mut rt, Key::Command('t'), mods);
    wait(&mut rt, "threads", |s| {
        let view = s.view_state().view.as_ref();
        view.is_some_and(|d| d.threads().is_some_and(|t| t.items.len() > 1))
    });
    settle(&mut rt);
    rt
}

fn item(rt: &Runtime<State>, n: usize) -> ThreadItem {
    let view = rt.state.view_state().view.as_ref().unwrap();
    view.threads().unwrap().items[n].clone()
}

fn line(i: &ThreadItem) -> String {
    format!("card-reply-line-{}-{}", i.channel, i.thread_ts)
}

fn card(i: &ThreadItem) -> String {
    format!("thread-card-{}-{}", i.channel, i.thread_ts)
}

fn click(rt: &mut Runtime<State>, key: &str) {
    rt.click(key);
    settle(rt);
}

fn label(rt: &Runtime<State>, key: &str) -> String {
    let mut all = rt.elements().into_iter();
    let of = |e: &rune::ElementInfo| e.key.as_deref() == Some(key) && !e.exiting;
    all.find_map(|e| of(&e).then_some(e.label).flatten())
        .unwrap_or_default()
}

fn boxes(rt: &Runtime<State>) -> usize {
    let is = |e: &rune::ElementInfo| e.key.as_deref() == Some(BOX) && !e.exiting;
    rt.elements().into_iter().filter(|e| is(e)).count()
}

fn open_pane(rt: &mut Runtime<State>, i: &ThreadItem) {
    click(rt, &card(i));
    let root = i.thread_ts.clone();
    wait(rt, "the thread pane", |s| {
        (s.view_state().thread.as_ref()).is_some_and(|t| t.root_ts == root)
    });
    // The card opened its conversation; back to the list, the thread still beside it.
    click(rt, "top-threads");
    wait(rt, "threads again", |s| {
        let view = s.view_state().view.as_ref();
        view.is_some_and(|d| d.threads().is_some_and(|t| t.items.len() > 1))
    });
}

fn tab_to(rt: &mut Runtime<State>, key: &str) {
    for _ in 0..200 {
        if focused_key(rt).as_deref() == Some(key) {
            return;
        }
        press(rt, Key::Tab, Mods::NONE);
    }
    panic!("{key} not reached with Tab");
}

#[test]
fn a_reply_from_a_card_goes_to_its_thread_while_another_is_open() {
    let mut rt = open_threads();
    let (a, b) = (item(&rt, 0), item(&rt, 1));
    open_pane(&mut rt, &b);
    rt.state.record_commands();

    click(&mut rt, &line(&a));
    assert_eq!(focused_key(&rt).as_deref(), Some(BOX));
    type_text(&mut rt, "from the card");
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    let sent = rt.state.sent_commands();
    assert!(
        sent.iter().any(|c| matches!(
            c,
            Command::SendDoc { conversation, thread: Some(t), broadcast: false, .. }
                if *conversation == a.channel && *t == a.thread_ts
        )),
        "{sent:?}"
    );
}

#[test]
fn one_box_at_a_time_made_only_for_the_card_asked() {
    let mut rt = open_threads();
    let (a, b) = (item(&rt, 0), item(&rt, 1));
    assert_eq!(boxes(&rt), 0);
    rt.state.record_commands();
    click(&mut rt, &line(&a));
    type_text(&mut rt, "kept text");
    click(&mut rt, &line(&b));
    assert_eq!(boxes(&rt), 1);
    assert!(has_key(&rt, &line(&a)));
    assert!(label(&rt, &line(&a)).ends_with(", draft: kept text"));
    let opened = |c: &&Command| matches!(c, Command::Threads(ThreadsCommand::BoxOpened { .. }));
    assert_eq!(rt.state.sent_commands().iter().filter(opened).count(), 2);
}

#[test]
fn keyboard_opens_types_sends_and_leaves() {
    let mut rt = open_threads();
    let a = item(&rt, 0);
    // Past the card: its rows are not stops, the line is.
    tab_to(&mut rt, &card(&a));
    tab_to(&mut rt, &line(&a));
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some(BOX));
    rt.state.record_commands();
    type_text(&mut rt, "typed");
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    let sends = |c: &Command| matches!(c, Command::SendDoc { .. });
    assert!(rt.state.sent_commands().iter().any(sends));
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert_eq!(boxes(&rt), 0);
    assert_eq!(focused_key(&rt), Some(line(&a)));
}

#[test]
fn the_pane_and_the_card_share_the_draft_and_only_one_has_the_box() {
    let mut rt = open_threads();
    let a = item(&rt, 0);
    click(&mut rt, &line(&a));
    type_text(&mut rt, "half");
    open_pane(&mut rt, &a);
    assert_eq!(boxes(&rt), 0);
    assert!(label(&rt, &line(&a)).ends_with(", draft: half"));
    // The line of the thread in the pane goes to the pane's box.
    click(&mut rt, &line(&a));
    assert_eq!(boxes(&rt), 0);
    assert_eq!(focused_key(&rt).as_deref(), Some("thread-composer-input"));
    type_text(&mut rt, " more");
    assert!(label(&rt, &line(&a)).ends_with(", draft: half more"));
}

#[test]
fn a_thread_you_have_not_joined_shows_the_join_bar_and_no_box() {
    let mut rt = open_threads();
    let a = item(&rt, 0);
    let mut v = rt.state.view_state().clone();
    let mut data = (**v.view.as_ref().unwrap()).clone();
    if let ViewBody::Threads(t) = &mut data.body {
        let i = &mut t.items[0];
        i.can_reply = false;
        i.composer_bar = Some(ComposerBar::Join(JoinBar {
            channel: i.channel.clone(),
            name: "plans".into(),
            private: false,
            joining: false,
            button_label: "Join plans".into(),
        }));
    }
    v.view = Some(Arc::new(data));
    rt.state.publish_view(Arc::new(v));
    rt.invalidate();
    settle(&mut rt);
    assert!(!has_key(&rt, &line(&a)));
    assert!(has_key(&rt, "card-join-bar"));
    assert_eq!(boxes(&rt), 0);
}

#[test]
fn a_menu_from_the_keyboard_gives_the_focus_back_to_its_row() {
    let mut rt = open_threads();
    let a = item(&rt, 0);
    tab_to(&mut rt, &card(&a));
    press(&mut rt, Key::Down, Mods::NONE);
    settle(&mut rt);
    let row = rt.state.focused_message().map(str::to_string);
    assert!(row.is_some(), "a focused row");
    press(&mut rt, Key::Function(10), Mods::SHIFT);
    settle(&mut rt);
    assert!(has_key(&rt, "menu-copy-link"), "Shift+F10 opens the menu");
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.focused_message().map(str::to_string), row);
    // "t" replies from the row.
    press(&mut rt, Key::Text("t".into()), Mods::NONE);
    settle(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some(BOX));
}
