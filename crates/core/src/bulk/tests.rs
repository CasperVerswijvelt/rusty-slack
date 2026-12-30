use super::*;
use crate::view::ChannelKind;
use crate::view_sidebar::{Show, Sort};

fn row(id: &str, name: &str, starred: bool) -> ChannelRow {
    ChannelRow {
        peer: None,
        id: id.into(),
        name: name.into(),
        kind: ChannelKind::Channel,
        unread: false,
        mentions: 0,
        avatar: None,
        has_draft: false,
        last_activity: None,
        member_count: 0,
        muted: false,
        presence: None,
        out_of_sight: false,
        starred,
        status: None,
        a11y_label: String::new(),
        general: false,
        second_name: String::new(),
        search_name: String::new(),
        last_message: String::new(),
        aliases: Vec::new(),
        home: SectionKind::Channels,
        vip: false,
        vip_can_change: false,
        lifted_from: None,
    }
}

fn section(id: &str, kind: SectionKind, rows: Vec<ChannelRow>) -> SidebarSection {
    SidebarSection {
        title: id.to_uppercase(),
        rows,
        id: id.into(),
        kind,
        collapsed: false,
        show: None,
        effective_show: Show::All,
        can_rename: false,
        can_delete: false,
        emoji: None,
        sort: None,
        effective_sort: Sort::Alphabetical,
        can_move_up: false,
        can_move_down: false,
    }
}

/// Starred (s), a custom section (p, and `both` which Channels lists too), Channels (a, b).
fn sidebar() -> Vec<SidebarSection> {
    vec![
        section("stars", SectionKind::Starred, vec![row("S", "star", true)]),
        section(
            "proj",
            SectionKind::Custom,
            vec![row("P", "project-x", false), row("BOTH", "both", false)],
        ),
        section("pending:1", SectionKind::Custom, vec![]),
        section(
            "chan",
            SectionKind::Channels,
            vec![
                row("A", "alpha", false),
                row("BOTH", "both", false),
                row("B", "beta", false),
            ],
        ),
    ]
}

fn ids(sections: &[SidebarSection], query: &str) -> Vec<String> {
    bulk_entries(sections, query)
        .iter()
        .map(|e| sections[e.section].rows[e.row].id.clone())
        .collect()
}

fn checked(ids: &[&str]) -> BulkSelection {
    let mut sel = BulkSelection::default();
    for id in ids {
        sel.toggle(id);
    }
    sel
}

fn strings(ids: &[&str]) -> Vec<String> {
    ids.iter().map(|s| s.to_string()).collect()
}

#[test]
fn lists_every_conversation_once_in_sidebar_order() {
    let mut s = sidebar();
    s[3].collapsed = true;
    s[3].rows[0].out_of_sight = true;
    assert_eq!(ids(&s, ""), ["S", "P", "BOTH", "A", "B"]);
}

#[test]
fn the_filter_matches_any_name_in_any_case() {
    let mut s = sidebar();
    s[3].rows[0].aliases = strings(&["Zed Smith"]);
    assert_eq!(ids(&s, "PROJ"), ["P"]);
    assert_eq!(ids(&s, "zed"), ["A"]);
    assert!(ids(&s, "nothing").is_empty());
}

#[test]
fn a_checked_one_stays_checked_while_filtered_out() {
    let s = sidebar();
    let mut sel = checked(&["B", "P"]);
    assert_eq!(ids(&s, "alpha"), ["A"]);
    assert_eq!(sel.ids(&s), ["P", "B"]);
    sel.toggle("P");
    assert!(!sel.contains("P"));
    assert_eq!(sel.ids(&s), ["B"]);
}

#[test]
fn a_gone_conversation_is_not_counted() {
    assert_eq!(checked(&["A", "GONE"]).ids(&sidebar()), ["A"]);
}

#[test]
fn a_move_sends_one_command_without_those_already_there() {
    let s = sidebar();
    let sel = checked(&["S", "P", "A", "BOTH"]);
    assert_eq!(
        sel.command(&s, &BulkTarget::Section("proj".into())),
        Some(Command::MoveToSection {
            channels: strings(&["S", "A"]),
            section: "proj".into()
        })
    );
    assert_eq!(
        sel.command(&s, &BulkTarget::Starred),
        Some(Command::SetStarred {
            channels: strings(&["P", "BOTH", "A"]),
            starred: true
        })
    );
    assert_eq!(
        sel.command(&s, &BulkTarget::Home),
        Some(Command::MoveHome {
            channels: strings(&["S", "P", "BOTH"])
        })
    );
}

#[test]
fn nothing_to_move_sends_nothing() {
    let s = sidebar();
    assert_eq!(
        BulkSelection::default().command(&s, &BulkTarget::Home),
        None
    );
    assert_eq!(checked(&["A"]).command(&s, &BulkTarget::Home), None);
    assert_eq!(checked(&["S"]).command(&s, &BulkTarget::Starred), None);
}

#[test]
fn only_custom_sections_with_an_id_are_targets() {
    assert_eq!(
        bulk_sections(&sidebar()),
        [("proj".to_string(), "PROJ".to_string())]
    );
}
