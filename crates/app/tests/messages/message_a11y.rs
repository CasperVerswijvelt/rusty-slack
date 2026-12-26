//! What the message list tells a screen reader, and the mark of a message being sent.

use crate::support;
use rune::Runtime;
use rune::a11y::{Node, Role};
use rusty_slack::ui::State;
use slack_core::SendState;
use std::sync::Arc;
use support::{demo_runtime, has_key, hover, info, step};

fn nodes(rt: &Runtime<State>, role: Role) -> Vec<Node> {
    let nodes = rt.accessibility_tree().nodes.into_iter();
    nodes.map(|(_, n)| n).filter(|n| n.role() == role).collect()
}

fn named(rt: &Runtime<State>, role: Role, name: &str) -> bool {
    nodes(rt, role).iter().any(|n| n.label() == Some(name))
}

fn newest_ts(rt: &Runtime<State>) -> String {
    rt.state.view_state().messages.last().unwrap().ts.clone()
}

/// Makes the newest message one of yours that is being sent.
fn sending(rt: &mut Runtime<State>) {
    rt.state.edit_view(|v| {
        let m = Arc::make_mut(v.messages.last_mut().expect("a message"));
        m.is_own = true;
        m.send_state = SendState::Pending;
        m.local_id = Some(6);
    });
    rt.invalidate();
    step(rt, 1.0 / 60.0);
}

#[test]
fn the_list_is_a_named_feed_with_headings_and_a_named_toolbar() {
    let mut rt = demo_runtime();
    rt.state.edit_view(|v| {
        Arc::make_mut(v.messages.last_mut().unwrap()).new_divider = true;
    });
    rt.invalidate();
    support::settle(&mut rt);
    let title = rt.state.view_state().channel_title.clone();
    assert!(named(&rt, Role::Feed, &format!("Messages in {title}")));
    assert!(named(&rt, Role::Heading, "New"));
    let v = rt.state.view_state();
    let days: Vec<String> = v
        .messages
        .iter()
        .filter_map(|m| m.day_label(chrono::Utc::now().date_naive()))
        .collect();
    let headings = nodes(&rt, Role::Heading);
    let said = |d: &String| headings.iter().any(|n| n.label() == Some(d));
    assert!(days.iter().any(said), "no day heading for {days:?}");

    let key = format!("line-{}", newest_ts(&rt));
    hover(&mut rt, &key);
    support::settle(&mut rt);
    assert!(named(&rt, Role::Toolbar, "Message actions"));
}

#[test]
fn the_name_is_the_one_way_to_a_profile_in_the_tree() {
    let mut rt = demo_runtime();
    support::settle(&mut rt);
    let v = rt.state.view_state();
    let mut newest_first = v.messages.iter().rev();
    let m = newest_first
        .find(|m| m.show_header && m.author_id.is_some())
        .expect("a header row")
        .clone();
    let avatar = info(&rt, &format!("author-avatar-{}", m.ts)).expect("drawn");
    assert!(!avatar.focusable, "the avatar is no Tab stop");
    let name = info(&rt, &format!("author-{}", m.ts)).expect("drawn");
    assert!(name.focusable);
    let buttons = nodes(&rt, Role::Button);
    let in_tree = buttons
        .iter()
        .filter(|n| n.label() == Some(m.author.as_str()) && !n.is_hidden())
        .count();
    let elements = rt.elements().into_iter().filter(|e| !e.exiting);
    let names = elements
        .filter_map(|e| e.key)
        .filter(|k| k.starts_with("author-"))
        .filter(|k| !k.starts_with("author-avatar") && !k.starts_with("author-status"))
        .filter(|k| info(&rt, k).is_some_and(|e| e.accessible_name.as_ref() == Some(&m.author)))
        .count();
    assert_eq!(in_tree, names, "only the name buttons");
    let times = nodes(&rt, Role::Label);
    assert!(
        !times
            .iter()
            .any(|n| n.value() == Some(m.time_label.as_str()) && !n.is_hidden()),
        "the time is in the row's sentence only"
    );
}

#[test]
fn a_send_over_a_second_shows_its_mark_and_the_row_says_sending_at_once() {
    let mut rt = demo_runtime();
    support::settle(&mut rt);
    let ts = newest_ts(&rt);
    let row = |rt: &Runtime<State>| info(rt, &format!("line-{ts}")).expect("the row").rect;
    let sent = row(&rt);
    sending(&mut rt);
    let mark = |rt: &Runtime<State>| {
        info(rt, &format!("sending-{ts}"))
            .expect("the mark")
            .opacity
    };
    assert!(
        nodes(&rt, Role::Article)
            .iter()
            .any(|n| n.label().is_some_and(|l| l.contains(". sending")))
    );
    for _ in 0..10 {
        step(&mut rt, 0.05);
    }
    assert!(mark(&rt) < 0.01, "shown after half a second");
    for _ in 0..30 {
        step(&mut rt, 0.05);
    }
    assert!(mark(&rt) > 0.5, "not shown after two seconds");
    assert_eq!(row(&rt), sent, "the mark moved the row");
    rt.state.edit_view(|v| {
        Arc::make_mut(v.messages.last_mut().unwrap()).send_state = SendState::Sent;
    });
    rt.invalidate();
    support::settle(&mut rt);
    assert!(!has_key(&rt, &format!("sending-{ts}")));
}

#[test]
fn the_buttons_of_a_failed_message_name_the_conversation() {
    let mut rt = demo_runtime();
    rt.state.edit_view(|v| {
        let m = Arc::make_mut(v.messages.last_mut().expect("a message"));
        m.is_own = true;
        m.send_state = SendState::Failed;
        m.local_id = Some(7);
    });
    rt.invalidate();
    support::settle(&mut rt);
    let title = rt.state.view_state().channel_title.clone();
    for verb in ["Retry", "Remove"] {
        let name = format!("{verb} message to {title}");
        assert!(named(&rt, Role::Button, &name), "no {name}");
    }
}
