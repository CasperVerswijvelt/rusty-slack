//! What a screen reader finds in the sidebar and the channel header.

use crate::support;

use rune::Runtime;
use rune::a11y::{Node, NodeId, Role};
use rusty_slack::ui::State;
use support::{demo_runtime, info, wait_synced};

fn find(tree: &[(NodeId, Node)], role: Role, name: &str) -> Option<NodeId> {
    let found = tree
        .iter()
        .find(|(_, n)| n.role() == role && n.label() == Some(name));
    found.map(|(id, _)| *id)
}

/// Every node under `id`.
fn under(tree: &[(NodeId, Node)], id: NodeId) -> Vec<(NodeId, Node)> {
    let node = tree.iter().find(|(i, _)| *i == id).expect("a node");
    let children = node.1.children().iter();
    children
        .flat_map(|c| {
            let mut out: Vec<_> = tree.iter().filter(|(i, _)| i == c).cloned().collect();
            out.extend(under(tree, *c));
            out
        })
        .collect()
}

fn ready() -> Runtime<State> {
    let mut rt = demo_runtime();
    wait_synced(&mut rt);
    rt
}

#[test]
fn the_sidebar_is_a_named_list_with_its_sections_as_groups() {
    let rt = ready();
    let tree = rt.accessibility_tree().nodes;
    let list = find(&tree, Role::List, "Conversations").expect("the list");
    let inside = under(&tree, list);
    let sections = &rt.state.view_state().sections;
    assert!(sections.len() > 1);
    for sec in sections
        .iter()
        .filter(|s| !s.rows.is_empty() && !s.collapsed)
    {
        let group = find(&inside, Role::Group, &sec.title)
            .unwrap_or_else(|| panic!("no group {}", sec.title));
        let rows = under(&tree, group);
        let first = sec.rows[0].spoken_label(false);
        assert!(
            find(&rows, Role::Button, &first).is_some(),
            "{first} is not in {}",
            sec.title
        );
    }
}

#[test]
fn the_headers_name_button_starts_with_the_name_it_shows() {
    let rt = ready();
    let title = rt
        .state
        .view_state()
        .header()
        .expect("a header")
        .title
        .clone();
    let name = info(&rt, "header-name")
        .and_then(|e| e.label)
        .expect("a name");
    assert!(name.starts_with(&title), "{name:?}");
    assert!(name.contains("conversation details"), "{name:?}");
}
