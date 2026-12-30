//! The states of the Threads view's cards that the accessibility checks look at.

use super::shell::{open_view, threads_ready};
use super::support;
use rune::{Key, KeyEvent, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{ArchivedBar, ComposerBar, JoinBar, ThreadItem, ViewBody};
use std::sync::Arc;

fn open(rt: &mut Runtime<State>) -> Vec<ThreadItem> {
    open_view(rt, 't', threads_ready);
    support::settle(rt);
    let view = rt.state.view_state().view.as_ref().unwrap();
    view.threads().unwrap().items.clone()
}

/// A card you can answer and wrote in, with its box open.
fn open_box(rt: &mut Runtime<State>) {
    let items = open(rt);
    let mut own = items.iter();
    let own = own.find(|i| i.can_reply && i.last_own_ts.is_some());
    let own = own.expect("a thread with a reply of yours");
    let line = format!("card-reply-line-{}-{}", own.channel, own.thread_ts);
    rt.update(|_, tx| tx.scroll_into_view(line.clone()));
    support::settle(rt);
    rt.click(&line);
    support::settle(rt);
}

fn key(rt: &mut Runtime<State>, key: Key) {
    rt.on_key = Some(ui::on_key);
    rt.key(KeyEvent {
        key,
        mods: Mods::NONE,
    });
    support::settle(rt);
}

/// The keyboard on a card's row, with its toolbar.
pub fn row(rt: &mut Runtime<State>) {
    let first = open(rt).remove(0);
    let card = format!("thread-card-{}-{}", first.channel, first.thread_ts);
    rt.update(|_, tx| tx.focus(card, true));
    support::settle(rt);
    key(rt, Key::Down);
}

/// Your last reply on a card, in edit mode.
pub fn edit(rt: &mut Runtime<State>) {
    open_box(rt);
    key(rt, Key::Up);
    assert!(rt.state.editing().is_some(), "no edit");
}

/// The suggestions of a card's box.
pub fn suggest(rt: &mut Runtime<State>) {
    open_box(rt);
    support::type_text(rt, "@");
    support::settle(rt);
}

fn edit_items(rt: &mut Runtime<State>, change: impl FnOnce(&mut [ThreadItem])) {
    open(rt);
    rt.state.edit_view(|v| {
        let mut data = (**v.view.as_ref().unwrap()).clone();
        if let ViewBody::Threads(t) = &mut data.body {
            change(&mut t.items);
        }
        v.view = Some(Arc::new(data));
    });
    rt.invalidate();
    support::settle(rt);
}

/// The first card in an archived channel, the second in one you have not joined.
pub fn bars(rt: &mut Runtime<State>) {
    edit_items(rt, |items| {
        for (n, i) in items.iter_mut().take(2).enumerate() {
            i.can_reply = false;
            let (channel, name) = (i.channel.clone(), "plans".to_string());
            i.composer_bar = Some(match n {
                0 => ComposerBar::Archived(ArchivedBar {
                    channel,
                    name,
                    private: false,
                    can_unarchive: true,
                    unarchiving: false,
                }),
                _ => ComposerBar::Join(JoinBar {
                    channel,
                    name,
                    private: false,
                    joining: false,
                    button_label: "Join plans".into(),
                }),
            });
        }
    });
}

/// Two threads under one channel's name.
pub fn twins(rt: &mut Runtime<State>) {
    edit_items(rt, |items| items[1].title = items[0].title.clone());
}
