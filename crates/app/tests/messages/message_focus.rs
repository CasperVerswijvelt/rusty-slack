//! The focused message for a screen reader and the keyboard: reader focus, Tab into the row
//! and the row's named actions.

use crate::support;
use rune::a11y::{Action, ActionData, ActionRequest, Node, NodeId, Role, TreeId};
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::Doc;
use std::sync::Arc;
use support::{demo_runtime_keys, has_key, press, settle, wait};

fn channel() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    rt.click("CDEMORND");
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMORND")
    });
    rt
}

fn key(rt: &mut Runtime<State>, key: Key, mods: Mods) {
    press(rt, key, mods);
    settle(rt);
}

/// The node the screen reader is on.
fn reader(rt: &Runtime<State>) -> (NodeId, Node) {
    let tree = rt.accessibility_tree();
    let found = tree.nodes.into_iter().find(|(id, _)| *id == tree.focus);
    found.expect("the reader focus")
}

fn on_message(rt: &Runtime<State>) -> bool {
    let (_, node) = reader(rt);
    node.role() == Role::Article && node.label().is_some_and(|l| !l.is_empty())
}

fn action_names(node: &Node) -> Vec<String> {
    let actions = node.custom_actions().iter();
    actions.map(|a| a.description.to_string()).collect()
}

/// Runs the action named `name` of node `id`, as a screen reader does.
fn run(rt: &mut Runtime<State>, (id, node): (NodeId, Node), name: &str) {
    let action = node
        .custom_actions()
        .iter()
        .find(|a| &*a.description == name)
        .unwrap_or_else(|| panic!("no action {name}: {:?}", action_names(&node)));
    assert!(rt.core_mut().a11y_action(&ActionRequest {
        action: Action::CustomAction,
        target_tree: TreeId::ROOT,
        target_node: id,
        data: Some(ActionData::CustomAction(action.id)),
    }));
    rt.frame(1.0 / 60.0);
    settle(rt);
}

/// The newest message of the channel is one of yours, or is not.
fn own_newest(rt: &mut Runtime<State>, own: bool) -> String {
    let mut ts = String::new();
    rt.state.edit_view(|v| {
        let m = Arc::make_mut(v.messages.last_mut().unwrap());
        m.is_own = own;
        m.edit_doc = own.then(|| Doc::from_mrkdwn("my words"));
        ts = m.ts.clone();
    });
    rt.invalidate();
    settle(rt);
    ts
}

fn focused_path(rt: &Runtime<State>) -> String {
    let found = rt.elements().into_iter().find(|e| e.focused);
    found.map(|e| e.path.to_string()).unwrap_or_default()
}

#[test]
fn the_reader_is_on_the_focused_message_and_follows_up() {
    let mut rt = channel();
    assert!(!on_message(&rt));
    key(&mut rt, Key::Up, Mods::SHIFT);
    assert!(on_message(&rt), "{:?}", reader(&rt).1);
    assert!(has_key(&rt, "focus-bar"));
    let newest = reader(&rt).0;
    key(&mut rt, Key::Up, Mods::NONE);
    assert!(on_message(&rt));
    assert_ne!(reader(&rt).0, newest);
    key(&mut rt, Key::Escape, Mods::NONE);
    assert_eq!(rt.state.focused_message(), None);
    assert!(!on_message(&rt));
    assert!(!has_key(&rt, "focus-bar"));
}

#[test]
fn tab_goes_into_the_focused_row_and_shift_tab_to_the_composer() {
    let mut rt = channel();
    key(&mut rt, Key::Up, Mods::SHIFT);
    let ts = rt.state.focused_message().unwrap().to_string();
    key(&mut rt, Key::Tab, Mods::NONE);
    let path = focused_path(&rt);
    assert!(path.contains(&format!("actions-{ts}")), "{path}");
    assert_eq!(reader(&rt).1.role(), Role::Button, "the real focus is read");
    assert_eq!(rt.state.focused_message(), Some(ts.as_str()));
    // Tab is the usual one inside the row.
    key(&mut rt, Key::Tab, Mods::NONE);
    assert_ne!(focused_path(&rt), path);
    assert_eq!(rt.state.focused_message(), Some(ts.as_str()));
    // Out of the row, to a place that is not the composer: the message is let go.
    key(&mut rt, Key::Function(6), Mods::SHIFT);
    assert!(!rt.state.composer_focused());
    assert_eq!(rt.state.focused_message(), None);
    assert!(!has_key(&rt, "focus-bar"));

    let mut rt = channel();
    key(&mut rt, Key::Up, Mods::SHIFT);
    // Past the search field, which hides a message focus anyway, to the rail.
    key(&mut rt, Key::Function(6), Mods::NONE);
    key(&mut rt, Key::Function(6), Mods::NONE);
    assert!(!rt.state.composer_focused());
    assert_eq!(rt.state.focused_message(), None, "F6 from the message");

    let mut rt = channel();
    key(&mut rt, Key::Up, Mods::SHIFT);
    key(&mut rt, Key::Tab, Mods::SHIFT);
    assert!(rt.state.composer_focused());
    assert_eq!(rt.state.focused_message(), None);
}

#[test]
fn a_row_action_does_what_its_key_does_and_only_applying_ones_are_offered() {
    let mut rt = channel();
    own_newest(&mut rt, false);
    key(&mut rt, Key::Up, Mods::SHIFT);
    let names = action_names(&reader(&rt).1);
    for name in [
        "Reply in thread",
        "Add reaction",
        "Save for later",
        "Mark unread",
    ] {
        assert!(names.iter().any(|n| n == name), "{name}: {names:?}");
    }
    assert!(
        !names
            .iter()
            .any(|n| n == "Edit message" || n == "Delete message")
    );
    let ts = own_newest(&mut rt, true);
    let node = reader(&rt);
    assert!(action_names(&node.1).iter().any(|n| n == "Edit message"));
    run(&mut rt, node.clone(), "Delete message");
    assert!(has_key(&rt, "delete-confirm"));
    key(&mut rt, Key::Escape, Mods::NONE);

    key(&mut rt, Key::Up, Mods::SHIFT);
    let node = reader(&rt);
    run(&mut rt, node, "Reply in thread");
    wait(&mut rt, "the thread", |s| {
        let thread = s.view_state().thread.as_ref();
        thread.is_some_and(|t| t.root_ts == ts)
    });
    key(&mut rt, Key::Up, Mods::SHIFT);
    assert!(on_message(&rt), "in the thread pane");
    let names = action_names(&reader(&rt).1);
    assert!(names.iter().any(|n| n == "Add reaction"), "{names:?}");
    assert!(
        !names
            .iter()
            .any(|n| n == "Reply in thread" || n == "Mark unread")
    );
}

#[test]
fn every_drawn_row_has_actions_while_a_reader_listens() {
    let with_actions = |rt: &Runtime<State>| {
        let nodes = rt.accessibility_tree().nodes;
        let articles = nodes.iter().filter(|(_, n)| n.role() == Role::Article);
        let acting = articles
            .clone()
            .filter(|(_, n)| !n.custom_actions().is_empty());
        (acting.count(), articles.count())
    };
    let mut rt = channel();
    assert_eq!(with_actions(&rt).0, 0);
    key(&mut rt, Key::Up, Mods::SHIFT);
    assert_eq!(with_actions(&rt).0, 1, "the focused row only");
    rt.state.reader_listening = true;
    rt.invalidate();
    settle(&mut rt);
    let (acting, articles) = with_actions(&rt);
    assert!(articles > 1 && acting == articles, "{acting} of {articles}");
}
