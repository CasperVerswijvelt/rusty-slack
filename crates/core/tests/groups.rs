//! Group mentions and the group dialog (T4). A fake source and a channel-fed gateway; paused
//! tokio time, no network.

mod details_support;

use details_support::*;
use slack_api::{Event, Message, UserGroup};
use slack_core::*;
use std::sync::atomic::Ordering;

fn group(handle: &str, users: &[&str], count: u32) -> UserGroup {
    UserGroup {
        id: "S1".into(),
        handle: handle.into(),
        name: "Engineering".into(),
        description: "Builds it".into(),
        user_count: count,
        users: users.iter().map(|u| u.to_string()).collect(),
    }
}

struct Lookup;

impl NameLookup for Lookup {
    fn user(&self, _: &str) -> Option<String> {
        None
    }
    fn channel(&self, _: &str) -> Option<String> {
        None
    }
    fn group(&self, id: &str) -> Option<(String, bool)> {
        match id {
            "S1" => Some(("eng".into(), false)),
            "S2" => Some(("mine".into(), true)),
            _ => None,
        }
    }
}

fn mention(text: &str) -> Vec<(String, String, bool)> {
    parse_mrkdwn(text, &Lookup)
        .into_iter()
        .filter_map(|s| match s {
            Span::GroupMention {
                id, name, is_self, ..
            } => Some((id, name, is_self)),
            _ => None,
        })
        .collect()
}

#[test]
fn every_token_form_is_a_mention() {
    let one = |id: &str, name: &str, mine| vec![(id.to_string(), name.to_string(), mine)];
    assert_eq!(mention("<!subteam^S1|@old>"), one("S1", "eng", false));
    assert_eq!(mention("<!subteam^S1>"), one("S1", "eng", false));
    assert_eq!(mention("*<!subteam^S2>*"), one("S2", "mine", true));
    assert_eq!(mention("<!subteam^S9|@ops>"), one("S9", "ops", false));
    assert_eq!(mention("<!subteam^S9>"), one("S9", "group", false));
}

#[test]
fn a_mention_in_code_stays_text() {
    assert!(mention("`<!subteam^S1>`").is_empty());
    assert!(mention("```<!subteam^S1>```").is_empty());
}

#[test]
fn a_group_link_routes_to_the_group_and_is_a_mention_link() {
    assert!(is_mention_link(&group_link("S1")));
    assert_eq!(
        route_link(&group_link("S1"), &[], 0),
        LinkRoute::Group("S1".into())
    );
}

async fn open(s: Shared) -> Run {
    let r = start(s).await;
    r.send(Command::OpenChannel("C2".into()));
    r.until(|v| v.selected.as_deref() == Some("C2")).await;
    r.settle().await;
    r
}

fn with(g: UserGroup) -> Shared {
    let s = Shared::plain();
    *s.groups.lock().unwrap() = vec![g];
    s
}

async fn dialog(r: &Run) -> GroupView {
    r.send(Command::OpenGroup { id: "S1".into() });
    r.settle().await;
    r.core.view().group.clone().expect("a group dialog")
}

fn names(g: &GroupView) -> Vec<String> {
    match &g.members {
        Loadable::Ready(rows) => rows.iter().map(|r| r.user.clone()).collect(),
        other => panic!("members not ready: {other:?}"),
    }
}

fn mentioned_names(v: &ViewState) -> Vec<String> {
    (v.messages.iter().flat_map(|m| m.spans.iter()))
        .filter_map(|s| match s {
            Span::GroupMention { name, .. } => Some(name.clone()),
            _ => None,
        })
        .collect()
}

#[tokio::test(start_paused = true)]
async fn a_changed_handle_redraws() {
    let r = open(with(group("eng", &["U1"], 1))).await;
    r.event(Event::Message {
        channel: "C2".into(),
        message: Message {
            ts: "1796000000.000100".into(),
            user: Some("U1".into()),
            text: "ping <!subteam^S1>".into(),
            ..Default::default()
        },
    });
    r.until(|v| mentioned_names(v) == ["eng"]).await;
    *r.s.groups.lock().unwrap() = vec![group("builders", &["U1"], 1)];
    r.event(Event::SubteamChanged);
    r.until(|v| mentioned_names(v) == ["builders"]).await;
}

