//! The member check before a send (T6): when the list is read, who is asked about, and the
//! invite. A fake source and a channel-fed gateway; paused tokio time, no network.

mod details_support;

use details_support::*;
use slack_api::{Event, GatewayEvent};
use slack_core::*;
use slack_store::{Store, UserRecord};
use std::sync::atomic::Ordering;
use std::time::Duration;

fn mention(ids: &[&str]) -> Doc {
    let line = ids
        .iter()
        .map(|id| Inline::User(id.to_string(), Style::default()))
        .collect();
    Doc {
        blocks: vec![DocBlock::Paragraph(line)],
    }
}

/// U5 is not in the channel; neither are a bot, a deactivated account and Slackbot.
fn people() -> Store {
    let store = Store::open_in_memory().unwrap();
    let person = |id: &str, name: &str, is_bot, deleted| UserRecord {
        id: id.into(),
        name: name.to_lowercase(),
        display_name: name.into(),
        is_bot,
        deleted,
        ..Default::default()
    };
    store
        .put_users(&[
            person("U5", "Ed", false, false),
            person("U6", "Flo", false, false),
            person("U3", "Cy", false, false),
            person("UB", "Robo", true, false),
            person("UD", "Gone", false, true),
            person("USLACKBOT", "Slackbot", false, false),
        ])
        .unwrap();
    store
}

async fn open(s: Shared, count: u64) -> Run {
    let r = start_with(s, people()).await;
    r.send(Command::OpenChannel("C2".into()));
    r.until(|v| {
        v.audiences
            .get("C2")
            .is_some_and(|a| a.members as u64 == count)
    })
    .await;
    r.settle().await;
    r
}

const PEOPLE: [&str; 8] = ["U5", "U6", "U3", ME, "UB", "UD", "USLACKBOT", "UNOBODY"];

async fn check(r: &Run) {
    r.send(Command::CheckMembers {
        conversation: "C2".into(),
        people: PEOPLE.map(String::from).to_vec(),
    });
    r.settle().await;
}

fn calls(r: &Run) -> usize {
    r.s.member_calls.load(Ordering::SeqCst)
}

fn asked(r: &Run, ids: &[&str]) -> Vec<String> {
    let ask = r.core.view().absent_ask("C2", &mention(ids));
    (ask.into_iter().flat_map(|a| a.people))
        .map(|p| p.name)
        .collect()
}

#[tokio::test(start_paused = true)]
async fn two_absent_people_are_named_and_others_skipped() {
    let r = open(Shared::plain(), 5).await;
    check(&r).await;
    let all = [
        "U5",
        "U6",
        "U3",
        ME,
        "UB",
        "UD",
        "USLACKBOT",
        "UNOBODY",
        "U5",
    ];
    assert_eq!(asked(&r, &all), ["Ed", "Flo"]);
    let ask = r.core.view().absent_ask("C2", &mention(&["U5"])).unwrap();
    assert!(ask.can_invite);
    // The members are not looked up for the check (U1 made the channel).
    let looked_up = r.s.user_calls.lock().unwrap().clone();
    assert!(
        !looked_up
            .iter()
            .any(|id| ["U2", "U4"].contains(&id.as_str()))
    );
}

#[tokio::test(start_paused = true)]
async fn a_dm_has_no_check() {
    let r = open(Shared::plain(), 5).await;
    r.send(Command::OpenChannel("D1".into()));
    r.until(|v| v.selected.as_deref() == Some("D1")).await;
    r.send(Command::CheckMembers {
        conversation: "D1".into(),
        people: vec!["U5".into()],
    });
    r.settle().await;
    assert_eq!(calls(&r), 0);
    assert_eq!(r.core.view().absent_ask("D1", &mention(&["U5"])), None);
}

