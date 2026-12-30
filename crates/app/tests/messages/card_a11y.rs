//! The keyboard and the names on the cards of the Threads view. Headless, on demo data.

use crate::support;
use rune::{Key, Mods, Runtime, Tx};
use rusty_slack::ui::State;
use slack_core::{ArchivedBar, ComposerBar, JoinBar, ThreadItem, ViewBody, ViewState};
use std::sync::Arc;
use support::{demo_runtime_keys, focused_key, has_key, info, press, settle, type_text, wait};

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

/// A card you can answer and wrote in.
fn own(rt: &Runtime<State>) -> ThreadItem {
    let view = rt.state.view_state().view.as_ref().unwrap();
    let mut items = view.threads().unwrap().items.iter();
    let found = items.find(|i| i.can_reply && i.last_own_ts.is_some());
    found.expect("a thread with a reply of yours").clone()
}

fn open_box(rt: &mut Runtime<State>, i: &ThreadItem) {
    rt.click(&format!("card-reply-line-{}-{}", i.channel, i.thread_ts));
    settle(rt);
    assert_eq!(focused_key(rt).as_deref(), Some(BOX));
}

fn label(rt: &Runtime<State>, key: &str) -> String {
    info(rt, key).and_then(|e| e.label).unwrap_or_default()
}

/// The view with `bar` in place of the box of card `i`, taken as the app takes it.
fn bar_in(rt: &mut Runtime<State>, i: &ThreadItem, bar: Option<ComposerBar>) {
    let mut v: ViewState = rt.state.view_state().clone();
    let mut data = (**v.view.as_ref().unwrap()).clone();
    if let ViewBody::Threads(t) = &mut data.body {
        let mut items = t.items.iter_mut();
        let item = items.find(|x| x.thread_ts == i.thread_ts).unwrap();
        item.can_reply = false;
        item.composer_bar = bar;
    }
    v.view = Some(Arc::new(data));
    rt.update(|s, tx: &mut Tx| s.wake_with(v, tx));
    settle(rt);
}

fn join(i: &ThreadItem) -> ComposerBar {
    ComposerBar::Join(JoinBar {
        channel: i.channel.clone(),
        name: "plans".into(),
        private: false,
        joining: false,
        button_label: "Join plans".into(),
    })
}

fn archived(i: &ThreadItem) -> ComposerBar {
    ComposerBar::Archived(ArchivedBar {
        channel: i.channel.clone(),
        name: "plans".into(),
        private: false,
        can_unarchive: true,
        unarchiving: false,
    })
}

fn button(rt: &Runtime<State>, end: &str) -> String {
    let mut all = rt.elements().into_iter();
    let found = all.find_map(|e| e.key.filter(|k| k.ends_with(end)));
    found.unwrap_or_else(|| panic!("no {end}"))
}

#[test]
fn the_keys_of_an_edit_on_a_card_are_the_edits() {
    let mut rt = open_threads();
    let a = own(&rt);
    open_box(&mut rt, &a);
    press(&mut rt, Key::Up, Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.editing(), a.last_own_ts.as_deref());
    let field = focused_key(&rt);
    press(&mut rt, Key::Enter, Mods::SHIFT);
    type_text(&mut rt, "second line");
    for key in [Key::Up, Key::Down] {
        press(&mut rt, key, Mods::NONE);
        settle(&mut rt);
        assert_eq!(focused_key(&rt), field);
        assert_eq!(rt.state.focused_message(), None);
    }
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.editing(), None);
}

#[test]
fn esc_closes_the_suggestions_of_a_cards_box_and_then_the_box() {
    let mut rt = open_threads();
    let a = own(&rt);
    open_box(&mut rt, &a);
    for typed in ["@", " :smi"] {
        type_text(&mut rt, typed);
        settle(&mut rt);
        assert!(has_key(&rt, "ac-row-0"), "{typed}");
        press(&mut rt, Key::Escape, Mods::NONE);
        settle(&mut rt);
        assert!(!has_key(&rt, "ac-row-0"), "{typed}");
        assert_eq!(focused_key(&rt).as_deref(), Some(BOX), "{typed}");
    }
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, BOX));
}

#[test]
fn a_cards_box_names_its_thread() {
    let mut rt = open_threads();
    let a = own(&rt);
    open_box(&mut rt, &a);
    let author = &a.rows[0].author;
    let want = format!("Reply to {author}'s thread in {}", a.title);
    assert_eq!(label(&rt, BOX), want);
}

#[test]
fn reply_in_thread_on_a_card_with_a_bar_goes_to_its_button() {
    let mut rt = open_threads();
    let a = own(&rt);
    bar_in(&mut rt, &a, Some(join(&a)));
    rt.update(|_, tx| tx.focus(format!("thread-card-{}-{}", a.channel, a.thread_ts), true));
    settle(&mut rt);
    press(&mut rt, Key::Down, Mods::NONE);
    settle(&mut rt);
    assert!(rt.state.focused_message().is_some());
    press(&mut rt, Key::Text("t".into()), Mods::NONE);
    settle(&mut rt);
    assert_eq!(focused_key(&rt), Some(button(&rt, "join-button")));
}

#[test]
fn a_box_an_update_takes_away_hands_on_its_focus() {
    for (bar, to) in [(Some(true), "join-button"), (None, "thread-card-")] {
        let mut rt = open_threads();
        let a = own(&rt);
        open_box(&mut rt, &a);
        let bar = bar.map(|_| archived(&a));
        bar_in(&mut rt, &a, bar);
        assert!(!has_key(&rt, BOX));
        let focused = focused_key(&rt).unwrap_or_default();
        assert!(focused.contains(to), "{to}: {focused:?}");
    }
}

#[test]
fn a_box_that_goes_without_the_focus_leaves_it_alone() {
    let mut rt = open_threads();
    let a = own(&rt);
    open_box(&mut rt, &a);
    rt.update(|_, tx: &mut Tx| tx.blur());
    settle(&mut rt);
    assert_eq!(focused_key(&rt), None);
    bar_in(&mut rt, &a, Some(archived(&a)));
    assert_eq!(focused_key(&rt), None);
}

#[test]
fn the_buttons_of_an_archived_bar_name_their_channel() {
    let mut rt = open_threads();
    let a = own(&rt);
    bar_in(&mut rt, &a, Some(archived(&a)));
    assert_eq!(label(&rt, &button(&rt, "join-button")), "Unarchive #plans");
    assert_eq!(
        label(&rt, &button(&rt, "archived-close")),
        "Close channel #plans"
    );
}
