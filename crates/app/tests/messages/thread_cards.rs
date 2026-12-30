//! Actions on the rows of the Threads view. Headless, on demo data.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, MessageRow, ThreadItem, ViewBody};
use std::sync::Arc;
use support::{demo_runtime_keys, focused_key, has_key, hover, press, settle, type_text, wait};

fn open_threads() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    let mods = Mods {
        cmd: true,
        shift: true,
        ..Mods::NONE
    };
    press(&mut rt, Key::Command('t'), mods);
    wait(&mut rt, "threads", |s| {
        let view = s.view_state().view.as_ref();
        view.is_some_and(|d| d.threads().is_some_and(|t| !t.items.is_empty()))
    });
    settle(&mut rt);
    rt
}

fn items(rt: &Runtime<State>) -> Vec<ThreadItem> {
    let view = rt.state.view_state().view.as_ref().unwrap();
    view.threads().unwrap().items.clone()
}

/// A card of another conversation than the selected one with an own message in it, that message
/// also put in the selected conversation under the same ts.
fn own_row_on_a_card(rt: &mut Runtime<State>) -> (ThreadItem, Arc<MessageRow>) {
    let selected = rt.state.view_state().selected.clone();
    let item = items(rt)
        .into_iter()
        .find(|i| Some(&i.channel) != selected.as_ref() && i.rows.iter().any(|m| m.is_own))
        .expect("a thread of another conversation with an own message");
    let row = item.rows.iter().find(|m| m.is_own).unwrap().clone();
    let mut v = rt.state.view_state().clone();
    let mut messages = v.messages.to_vec();
    let pill = messages.iter().find_map(|m| m.reactions.first()).cloned();
    messages.push(row.clone());
    v.messages = messages;
    // And with a reaction on the card's row, to press its pill.
    let mut data = (**v.view.as_ref().unwrap()).clone();
    if let ViewBody::Threads(t) = &mut data.body {
        let rows = t.items.iter_mut().filter(|i| i.channel == item.channel);
        for m in rows.flat_map(|i| i.rows.iter_mut()) {
            if m.ts == row.ts && m.reactions.is_empty() {
                Arc::make_mut(m).reactions.extend(pill.clone());
            }
        }
    }
    v.view = Some(Arc::new(data));
    rt.state.publish_view(Arc::new(v));
    rt.invalidate();
    settle(rt);
    (item, row)
}

fn show_toolbar(rt: &mut Runtime<State>, ts: &str) {
    let line = format!("card-line-{ts}");
    hover(rt, &line);
    settle(rt);
}

#[test]
fn card_actions_use_the_cards_conversation_and_do_not_open_it() {
    let mut rt = open_threads();
    // Every card drawn, so the row needs no scroll.
    rt.set_viewport((1200.0, 4000.0), 1.0);
    let (item, row) = own_row_on_a_card(&mut rt);
    let (channel, ts) = (item.channel.clone(), row.ts.clone());
    rt.state.record_commands();

    show_toolbar(&mut rt, &ts);
    let quick = format!("card-quick-{ts}-");
    let quick = rt.elements().into_iter().find_map(|e| {
        let key = e.path.rsplit('/').next()?;
        key.starts_with(&quick).then(|| key.to_string())
    });
    rt.click(&quick.expect("a quick reaction"));
    settle(&mut rt);
    assert!(
        matches!(
            rt.state.sent_commands(),
            [Command::ToggleReaction { channel: c, ts: t, .. }] if *c == channel && *t == ts
        ),
        "{:?}",
        rt.state.sent_commands()
    );

    rt.state.record_commands();
    let pill = format!("card-reaction-{ts}-");
    let pill = rt.elements().into_iter().find_map(|e| {
        let key = e.path.rsplit('/').next()?;
        key.starts_with(&pill).then(|| key.to_string())
    });
    rt.click(&pill.expect("the row's reaction"));
    settle(&mut rt);
    assert!(
        matches!(
            rt.state.sent_commands(),
            [Command::ToggleReaction { channel: c, .. }] if *c == channel
        ),
        "{:?}",
        rt.state.sent_commands()
    );

    rt.state.record_commands();
    show_toolbar(&mut rt, &ts);
    rt.click(&format!("card-more-{ts}"));
    settle(&mut rt);
    rt.click("menu-delete");
    settle(&mut rt);
    rt.click("delete-confirm-delete");
    settle(&mut rt);
    assert_eq!(
        rt.state.sent_commands(),
        [Command::Delete {
            channel: channel.clone(),
            ts: ts.clone()
        }]
    );

    rt.state.record_commands();
    show_toolbar(&mut rt, &ts);
    rt.click(&format!("card-more-{ts}"));
    settle(&mut rt);
    rt.click("menu-edit");
    settle(&mut rt);
    assert_eq!(rt.state.editing(), Some(ts.as_str()));
    type_text(&mut rt, "!");
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    let saved = rt.state.sent_commands();
    assert!(
        matches!(
            saved,
            [Command::EditDoc { conversation: c, ts: t, .. }] if *c == channel && *t == ts
        ),
        "{saved:?}"
    );
}