#[tokio::test(start_paused = true)]
async fn an_unasked_or_stale_list_sends_at_once() {
    let r = open(Shared::plain(), 5).await;
    assert_eq!(calls(&r), 0, "no list call without a mention");
    assert!(asked(&r, &["U5"]).is_empty());
    check(&r).await;
    check(&r).await;
    assert_eq!(calls(&r), 1, "once within 5 minutes");
    tokio::time::sleep(Duration::from_secs(301)).await;
    assert!(asked(&r, &["U5"]).is_empty(), "stale");
    check(&r).await;
    assert_eq!(calls(&r), 2);
    assert_eq!(asked(&r, &["U5"]), ["Ed"]);
}

#[tokio::test(start_paused = true)]
async fn a_large_or_unknown_channel_is_not_read() {
    for count in [501, 0] {
        let s = Shared::plain();
        s.info_mut("C2", |i| i.num_members = Some(count));
        let r = start_with(s, people()).await;
        r.send(Command::OpenChannel("C2".into()));
        r.settle().await;
        check(&r).await;
        assert_eq!(calls(&r), 0, "count {count}");
        assert!(asked(&r, &["U5"]).is_empty());
    }
}

#[tokio::test(start_paused = true)]
async fn a_list_over_five_pages_is_not_trusted() {
    let s = Shared::plain();
    *s.member_pages.lock().unwrap() = (0..7).map(|i| vec![format!("U{}", 20 + i)]).collect();
    let r = open(s, 5).await;
    check(&r).await;
    assert_eq!(calls(&r), 5);
    assert!(asked(&r, &["U5"]).is_empty());
}

#[tokio::test(start_paused = true)]
async fn joins_and_leaves_keep_the_list_right() {
    let r = open(Shared::plain(), 5).await;
    check(&r).await;
    r.event(Event::MemberJoined {
        channel: "C2".into(),
        user: "U5".into(),
    });
    r.event(Event::MemberLeft {
        channel: "C2".into(),
        user: "U3".into(),
    });
    r.settle().await;
    assert_eq!(asked(&r, &["U5", "U3"]), ["Cy"]);
}

#[tokio::test(start_paused = true)]
async fn a_load_crossed_by_a_join_is_dropped() {
    let s = Shared::plain();
    s.hold_members.store(true, Ordering::SeqCst);
    let r = open(s, 5).await;
    check(&r).await;
    r.event(Event::MemberJoined {
        channel: "C2".into(),
        user: "U5".into(),
    });
    r.settle().await;
    r.s.hold_members.store(false, Ordering::SeqCst);
    r.s.release_members.notify_one();
    r.settle().await;
    assert!(asked(&r, &["U6"]).is_empty());
    check(&r).await;
    assert_eq!(asked(&r, &["U6"]), ["Flo"]);
}

#[tokio::test(start_paused = true)]
async fn a_reconnect_makes_the_list_stale() {
    let r = open(Shared::plain(), 5).await;
    check(&r).await;
    r.gateway(GatewayEvent::Connected);
    r.settle().await;
    assert!(asked(&r, &["U5"]).is_empty());
    check(&r).await;
    assert_eq!(calls(&r), 2);
}

async fn invite(r: &Run, users: &[&str]) -> InviteState {
    r.send(Command::InviteAbsent {
        conversation: "C2".into(),
        users: users.iter().map(|u| u.to_string()).collect(),
        request: 7,
    });
    let v = r
        .until(|v| v.absent_invite.request == 7 && v.absent_invite.state != InviteState::Inviting)
        .await;
    v.absent_invite.state.clone()
}