#[tokio::test(start_paused = true)]
async fn the_dialog_shows_the_group_and_its_members() {
    let r = open(with(group("eng", &["U2", "U0"], 2))).await;
    let g = dialog(&r).await;
    assert_eq!((g.name.as_str(), g.gone), ("Engineering", false));
    assert_eq!(g.line, "@eng \u{b7} 2 members");
    assert_eq!(g.description, "Builds it");
    assert_eq!(names(&g), [ME, "U2"]);
    assert_eq!(r.s.group_member_calls.load(Ordering::SeqCst), 0);
    r.send(Command::CloseGroup);
    r.until(|v| v.group.is_none()).await;
}

#[tokio::test(start_paused = true)]
async fn an_unknown_group_says_so() {
    let r = open(Shared::plain()).await;
    let g = dialog(&r).await;
    assert!(g.gone);
}

#[tokio::test(start_paused = true)]
async fn a_short_list_is_read_again() {
    let s = with(group("eng", &["U1"], 2));
    *s.group_members.lock().unwrap() = Some(vec!["U1".into(), "U2".into()]);
    let r = open(s).await;
    assert_eq!(names(&dialog(&r).await), ["U1", "U2"]);
    assert_eq!(r.s.group_member_calls.load(Ordering::SeqCst), 1);
}

#[tokio::test(start_paused = true)]
async fn a_failed_read_keeps_the_known_members() {
    let r = open(with(group("eng", &["U1"], 2))).await;
    let g = dialog(&r).await;
    assert_eq!(names(&g), ["U1"]);
    assert!(g.error.is_some());
}

#[tokio::test(start_paused = true)]
async fn a_failed_read_with_nothing_known_says_so() {
    let r = open(with(group("eng", &[], 2))).await;
    let g = dialog(&r).await;
    assert!(matches!(g.members, Loadable::Failed(_)));
}

#[tokio::test(start_paused = true)]
async fn names_are_looked_up_fifty_at_a_time() {
    let ids: Vec<String> = (100..220).map(|i| format!("U{i}")).collect();
    let all: Vec<&str> = ids.iter().map(String::as_str).collect();
    let r = open(with(group("eng", &all, 120))).await;
    let asked = |r: &Run| {
        let calls = r.s.user_calls.lock().unwrap();
        calls.iter().filter(|id| ids.contains(id)).count()
    };
    dialog(&r).await;
    // The lookups are paced.
    let looked_up = || tokio::time::sleep(std::time::Duration::from_secs(60));
    looked_up().await;
    let g = r.core.view().group.clone().unwrap();
    assert_eq!((names(&g).len(), g.more, asked(&r)), (50, 70, 50));
    for (shown, left) in [(100, 20), (120, 0)] {
        r.send(Command::MoreGroupMembers);
        looked_up().await;
        let g = r.core.view().group.clone().unwrap();
        assert_eq!((names(&g).len(), g.more, asked(&r)), (shown, left, shown));
    }
}

#[tokio::test(start_paused = true)]
async fn a_list_that_could_not_load_is_not_a_deleted_group() {
    let s = with(group("eng", &["U1"], 1));
    s.fail_groups.store(true, Ordering::SeqCst);
    let r = open(s).await;
    let g = dialog(&r).await;
    assert!(!g.gone);
    assert!(matches!(g.members, Loadable::Failed(_)), "{:?}", g.members);
    // Try again loads it.
    r.s.fail_groups.store(false, Ordering::SeqCst);
    let g = dialog(&r).await;
    assert_eq!(names(&g), ["U1"]);
}

#[tokio::test(start_paused = true)]
async fn names_and_descriptions_are_unescaped() {
    let mut g = group("eng", &["U1"], 1);
    g.name = "R&amp;D".into();
    g.description = "a &lt; b".into();
    let r = open(with(g)).await;
    let g = dialog(&r).await;
    assert_eq!((g.name.as_str(), g.description.as_str()), ("R&D", "a < b"));
}
