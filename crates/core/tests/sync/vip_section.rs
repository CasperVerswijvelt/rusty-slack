//! "VIP unreads": which rows the sidebar lifts into its first section, and for how long.

use crate::notify_support::*;
use serde_json::json;
use slack_api::{Event, Message};
use slack_core::*;

const VIP: &str = "VIP unreads";

/// Ann (U1) is a VIP.
async fn ann() -> Run {
    start(Shared::with_boot(&[("vip_users", json!("U1"))])).await
}

/// The ids of the rows of the section titled `title`; empty without it.
fn rows<'a>(v: &'a ViewState, title: &str) -> Vec<&'a str> {
    let section = v.sections.iter().find(|s| s.title == title);
    section.map_or_else(Vec::new, |s| s.rows.iter().map(|r| r.id.as_str()).collect())
}

fn titles(v: &ViewState) -> Vec<&str> {
    v.sections.iter().map(|s| s.title.as_str()).collect()
}

async fn lifted(r: &Run, want: &[&str]) {
    r.until(|v| rows(v, VIP) == want).await;
}

fn read(r: &Run, channel: &str) {
    r.send(Command::MarkRead {
        channel: channel.into(),
    });
}

/// Waits for `channel` to be read, wherever its row is.
async fn read_done(r: &Run, channel: &str) {
    r.until(|v| {
        let mut rows = v.sections.iter().flat_map(|s| &s.rows);
        rows.any(|r| r.id == channel && !r.unread)
    })
    .await;
    r.settle().await;
}

fn hold(r: &Run, held: bool) {
    r.send(Command::Vip(VipCommand::SetSidebarHeld(held)));
}

#[tokio::test(start_paused = true)]
async fn an_unread_vip_dm_is_in_the_section_and_no_other() {
    let r = ann().await;
    let before = r.core.view();
    assert_eq!(titles(&before), ["Channels", "Direct messages"]);
    r.say("D1", "U1", "hi");
    lifted(&r, &["D1"]).await;
    let v = r.core.view();
    assert_eq!(titles(&v), [VIP, "Channels", "Direct messages"]);
    assert_eq!(rows(&v, "Direct messages"), ["G1"]);
    let section = &v.sections[0];
    assert_eq!(section.kind, SectionKind::Vip);
    let row = &section.rows[0];
    let real = ("direct_messages", SectionKind::DirectMessages);
    assert_eq!(row.real_section(section), real);
    assert!(!row.out_of_sight && !row.starred);

    read(&r, "D1");
    lifted(&r, &[]).await;
    let v = r.core.view();
    assert_eq!(titles(&v), ["Channels", "Direct messages"]);
    assert_eq!(rows(&v, "Direct messages"), ["D1", "G1"]);
}

#[tokio::test(start_paused = true)]
async fn a_dm_of_someone_else_stays_in_its_section() {
    let r = start(Shared::with_boot(&[("vip_users", json!("U2"))])).await;
    r.say("D1", "U1", "hi");
    r.until(|v| v.sections.iter().flat_map(|s| &s.rows).any(|r| r.unread))
        .await;
    let v = r.core.view();
    assert_eq!(titles(&v), ["Channels", "Direct messages"]);
}