#[test]
fn arrows_move_over_the_rows_of_every_card() {
    let mut rt = open_threads();
    let list = items(&rt);
    let (first, second) = (&list[0], &list[1]);
    rt.state.record_commands();
    press(&mut rt, Key::Down, Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.focused_message(), Some(first.rows[0].ts.as_str()));
    for _ in 0..first.rows.len() {
        press(&mut rt, Key::Down, Mods::NONE);
        settle(&mut rt);
    }
    assert_eq!(rt.state.focused_message(), Some(second.rows[0].ts.as_str()));
    press(&mut rt, Key::Up, Mods::NONE);
    settle(&mut rt);
    let last = first.rows.last().unwrap().ts.as_str();
    assert_eq!(rt.state.focused_message(), Some(last));

    // The menu key opens the focused row's menu.
    press(&mut rt, Key::ContextMenu, Mods::NONE);
    settle(&mut rt);
    assert!(has_key(&rt, "menu-copy-link"));
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);

    // Esc leaves the row for its card, Enter on a row opens the thread.
    press(&mut rt, Key::Down, Mods::NONE);
    settle(&mut rt);
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.focused_message(), None);
    let card = format!("thread-card-{}-{}", second.channel, second.thread_ts);
    let first_card = format!("thread-card-{}-{}", first.channel, first.thread_ts);
    let focused = focused_key(&rt);
    assert!(
        focused.as_ref() == Some(&card) || focused.as_ref() == Some(&first_card),
        "{focused:?}"
    );
    assert!(rt.state.sent_commands().is_empty());
    press(&mut rt, Key::Down, Mods::NONE);
    settle(&mut rt);
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    let opened = rt.state.sent_commands();
    assert!(
        matches!(opened, [Command::OpenThreadFromView { .. }]),
        "{opened:?}"
    );
}

#[test]
fn a_card_row_deleted_under_the_focus_is_said() {
    let mut rt = open_threads();
    let found = items(&rt).into_iter().find_map(|i| {
        let row = i.rows.iter().find(|m| m.is_own && m.ts != i.thread_ts);
        row.map(|m| (i.channel.clone(), m.ts.clone()))
    });
    let (channel, ts) = found.expect("an own reply on a card");
    for _ in 0..60 {
        if rt.state.focused_message() == Some(ts.as_str()) {
            break;
        }
        press(&mut rt, Key::Down, Mods::NONE);
        settle(&mut rt);
    }
    assert_eq!(rt.state.focused_message(), Some(ts.as_str()));
    rt.take_announcements();
    rt.state.send(Command::Delete {
        channel,
        ts: ts.clone(),
    });
    // As the window takes it: `wait` takes a view without saying anything.
    settle(&mut rt);
    let gone = |i: &ThreadItem| !i.rows.iter().any(|m| m.ts == ts);
    assert!(items(&rt).iter().all(gone));
    let said = rt.take_announcements();
    assert!(said.iter().any(|a| a.0 == "Message deleted"), "{said:?}");
}
