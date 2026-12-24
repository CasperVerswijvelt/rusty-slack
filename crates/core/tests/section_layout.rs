//! How the sidebar places sections and what a drop means: the pure rules.

use slack_core::arrange::Side;
use slack_core::*;
use slack_store::{ConversationKind, ConversationRecord, SectionRecord};
use std::collections::HashSet;

struct Names;
impl NameLookup for Names {
    fn user(&self, _: &str) -> Option<String> {
        None
    }
    fn channel(&self, _: &str) -> Option<String> {
        None
    }
    fn is_bot(&self, id: &str) -> bool {
        id == "UBOT"
    }
}

/// `peer` makes it a direct message.
fn conv(id: &str, latest: &str, peer: Option<&str>) -> ConversationRecord {
    ConversationRecord {
        id: id.into(),
        name: id.to_lowercase(),
        kind: match peer {
            Some(_) => ConversationKind::Im,
            None => ConversationKind::Channel,
        },
        is_private: false,
        unread: false,
        mentions: 0,
        latest_ts: Some(latest.into()),
        dm_peer: peer.map(Into::into),
        mpim_members: vec![],
        last_read: None,
    }
}

/// C1, C2, C3, a person's D1 and D2, a bot's D9; the higher the number the newer.
fn convs() -> Vec<ConversationRecord> {
    vec![
        conv("C1", "1.0", None),
        conv("C2", "2.0", None),
        conv("C3", "3.0", None),
        conv("D1", "4.0", Some("U1")),
        conv("D2", "5.0", Some("U2")),
        conv("D9", "9.0", Some("UBOT")),
    ]
}

/// Sections linked in this order: (id, wire type, channels).
fn layout(sections: &[(&str, &str, &[&str])]) -> SidebarLayout {
    let list = sections
        .iter()
        .enumerate()
        .map(|(i, (id, kind, channels))| SectionRecord {
            id: id.to_string(),
            name: String::new(),
            emoji: String::new(),
            kind: kind.to_string(),
            next_id: sections.get(i + 1).map(|n| n.0.to_string()),
            channel_ids: channels.iter().map(|c| c.to_string()).collect(),
        });
    SidebarLayout {
        sections: Some(list.collect()),
        ..SidebarLayout::default()
    }
}

fn build(l: &SidebarLayout) -> Vec<SidebarSection> {
    sidebar(&convs(), l, None, &HashSet::new(), &Names)
}

/// "id: rows" per section.
fn drawn(l: &SidebarLayout) -> Vec<String> {
    let line = |s: &SidebarSection| {
        let rows: Vec<_> = s.rows.iter().map(|r| r.id.as_str()).collect();
        format!("{}: {}", s.id, rows.join(" "))
    };
    build(l).iter().map(line).collect()
}

fn order(keys: &[&str]) -> Vec<String> {
    keys.iter().map(|k| k.to_string()).collect()
}

#[test]
fn a_channel_in_two_sections_keeps_its_slot_after_a_reorder() {
    let mut l = layout(&[
        ("LA", "standard", &["C1", "C2"]),
        ("LB", "standard", &["C2", "C3"]),
    ]);
    l.order = order(&["LB", "LA", "channels", "direct_messages", "apps"]);
    assert_eq!(drawn(&l)[..2], ["LB: C3", "LA: C1 C2"]);
}

#[test]
fn two_sections_with_one_key_both_stay() {
    let mut l = layout(&[
        ("LC1", "channels", &["C1"]),
        ("LA", "standard", &["C2"]),
        ("LC2", "channels", &["C3"]),
    ]);
    l.order = order(&["LA", "channels"]);
    assert_eq!(
        drawn(&l)[..3],
        ["LA: C2", "LC1: C1", "LC2: C3"],
        "in Slack's order beside each other"
    );
    let s = build(&l);
    let ends: Vec<_> = s.iter().map(|s| (s.can_move_up, s.can_move_down)).collect();
    // LC1, LC2 move as one; D1 and D2, then D9 follow.
    assert_eq!(ends[..3], [(false, true), (true, true), (true, true)]);
    assert_eq!(ends[4], (true, false));
}