#[tokio::test(start_paused = true)]
async fn an_accepted_invite_adds_the_people() {
    let r = open(Shared::plain(), 5).await;
    check(&r).await;
    assert!(r.s.writes().is_empty());
    assert_eq!(invite(&r, &["U5", "U6"]).await, InviteState::Done);
    assert_eq!(r.s.writes(), ["invite C2 U5,U6"]);
    assert!(asked(&r, &["U5", "U6"]).is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_refused_invite_says_why() {
    let r = open(Shared::plain(), 5).await;
    check(&r).await;
    *r.s.write_error.lock().unwrap() = Some("user_is_restricted");
    let got = invite(&r, &["U5"]).await;
    assert_eq!(
        got,
        InviteState::Failed("Guest accounts can't do this.".into())
    );
    assert_eq!(asked(&r, &["U5"]), ["Ed"]);
}

#[tokio::test(start_paused = true)]
async fn someone_already_there_counts_as_invited() {
    let r = open(Shared::plain(), 5).await;
    check(&r).await;
    *r.s.write_error.lock().unwrap() = Some("already_in_channel");
    assert_eq!(invite(&r, &["U5"]).await, InviteState::Done);
    assert!(asked(&r, &["U5"]).is_empty());
}

#[tokio::test(start_paused = true)]
async fn one_already_there_does_not_keep_the_others_out() {
    let r = open(Shared::plain(), 5).await;
    check(&r).await;
    *r.s.invite_errors.lock().unwrap() = vec![("U5", "already_in_channel")];
    assert_eq!(invite(&r, &["U5", "U6"]).await, InviteState::Done);
    let each = ["invite C2 U5,U6", "invite C2 U5", "invite C2 U6"];
    assert_eq!(r.s.writes(), each);
    assert!(asked(&r, &["U5", "U6"]).is_empty());
}

#[tokio::test(start_paused = true)]
async fn another_refusal_in_the_one_by_one_invite_is_shown() {
    let r = open(Shared::plain(), 5).await;
    check(&r).await;
    *r.s.invite_errors.lock().unwrap() = vec![("U5", "already_in_channel"), ("U6", "cant_invite")];
    assert_eq!(
        invite(&r, &["U5", "U6"]).await,
        InviteState::Failed("They can't be added to this channel.".into())
    );
}

#[tokio::test(start_paused = true)]
async fn a_send_nobody_watches_knows_when_to_stop_waiting() {
    let pending = |r: &Run| r.core.view().audiences["C2"].check_pending;
    let r = open(Shared::plain(), 5).await;
    assert!(pending(&r), "not read yet");
    check(&r).await;
    assert!(!pending(&r), "arrived");

    let s = Shared::plain();
    *s.members_error.lock().unwrap() = Some("internal_error");
    let r = open(s, 5).await;
    check(&r).await;
    assert!(!pending(&r), "failed");

    let s = Shared::plain();
    s.info_mut("C2", |i| i.num_members = Some(501));
    let r = open(s, 501).await;
    assert!(!pending(&r), "too large to ask about");
}

#[tokio::test(start_paused = true)]
async fn a_failed_info_or_a_crossed_load_ends_the_wait() {
    let pending = |r: &Run| r.core.view().audiences["C2"].check_pending;
    let s = Shared::plain();
    s.infos.lock().unwrap().remove("C2");
    let r = start_with(s, people()).await;
    r.send(Command::OpenChannel("C2".into()));
    r.until(|v| v.audiences.contains_key("C2")).await;
    r.settle().await;
    assert!(!pending(&r), "conversations.info failed");

    for event in [
        Event::MemberJoined {
            channel: "C2".into(),
            user: "U5".into(),
        },
        Event::MemberLeft {
            channel: "C2".into(),
            user: "U3".into(),
        },
    ] {
        let s = Shared::plain();
        s.hold_members.store(true, Ordering::SeqCst);
        let r = open(s, 5).await;
        check(&r).await;
        assert!(pending(&r), "the load runs");
        r.event(event);
        r.s.hold_members.store(false, Ordering::SeqCst);
        r.s.release_members.notify_one();
        r.settle().await;
        assert!(!pending(&r), "the crossed load ended the wait");
        check(&r).await;
        assert!(!asked(&r, &["U6"]).is_empty(), "asked again");
    }
}