#[tokio::test(start_paused = true)]
async fn mentions_and_group_messages_by_a_vip_that_arrive_are_lifted() {
    let r = ann().await;
    r.say("C2", "U1", "plain");
    r.say_in("C2", "U1", "<@U0> in a thread", Some("1600000000.000100"));
    r.say("C2", "U1", "<!here> all");
    r.settle().await;
    assert!(rows(&r.core.view(), VIP).is_empty());
    r.say("C1", "U1", "hey <@U0>");
    lifted(&r, &["C1"]).await;
    r.say("G1", "U1", "all");
    // Newest activity first.
    lifted(&r, &["G1", "C1"]).await;
    r.say("C1", "U2", "more");
    lifted(&r, &["C1", "G1"]).await;
    let v = r.core.view();
    let real = |i: usize| v.sections[0].rows[i].real_section(&v.sections[0]).0;
    assert_eq!((real(0), real(1)), ("channels", "direct_messages"));
    // A built-in section emptied by the lift stays where it was.
    r.say("D1", "U1", "dm");
    lifted(&r, &["D1", "C1", "G1"]).await;
    let v = r.core.view();
    assert_eq!(titles(&v), [VIP, "Channels", "Direct messages"]);
    assert!(rows(&v, "Direct messages").is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_later_mention_by_someone_else_leaves_the_vips() {
    let r = ann().await;
    let mention = |ts: &str, user: &str| Event::Message {
        channel: "C1".into(),
        message: Message {
            ts: ts.into(),
            user: Some(user.into()),
            text: "<@U0>".into(),
            ..Default::default()
        },
    };
    let delete = |ts: &str| Event::MessageDeleted {
        channel: "C1".into(),
        ts: ts.into(),
    };
    r.event(mention("1700000900.000100", "U1"));
    lifted(&r, &["C1"]).await;
    r.event(mention("1700000901.000100", "U2"));
    r.say("G1", "U1", "group");
    r.say("G1", "U2", "after");
    // C1's messages are the newer ones.
    lifted(&r, &["C1", "G1"]).await;
    // Deleting the other one's changes nothing; deleting the VIP's takes the row out.
    r.event(delete("1700000901.000100"));
    r.settle().await;
    assert_eq!(rows(&r.core.view(), VIP), ["C1", "G1"]);
    r.event(delete("1700000900.000100"));
    lifted(&r, &["G1"]).await;
    // Reading clears every author's.
    read(&r, "G1");
    lifted(&r, &[]).await;
    r.say("G1", "U2", "new");
    r.settle().await;
    assert!(rows(&r.core.view(), VIP).is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_deleted_mention_leaves() {
    let r = ann().await;
    r.event(Event::Message {
        channel: "C1".into(),
        message: Message {
            ts: "1700000900.000100".into(),
            user: Some("U1".into()),
            text: "<@U0>".into(),
            ..Default::default()
        },
    });
    lifted(&r, &["C1"]).await;
    r.event(Event::MessageDeleted {
        channel: "C1".into(),
        ts: "1700000900.000100".into(),
    });
    lifted(&r, &[]).await;
}

#[tokio::test(start_paused = true)]
async fn a_muted_conversation_stays_out() {
    let s = Shared::with_boot(&[
        ("vip_users", json!("U1")),
        all(json!({ "channels": { "C1": { "muted": true }, "D1": { "muted": true } } })),
    ]);
    let r = start(s).await;
    r.say("C1", "U1", "<@U0>");
    r.say("D1", "U1", "dm");
    r.say("G1", "U1", "group");
    lifted(&r, &["G1"]).await;
}

#[tokio::test(start_paused = true)]
async fn a_held_sidebar_keeps_a_read_row() {
    let r = ann().await;
    r.say("D1", "U1", "hi");
    lifted(&r, &["D1"]).await;
    hold(&r, true);
    read(&r, "D1");
    read_done(&r, "D1").await;
    assert_eq!(rows(&r.core.view(), VIP), ["D1"]);
    hold(&r, false);
    lifted(&r, &[]).await;
}

#[tokio::test(start_paused = true)]
async fn the_open_conversation_stays_until_another_opens() {
    let r = ann().await;
    r.say("D1", "U1", "hi");
    r.say("G1", "U1", "group");
    lifted(&r, &["G1", "D1"]).await;
    r.open("D1").await;
    read(&r, "D1");
    read_done(&r, "D1").await;
    assert_eq!(rows(&r.core.view(), VIP), ["G1", "D1"]);
    r.open("G1").await;
    read(&r, "G1");
    read_done(&r, "G1").await;
    lifted(&r, &["G1"]).await;
    r.open("C2").await;
    lifted(&r, &[]).await;
    // Opened from its own section, it was never in this one.
    r.open("D1").await;
    assert!(rows(&r.core.view(), VIP).is_empty());
}

#[tokio::test(start_paused = true)]
async fn the_next_unread_step_reaches_every_one() {
    let r = ann().await;
    r.say("D1", "U1", "vip dm");
    r.say("C1", "U1", "<@U0>");
    r.say("C2", "U2", "other");
    r.say("G1", "U2", "group");
    lifted(&r, &["C1", "D1"]).await;
    let mut seen: Vec<String> = Vec::new();
    let mut at = None;
    loop {
        let v = r.core.view();
        let mut order = v.sidebar_order();
        order.retain(|t| matches!(t, NavTarget::Conversation(_)));
        let Some(next) = next_unread(&order, &v, at.as_ref(), NavDir::Down) else {
            break;
        };
        let NavTarget::Conversation(id) = next.clone() else {
            panic!("{next:?}");
        };
        r.open(&id).await;
        read(&r, &id);
        read_done(&r, &id).await;
        seen.push(id);
        at = Some(next);
    }
    assert_eq!(seen, ["C1", "D1", "C2", "G1"]);
}

#[tokio::test(start_paused = true)]
async fn removing_the_vip_gives_the_rows_back_even_when_held() {
    let mut s = Shared::with_boot(&[("vip_users", json!("U1"))]);
    s.demo = true;
    let r = start(s).await;
    r.say("D1", "U1", "hi");
    r.say("C1", "U1", "<@U0>");
    lifted(&r, &["C1", "D1"]).await;
    hold(&r, true);
    r.send(Command::Vip(VipCommand::Set {
        user: "U1".into(),
        vip: false,
    }));
    lifted(&r, &[]).await;
    let v = r.core.view();
    assert_eq!(rows(&v, "Channels"), ["C1", "C2"]);
    assert_eq!(rows(&v, "Direct messages").len(), 2);
}

#[tokio::test(start_paused = true)]
async fn the_section_is_no_part_of_arranging_or_filtering() {
    let r = ann().await;
    r.say("C2", "U1", "<@U0>");
    lifted(&r, &["C2"]).await;
    let v = r.core.view();
    let vip = &v.sections[0];
    assert!(!vip.can_move_up && !vip.can_move_down && !vip.collapsed);
    assert!(v.section_step(&vip.id, false).is_none());
    // Nothing is above the first real section.
    assert!(v.section_step("channels", true).is_none());
    let row = &vip.rows[0];
    for to in &v.sections {
        assert_eq!(drop_on(row, to, vip), None, "nothing drops on it");
    }
    // Its own section is where it comes from.
    assert_eq!(drop_on(row, vip, &v.sections[1]), None);

    // Bulk manage lists it under its own section, in that section's place.
    let entries = bulk_entries(&v.sections, "");
    let listed: Vec<(&str, &str)> = entries
        .iter()
        .map(|e| {
            let id = v.sections[e.section].rows[e.row].id.as_str();
            (id, v.sections[e.home].title.as_str())
        })
        .collect();
    assert_eq!(listed[..2], [("C2", "Channels"), ("C1", "Channels")]);

    r.send(Command::SetCollapsed {
        section: vip.id.clone(),
        collapsed: true,
    });
    r.send(Command::SetAllCollapsed(true));
    let v = r.until(|v| v.all_collapsed()).await;
    assert!(!v.sections[0].collapsed);
    r.send(Command::SetSidebarShow {
        show: Show::Mentions,
    });
    r.send(Command::SetHideMuted { hide: true });
    r.settle().await;
    let v = r.core.view();
    assert_eq!(v.sections[0].effective_show, Show::All);
    assert!(!v.sections[0].rows[0].out_of_sight);
}

/// Away from the window, the open DM of a VIP is unread and lifted, and stays once read.
#[tokio::test(start_paused = true)]
async fn an_open_dm_lifted_while_unfocused_stays_until_another_opens() {
    let r = ann().await;
    r.open("D1").await;
    r.send(Command::WindowFocus(None));
    r.say("D1", "U1", "hi");
    lifted(&r, &["D1"]).await;
    r.send(Command::WindowFocus(Some(Win::Main)));
    read(&r, "D1");
    read_done(&r, "D1").await;
    assert_eq!(rows(&r.core.view(), VIP), ["D1"]);
    r.open("C2").await;
    lifted(&r, &[]).await;
}

#[tokio::test(start_paused = true)]
async fn a_deleted_thread_parent_leaves() {
    let r = ann().await;
    let parent = |text: &str, subtype: Option<&str>| Message {
        ts: "1700000900.000100".into(),
        user: Some("U1".into()),
        text: text.into(),
        subtype: subtype.map(Into::into),
        ..Default::default()
    };
    r.event(Event::Message {
        channel: "C1".into(),
        message: parent("<@U0>", None),
    });
    lifted(&r, &["C1"]).await;
    r.event(Event::MessageChanged {
        channel: "C1".into(),
        message: parent("This message was deleted.", Some("tombstone")),
    });
    lifted(&r, &[]).await;
}