#[test]
fn own_sort_wins_and_direct_messages_stay_recent_without_one() {
    let mut l = layout(&[
        ("LA", "standard", &["C1", "C2"]),
        ("LC", "channels", &[]),
        ("LD", "direct_messages", &[]),
    ]);
    l.sort = Sort::Recent;
    l.section_sort.insert("LA".into(), Sort::Alphabetical);
    assert_eq!(drawn(&l)[..3], ["LA: C1 C2", "LC: C3", "LD: D2 D1"]);
    l.sort = Sort::Alphabetical;
    l.section_sort.insert("LA".into(), Sort::Recent);
    assert_eq!(drawn(&l)[..3], ["LA: C2 C1", "LC: C3", "LD: D2 D1"]);
    let dms = build(&l).remove(2);
    assert_eq!((dms.sort, dms.effective_sort), (None, Sort::Recent));
    // A built-in's sort is kept by its fixed name.
    l.section_sort
        .insert("direct_messages".into(), Sort::Alphabetical);
    assert_eq!(drawn(&l)[2], "LD: D1 D2");
}

#[test]
fn a_step_goes_past_the_next_shown_section() {
    // Starred is empty, so not shown.
    let l = layout(&[
        ("LA", "standard", &["C1"]),
        ("LS", "stars", &[]),
        ("LC", "channels", &[]),
        ("LD", "direct_messages", &[]),
    ]);
    let v = ViewState {
        sections: build(&l),
        ..ViewState::default()
    };
    let step = |section: &str, anchor: &str, side| {
        Some(Command::MoveSection {
            section: section.into(),
            anchor: anchor.into(),
            side,
        })
    };
    assert_eq!(v.section_step("LC", true), step("LC", "LA", Side::Before));
    assert_eq!(v.section_step("LA", false), step("LA", "LC", Side::After));
    assert_eq!(v.section_step("LA", true), None);
    assert_eq!(v.section_step("recent_apps", false), None);
    assert_eq!(v.section_step("gone", true), None);
    for s in &v.sections {
        assert_eq!(s.can_move_up, v.section_step(&s.id, true).is_some());
        assert_eq!(s.can_move_down, v.section_step(&s.id, false).is_some());
    }
}

#[test]
fn drops_choose_a_section_or_nothing() {
    use SectionKind::{Apps, Channels, Custom, DirectMessages, Other, Starred};
    let s = build(&layout(&[
        ("LS", "stars", &["C1"]),
        ("LA", "standard", &["C2", "D2"]),
        ("LC", "channels", &[]),
        ("LD", "direct_messages", &[]),
    ]));
    let row = |id: &str| {
        let mut rows = s.iter().flat_map(|s| &s.rows);
        rows.find(|r| r.id == id).unwrap()
    };
    let homes: Vec<_> = ["C1", "D1", "D9"].map(|id| row(id).home).into();
    assert_eq!(homes, [Channels, DirectMessages, Apps]);
    let at = |id: &str, kind| SidebarSection {
        id: id.into(),
        kind,
        ..s[0].clone()
    };
    let (star, home) = (Some(SectionDrop::Star), Some(SectionDrop::Home));
    let into = |id: &str| Some(SectionDrop::Into(id.into()));
    let (starred, custom, other) = (at("LS", Starred), at("LA", Custom), at("LX", Other));
    let (channels, dms) = (at("LC", Channels), at("LD", DirectMessages));
    let apps = at("recent_apps", Apps);
    let table = [
        // A channel.
        ("C3", &channels, &starred, star.clone()),
        ("C3", &channels, &custom, into("LA")),
        ("C3", &channels, &channels, None),
        ("C2", &custom, &channels, home.clone()),
        ("C2", &custom, &custom, None),
        ("C2", &custom, &dms, None),
        ("C2", &custom, &apps, None),
        ("C2", &custom, &other, None),
        ("C1", &starred, &channels, home.clone()),
        ("C1", &starred, &custom, into("LA")),
        ("C1", &starred, &starred, None),
        // A person, a bot.
        ("D2", &custom, &dms, home.clone()),
        ("D2", &custom, &channels, None),
        ("D2", &custom, &apps, None),
        ("D9", &custom, &apps, home.clone()),
        ("D9", &custom, &dms, None),
        // Out of a section Slack made; into one that waits for its id.
        ("C3", &other, &channels, home),
        ("C3", &channels, &at("pending:1", Custom), None),
        // Another section of the same built-in kind.
        ("C3", &channels, &at("LC2", Channels), None),
        ("C1", &starred, &at("LS2", Starred), None),
    ];
    for (id, from, to, want) in table {
        assert_eq!(drop_on(row(id), from, to), want, "{id} to {}", to.id);
    }
    let channels = || vec!["C1".to_string()];
    assert_eq!(
        SectionDrop::Star.command(channels()),
        Command::SetStarred {
            channels: channels(),
            starred: true
        }
    );
    assert_eq!(
        SectionDrop::Home.command(channels()),
        Command::MoveHome {
            channels: channels()
        }
    );
}
