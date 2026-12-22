//! Conversation details (phase 8 T8): facts, members, apps, permissions, edits and live updates.
//! A fake source and a channel-fed gateway; paused tokio time, no network.

mod details_support;

use details_support::*;
use slack_api::{Event, Message};
use slack_core::*;
use std::sync::atomic::Ordering;

const SPECIAL: &str = "Channel names can’t support special characters (i.e. !#$%&).";
const HINT: &str =
    "Names must be lowercase, without spaces or periods, and can’t be longer than 80 characters.";

fn details(v: &ViewState) -> &DetailsView {
    v.details.as_ref().expect("details open")
}

fn system(subtype: &str, text: &str) -> Message {
    Message {
        ts: "1700000500.000000".into(),
        user: Some("U1".into()),
        text: text.into(),
        subtype: Some(subtype.into()),
        ..Default::default()
    }
}

#[tokio::test(start_paused = true)]
async fn details_view_has_topic_description_created_by() {
    let s = Shared::plain();
    s.info_mut("C2", |i| i.creator = Some("U1".into()));
    let r = start(s).await;
    let v = r.open("C2", DetailsTab::About).await;
    let d = details(&v);
    assert_eq!(d.conversation, "C2");
    assert_eq!(d.title, "#project");
    assert_eq!((d.is_private, d.is_dm), (false, false));
    assert_eq!(d.topic, "Ship it");
    assert_eq!(d.description, "Project work");
    assert_eq!(
        d.created_by,
        Some(("Ann".to_string(), "May 17, 2026".to_string()))
    );
    assert_eq!(d.member_count, 5);
    assert!(d.can_rename && d.can_archive && d.can_leave && d.can_edit_topic);
    assert!(d.can_invite);
    assert_eq!(v.channel_topic, "Ship it");
    // Permissions are asked once per open, for the two names.
    assert_eq!(
        *r.s.perm_calls.lock().unwrap(),
        ["C2 RENAME_CHANNEL,ARCHIVE_CHANNEL"]
    );
    // Members load with their tab, not before.
    assert_eq!(r.s.member_calls.load(Ordering::SeqCst), 0);
    assert_eq!(d.members, Loadable::Loading);

    r.send(Command::CloseDetails);
    r.until(|v| v.details.is_none()).await;
}

#[tokio::test(start_paused = true)]
async fn members_load_pages_and_names() {
    let s = Shared::plain();
    *s.member_pages.lock().unwrap() = vec![
        vec!["U0".into(), "U1".into(), "U2".into()],
        vec!["U3".into(), "U4".into()],
    ];
    let r = start(s).await;
    let v = r.members("C2").await;
    assert_eq!(r.s.member_calls.load(Ordering::SeqCst), 2);
    // You first, then by name.
    assert_eq!(names(&v), ["Me", "Ann", "Bob", "Cy", "Di"]);
    let rows = rows(&v);
    assert!(rows[0].is_self);
    assert_eq!(rows[1].real_name, "Ann Archer");
    assert!(rows.iter().skip(1).all(|r| !r.is_self));
    assert_eq!(details(&v).member_count, 5);
    // Only people the cache lacked were fetched (you and Ann are known from boot).
    let mut fetched = r.s.user_calls.lock().unwrap().clone();
    fetched.retain(|u| ["U2", "U3", "U4"].contains(&u.as_str()));
    fetched.sort();
    assert_eq!(fetched, ["U2", "U3", "U4"]);
}

#[tokio::test(start_paused = true)]
async fn members_fallback_to_edge_on_enterprise_restricted() {
    let s = Shared::plain();
    *s.members_error.lock().unwrap() = Some("enterprise_is_restricted");
    *s.edge_pages.lock().unwrap() = vec![vec![user("U0"), user("U1")], vec![user("U3")]];
    let r = start(s).await;
    let v = r.members("C2").await;
    assert_eq!(names(&v), ["Me", "Ann", "Cy"]);
    assert_eq!(
        *r.s.edge_calls.lock().unwrap(),
        ["T1 C2 Everyone -", "T1 C2 Everyone m1"]
    );
    assert_eq!(details(&v).member_count, 3);
}

/// A person first seen in a reply without pictures is fetched once in the background, so the
/// picture shows; `users.info` answering with none ends it: no refetch loop.
#[tokio::test(start_paused = true)]
async fn pictureless_reply_user_is_fetched_once() {
    let s = Shared::plain();
    *s.members_error.lock().unwrap() = Some("enterprise_is_restricted");
    *s.edge_pages.lock().unwrap() = vec![vec![user("U1"), user("U3")]];
    let r = start(s).await;
    r.members("C2").await;
    r.settle().await;
    let asked = |r: &Run| {
        r.s.user_calls
            .lock()
            .unwrap()
            .iter()
            .filter(|u| *u == "U3")
            .count()
    };
    assert_eq!(asked(&r), 1);
    r.members("C2").await;
    r.settle().await;
    assert_eq!(asked(&r), 1);
}

/// A members reply without pictures (the edge fallback) must not blank a known one: for a
/// person loaded in memory (Ann, a DM peer) and for one only the cache knows (Cy).
#[tokio::test(start_paused = true)]
async fn pictureless_members_reply_keeps_known_pictures() {
    let cy = "https://avatars.slack-edge.com/cy_72.png";
    let store = slack_store::Store::open_in_memory().unwrap();
    store
        .put_users(&[slack_store::UserRecord {
            id: "U3".into(),
            name: "u3".into(),
            real_name: "Cy Clark".into(),
            display_name: "Cy".into(),
            avatar_url: Some(cy.into()),
            ..Default::default()
        }])
        .unwrap();
    let s = Shared::plain();
    *s.members_error.lock().unwrap() = Some("enterprise_is_restricted");
    *s.edge_pages.lock().unwrap() = vec![vec![user("U1"), user("U3")]];
    let r = start_with(s, store).await;
    let v = r.members("C2").await;
    let avatar = |id: &str| rows(&v).into_iter().find(|m| m.user == id).unwrap().avatar;
    assert_eq!(avatar("U1"), Some(MediaKey(ANN_PICTURE.into())));
    assert_eq!(avatar("U3"), Some(MediaKey(cy.into())));
}

#[tokio::test(start_paused = true)]
async fn member_query_filters() {
    let r = start(Shared::plain()).await;
    r.members("C2").await;
    r.send(Command::SetMemberQuery { query: "BO".into() });
    let v = r.until(|v| details(v).member_query == "BO").await;
    assert_eq!(names(&v), ["Bob"]);
    // The real name matches too.
    r.send(Command::SetMemberQuery {
        query: " archer".into(),
    });
    let v = r.until(|v| details(v).member_query == " archer").await;
    assert_eq!(names(&v), ["Ann"]);
    r.send(Command::SetMemberQuery {
        query: "zzz".into(),
    });
    let v = r.until(|v| details(v).member_query == "zzz").await;
    assert!(names(&v).is_empty());
    // The count stays the channel's.
    assert_eq!(details(&v).member_count, 5);
    r.send(Command::SetMemberQuery {
        query: String::new(),
    });
    let v = r.until(|v| details(v).member_query.is_empty()).await;
    assert_eq!(names(&v).len(), 5);
}

#[tokio::test(start_paused = true)]
async fn integrations_from_edge_apps() {
    let s = Shared::plain();
    s.set_apps(Ok(vec![
        app("B1", "Deploy Bot", "Ship releases"),
        app("B2", "Standup", "Daily check-ins"),
    ]));
    let r = start(s).await;
    r.open("C2", DetailsTab::Integrations).await;
    let v = r
        .until(|v| matches!(details(v).integrations, Loadable::Ready(_)))
        .await;
    let Loadable::Ready(apps) = &details(&v).integrations else {
        unreachable!()
    };
    let got: Vec<(&str, &str)> = apps
        .iter()
        .map(|a| (a.name.as_str(), a.tagline.as_str()))
        .collect();
    assert_eq!(
        got,
        [
            ("Deploy Bot", "Ship releases"),
            ("Standup", "Daily check-ins")
        ]
    );
    assert_eq!(*r.s.edge_calls.lock().unwrap(), ["T1 C2 Apps -"]);
}

#[tokio::test(start_paused = true)]
async fn integrations_error_shows_line() {
    let s = Shared::plain();
    s.set_apps(Err("internal_error"));
    let r = start(s).await;
    r.open("C2", DetailsTab::Integrations).await;
    let v = r
        .until(|v| matches!(details(v).integrations, Loadable::Failed(_)))
        .await;
    assert_eq!(
        details(&v).integrations,
        Loadable::Failed("Couldn't load the apps. Try again.".into())
    );
    // Opening the tab again asks again.
    r.s.set_apps(Ok(vec![app("B1", "Deploy Bot", "Ship releases")]));
    r.send(Command::SetDetailsTab(DetailsTab::Integrations));
    r.until(|v| matches!(details(v).integrations, Loadable::Ready(_)))
        .await;
}

#[tokio::test(start_paused = true)]
async fn rename_normalises_and_validates() {
    let r = start(Shared::plain()).await;
    r.open("C2", DetailsTab::Settings).await;
    // Lowercase, no leading `#`, spaces to `-`.
    assert_eq!(normalize_rename_name("#New Name"), "new-name");
    assert_eq!(validate_rename_name("new-name"), Ok(()));
    r.send(Command::Rename {
        conversation: "C2".into(),
        name: "  #New Name ".into(),
    });
    let v = r.until(|v| v.channel_title == "#new-name").await;
    assert_eq!(r.s.writes(), ["rename C2 new-name"]);
    assert_eq!(details(&v).title, "#new-name");
    assert_eq!(details(&v).error, None);
    assert!(
        v.sections
            .iter()
            .flat_map(|s| &s.rows)
            .any(|row| row.name == "new-name")
    );

    // Refused here, with no call: special characters, too long, empty.
    for (name, copy) in [
        ("bad!name", SPECIAL),
        ("a.b", SPECIAL),
        (&"x".repeat(81), HINT),
        ("  ", "Don't forget to name your channel."),
    ] {
        r.send(Command::Rename {
            conversation: "C2".into(),
            name: name.into(),
        });
        r.until(|v| details(v).error.as_deref() == Some(copy)).await;
    }
    // The same name again does nothing.
    r.send(Command::Rename {
        conversation: "C2".into(),
        name: "new-name".into(),
    });
    r.settle().await;
    assert_eq!(r.s.writes(), ["rename C2 new-name"]);
}

#[tokio::test(start_paused = true)]
async fn rename_error_name_taken_copy() {
    let r = start(Shared::plain()).await;
    r.open("C2", DetailsTab::Settings).await;
    *r.s.write_error.lock().unwrap() = Some("name_taken");
    r.send(Command::Rename {
        conversation: "C2".into(),
        name: "Taken".into(),
    });
    let v = r.until(|v| details(v).error.is_some()).await;
    assert_eq!(
        details(&v).error.as_deref(),
        Some("taken is already taken by a channel, username, or user group.")
    );
    // Not renamed.
    assert_eq!(v.channel_title, "#project");
    *r.s.write_error.lock().unwrap() = Some("internal_error");
    r.send(Command::Rename {
        conversation: "C2".into(),
        name: "other".into(),
    });
    r.until(|v| {
        details(v).error.as_deref()
            == Some("Oops, something went wrong with renaming the channel. Please try again.")
    })
    .await;
    // A success clears the line.
    *r.s.write_error.lock().unwrap() = None;
    r.send(Command::Rename {
        conversation: "C2".into(),
        name: "other".into(),
    });
    let v = r.until(|v| v.channel_title == "#other").await;
    assert_eq!(details(&v).error, None);
}

#[tokio::test(start_paused = true)]
async fn renamed_event_updates_sidebar_and_details() {
    let r = start(Shared::plain()).await;
    r.open("C2", DetailsTab::About).await;
    r.event(Event::ChannelRenamed {
        channel: "C2".into(),
        name: "launch".into(),
    });
    let v = r.until(|v| v.channel_title == "#launch").await;
    assert_eq!(details(&v).title, "#launch");
}

/// Opens `conversation` in a fresh run with `s` and returns the view.
async fn facts(s: Shared, conversation: &str) -> std::sync::Arc<ViewState> {
    let r = start(s).await;
    r.open(conversation, DetailsTab::Settings).await
}

#[tokio::test(start_paused = true)]
async fn archive_rules_general_dm_archived_nonmember_admin() {
    // Allowed by Slack in a normal channel.
    let v = facts(Shared::plain(), "C3").await;
    assert!(details(&v).can_archive);
    // Never #general, though Slack says yes.
    let v = facts(Shared::plain(), "C1").await;
    assert!(!details(&v).can_archive && !details(&v).can_leave);
    // Archived: no.
    let s = Shared::plain();
    s.info_mut("C3", |i| i.is_archived = true);
    let v = facts(s, "C3").await;
    assert!(details(&v).is_archived);
    assert!(!details(&v).can_archive && !details(&v).can_rename);
    // Required by the organisation: no archive, no leave.
    let s = Shared::plain();
    s.info_mut("C3", |i| i.is_org_mandatory = true);
    let v = facts(s, "C3").await;
    assert!(!details(&v).can_archive && !details(&v).can_leave);
    // A DM has none of them, and asks Slack nothing.
    let r = start(Shared::plain()).await;
    let v = r.open("D1", DetailsTab::About).await;
    let d = details(&v);
    assert!(d.is_dm && !d.can_archive && !d.can_rename && !d.can_leave && !d.can_edit_topic);
    assert!(!d.can_invite);
    assert_eq!(r.s.info_calls.load(Ordering::SeqCst), 0);
    assert!(r.s.perm_calls.lock().unwrap().is_empty());
    // Its person comes with the local time of their zone.
    let peer = d.peer.as_ref().expect("a DM has a peer");
    assert_eq!(peer.user, "U1");
    assert!(peer.local_time_label.ends_with(" local time"));
    let v = facts(Shared::plain(), "C3").await;
    assert!(details(&v).peer.is_none());
    // Slack says no: no.
    let s = Shared::plain();
    *s.allowed.lock().unwrap() = Some(vec![]);
    let v = facts(s, "C3").await;
    assert!(!details(&v).can_archive && !details(&v).can_rename);
    // Not a member: no, unless you are a workspace admin.
    let s = Shared::plain();
    s.info_mut("C3", |i| i.is_member = false);
    let v = facts(s, "C3").await;
    assert!(!details(&v).can_archive && !details(&v).can_rename);
    let s = Shared::plain();
    s.info_mut("C3", |i| i.is_member = false);
    s.admin.store(true, Ordering::SeqCst);
    let v = facts(s, "C3").await;
    assert!(details(&v).can_archive && details(&v).can_rename);
    // Slack's answer unreadable: the creator may.
    let s = Shared::plain();
    *s.allowed.lock().unwrap() = None;
    let v = facts(s, "C2").await;
    assert!(details(&v).can_archive && details(&v).can_rename);
    let s = Shared::plain();
    *s.allowed.lock().unwrap() = None;
    let v = facts(s, "C3").await;
    assert!(!details(&v).can_archive && !details(&v).can_rename);
}

#[tokio::test(start_paused = true)]
async fn remove_offered_per_rules() {
    let can_remove = |v: &ViewState| -> Vec<(String, bool)> {
        rows(v)
            .into_iter()
            .map(|r| (r.name, r.can_remove))
            .collect()
    };
    // The creator of a public channel: everyone but themselves.
    let r = start(Shared::plain()).await;
    let v = r.members("C2").await;
    assert_eq!(
        can_remove(&v),
        [
            ("Me".into(), false),
            ("Ann".into(), true),
            ("Bob".into(), true),
            ("Cy".into(), true),
            ("Di".into(), true)
        ]
    );
    // A member of a public channel they did not create: nobody.
    let r = start(Shared::plain()).await;
    let v = r.members("C3").await;
    assert!(can_remove(&v).iter().all(|(_, c)| !c));
    // A member of a private channel: everyone else.
    let r = start(Shared::plain()).await;
    let v = r.members("P1").await;
    assert_eq!(can_remove(&v).iter().filter(|(_, c)| *c).count(), 4);
    // A workspace admin in a public channel.
    let s = Shared::plain();
    s.admin.store(true, Ordering::SeqCst);
    let r = start(s).await;
    let v = r.members("C3").await;
    assert_eq!(can_remove(&v).iter().filter(|(_, c)| *c).count(), 4);
    // Nobody leaves #general by removal, nor a DM, nor an archived channel.
    let s = Shared::plain();
    s.admin.store(true, Ordering::SeqCst);
    let r = start(s).await;
    let v = r.members("C1").await;
    assert!(can_remove(&v).iter().all(|(_, c)| !c));
    let s = Shared::plain();
    s.info_mut("C2", |i| i.is_archived = true);
    let r = start(s).await;
    let v = r.members("C2").await;
    assert!(can_remove(&v).iter().all(|(_, c)| !c));
    let r = start(Shared::plain()).await;
    r.open("D1", DetailsTab::Members).await;
    let v = r
        .until(|v| matches!(details(v).members, Loadable::Ready(_)))
        .await;
    assert!(can_remove(&v).iter().all(|(_, c)| !c));
    assert_eq!(rows(&v).len(), 2);
}

#[tokio::test(start_paused = true)]
async fn refused_remove_reverts() {
    let r = start(Shared::plain()).await;
    r.members("C2").await;
    r.s.hold.store(true, Ordering::SeqCst);
    *r.s.write_error.lock().unwrap() = Some("restricted_action");
    r.send(Command::Remove {
        conversation: "C2".into(),
        user: "U2".into(),
    });
    // Gone at once, before Slack answered.
    let v = r.until(|v| !names(v).contains(&"Bob".to_string())).await;
    assert_eq!(details(&v).member_count, 4);
    assert_eq!(r.s.writes(), ["kick C2 U2"]);
    r.s.release.notify_one();
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(names(&v), ["Me", "Ann", "Bob", "Cy", "Di"]);
    assert_eq!(details(&v).member_count, 5);
    assert_eq!(
        v.toast.as_ref().unwrap().text,
        "You don't have permission to remove people from this channel."
    );
    // Accepted: stays gone.
    *r.s.write_error.lock().unwrap() = None;
    r.s.hold.store(false, Ordering::SeqCst);
    r.send(Command::Remove {
        conversation: "C2".into(),
        user: "U2".into(),
    });
    let v = r.until(|v| !names(v).contains(&"Bob".to_string())).await;
    r.settle().await;
    assert_eq!(names(&r.core.view()), ["Me", "Ann", "Cy", "Di"]);
    assert_eq!(details(&v).member_count, 4);
    // You cannot remove yourself.
    r.send(Command::Remove {
        conversation: "C2".into(),
        user: ME.into(),
    });
    r.settle().await;
    assert_eq!(r.s.writes().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn invite_adds_members_and_refusal_toasts() {
    let r = start(Shared::plain()).await;
    r.members("C2").await;
    r.send(Command::Invite {
        conversation: "C2".into(),
        users: vec!["U5".into()],
    });
    let v = r.until(|v| names(v).contains(&"Ed".to_string())).await;
    assert_eq!(r.s.writes(), ["invite C2 U5"]);
    assert_eq!(details(&v).member_count, 6);
    // The gateway's echo changes nothing more.
    r.event(Event::MemberJoined {
        channel: "C2".into(),
        user: "U5".into(),
    });
    r.settle().await;
    assert_eq!(details(&r.core.view()).member_count, 6);
    // Refused.
    *r.s.write_error.lock().unwrap() = Some("already_in_channel");
    r.send(Command::Invite {
        conversation: "C2".into(),
        users: vec!["U1".into()],
    });
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(
        v.toast.as_ref().unwrap().text,
        "They are already in this channel."
    );
    assert_eq!(details(&v).member_count, 6);
}

#[tokio::test(start_paused = true)]
async fn set_topic_updates_header() {
    let r = start(Shared::plain()).await;
    r.open("C2", DetailsTab::About).await;
    r.s.hold.store(true, Ordering::SeqCst);
    r.send(Command::SetTopic {
        conversation: "C2".into(),
        topic: "New topic".into(),
    });
    // Shown before Slack answered, in the header and in the open details.
    let v = r.until(|v| v.channel_topic == "New topic").await;
    assert_eq!(details(&v).topic, "New topic");
    assert_eq!(r.s.writes(), ["topic C2 New topic"]);
    r.s.release.notify_one();
    r.settle().await;
    assert_eq!(r.core.view().channel_topic, "New topic");

    // Refused: back, with a toast.
    *r.s.write_error.lock().unwrap() = Some("too_long");
    r.send(Command::SetTopic {
        conversation: "C2".into(),
        topic: "x".repeat(300),
    });
    r.s.release.notify_one();
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(v.channel_topic, "New topic");
    assert_eq!(details(&v).topic, "New topic");
    assert_eq!(
        v.toast.as_ref().unwrap().text,
        "That is too long. Topics and descriptions can have up to 250 characters."
    );

    // The description works the same.
    *r.s.write_error.lock().unwrap() = None;
    r.send(Command::SetPurpose {
        conversation: "C2".into(),
        purpose: "For the team".into(),
    });
    r.s.release.notify_one();
    let v = r.until(|v| details(v).description == "For the team").await;
    assert_eq!(v.channel_topic, "New topic");
    assert_eq!(r.s.writes().last().unwrap(), "purpose C2 For the team");
}

#[tokio::test(start_paused = true)]
async fn topic_message_event_updates_topic() {
    let r = start(Shared::plain()).await;
    r.open("C2", DetailsTab::About).await;
    r.s.info_mut("C2", |i| {
        i.topic.value = "From elsewhere".into();
    });
    let calls = r.s.info_calls.load(Ordering::SeqCst);
    r.event(Event::Message {
        channel: "C2".into(),
        message: system(
            "channel_topic",
            "<@U1> set the channel topic: From elsewhere",
        ),
    });
    let v = r.until(|v| v.channel_topic == "From elsewhere").await;
    assert_eq!(details(&v).topic, "From elsewhere");
    assert_eq!(r.s.info_calls.load(Ordering::SeqCst), calls + 1);
    r.s.info_mut("C2", |i| i.purpose.value = "Elsewhere too".into());
    r.event(Event::Message {
        channel: "C2".into(),
        message: system("channel_purpose", "<@U1> set the channel description: x"),
    });
    r.until(|v| details(v).description == "Elsewhere too").await;
    // A channel whose details never loaded costs no call.
    let calls = r.s.info_calls.load(Ordering::SeqCst);
    r.event(Event::Message {
        channel: "C3".into(),
        message: system("channel_topic", "<@U1> set the channel topic: x"),
    });
    r.settle().await;
    assert_eq!(r.s.info_calls.load(Ordering::SeqCst), calls);
}

#[tokio::test(start_paused = true)]
async fn member_events_update_list_and_count() {
    let r = start(Shared::plain()).await;
    r.members("C2").await;
    r.event(Event::MemberJoined {
        channel: "C2".into(),
        user: "U5".into(),
    });
    let v = r.until(|v| names(v).contains(&"Ed".to_string())).await;
    assert_eq!(details(&v).member_count, 6);
    // Said twice: once.
    r.event(Event::MemberJoined {
        channel: "C2".into(),
        user: "U5".into(),
    });
    r.event(Event::MemberLeft {
        channel: "C2".into(),
        user: "U2".into(),
    });
    let v = r.until(|v| !names(v).contains(&"Bob".to_string())).await;
    assert_eq!(names(&v), ["Me", "Ann", "Cy", "Di", "Ed"]);
    assert_eq!(details(&v).member_count, 5);
    // Another channel's people change nothing here.
    r.event(Event::MemberLeft {
        channel: "C3".into(),
        user: "U1".into(),
    });
    r.settle().await;
    assert_eq!(names(&r.core.view()).len(), 5);

    // Without the list loaded, the count follows.
    let r = start(Shared::plain()).await;
    r.open("C3", DetailsTab::About).await;
    r.event(Event::MemberJoined {
        channel: "C3".into(),
        user: "U5".into(),
    });
    r.until(|v| details(v).member_count == 6).await;
    r.event(Event::MemberLeft {
        channel: "C3".into(),
        user: "U5".into(),
    });
    r.until(|v| details(v).member_count == 5).await;
}

#[tokio::test(start_paused = true)]
async fn members_feed_the_composer_lists() {
    let r = start(Shared::plain()).await;
    r.members("C2").await;
    let v = r.core.view();
    let member = |id: &str| {
        v.autocomplete
            .people
            .iter()
            .find(|p| p.id == id)
            .map(|p| p.member)
    };
    // Nobody posted in #project, yet its loaded members count as members.
    assert_eq!(member("U3"), Some(true));
    assert_eq!(member("U5"), None);
}

#[tokio::test(start_paused = true)]
async fn leave_from_details_leaves() {
    let r = start(Shared::plain()).await;
    r.open("C2", DetailsTab::Settings).await;
    r.send(Command::Leave {
        channel: "C2".into(),
    });
    let v = r.until(|v| v.details.is_none()).await;
    r.settle().await;
    assert_eq!(r.s.writes(), ["leave C2"]);
    assert!(
        !v.sections
            .iter()
            .flat_map(|s| &s.rows)
            .any(|row| row.id == "C2")
    );
}

#[tokio::test(start_paused = true)]
async fn archive_marks_archived() {
    let r = start(Shared::plain()).await;
    r.open("C2", DetailsTab::Settings).await;
    r.send(Command::Archive {
        conversation: "C2".into(),
    });
    let v = r.until(|v| details(v).is_archived).await;
    assert_eq!(r.s.writes(), ["archive C2"]);
    assert!(!details(&v).can_archive && !details(&v).can_edit_topic);
    assert!(!details(&v).can_invite);

    // Refused: not archived, with a toast.
    r.open("C3", DetailsTab::Settings).await;
    *r.s.write_error.lock().unwrap() = Some("cant_archive_required");
    r.send(Command::Archive {
        conversation: "C3".into(),
    });
    let v = r.until(|v| v.toast.is_some()).await;
    assert!(!details(&v).is_archived);
    assert_eq!(
        v.toast.as_ref().unwrap().text,
        "This channel is required by your organization and can't be archived."
    );

    // Another client unarchives the first, then archives this one.
    r.event(Event::ChannelArchived {
        channel: "C3".into(),
        archived: true,
    });
    r.until(|v| details(v).is_archived).await;
    r.event(Event::ChannelArchived {
        channel: "C3".into(),
        archived: false,
    });
    r.until(|v| !details(v).is_archived).await;
}

fn add_people(v: &ViewState) -> Vec<(String, bool)> {
    v.add_people
        .iter()
        .map(|p| (p.person.id.clone(), p.already_member))
        .collect()
}

fn add_search(r: &Run, query: &str, picked: &[&str]) {
    r.send(Command::AddPeopleSearch {
        conversation: "C2".into(),
        query: query.into(),
        picked: picked.iter().map(|s| s.to_string()).collect(),
    });
}

#[tokio::test(start_paused = true)]
async fn add_people_search_marks_members() {
    let r = start(Shared::plain()).await;
    r.members("C2").await;
    // Di leaves: known, no longer in #project. Ann stays.
    r.send(Command::Remove {
        conversation: "C2".into(),
        user: "U4".into(),
    });
    r.until(|v| !names(v).contains(&"Di".to_string())).await;
    add_search(&r, "d", &[]);
    let v = r.until(|v| !v.add_people.is_empty()).await;
    assert_eq!(add_people(&v), [("U4".to_string(), false)]);
    add_search(&r, "ann", &[]);
    let v = r
        .until(|v| add_people(v) == [("U1".to_string(), true)])
        .await;
    assert!(v.add_people[0].already_member);
    add_search(&r, " ", &[]);
    r.until(|v| v.add_people.is_empty()).await;
}

#[tokio::test(start_paused = true)]
async fn add_people_search_drops_picked() {
    let r = start(Shared::plain()).await;
    r.members("C2").await;
    add_search(&r, "ann", &[]);
    r.until(|v| !v.add_people.is_empty()).await;
    add_search(&r, "ann", &["U1"]);
    r.until(|v| v.add_people.is_empty()).await;
    // The cap is core's.
    add_search(&r, "a", &[]);
    let v = r.until(|v| !v.add_people.is_empty()).await;
    assert!(v.add_people.len() <= ADD_PEOPLE_LIMIT);
}

#[tokio::test(start_paused = true)]
async fn header_people_count_then_first_faces() {
    let s = Shared::plain();
    *s.member_pages.lock().unwrap() = vec![vec![
        "U0".into(),
        "U1".into(),
        "U2".into(),
        "U3".into(),
        "U4".into(),
    ]];
    let r = start(s).await;
    // The count comes with the facts read on open; no faces until the members load.
    let v = r.open("C2", DetailsTab::About).await;
    assert_eq!(v.header_people.count, 5);
    assert!(v.header_people.faces.is_empty());
    let v = r.members("C2").await;
    assert_eq!(v.header_people.count, 5);
    let ids: Vec<_> = v
        .header_people
        .faces
        .iter()
        .map(|f| f.user.as_str())
        .collect();
    assert_eq!(ids, ["U0", "U1", "U2"]);
}

/// What the open channel's header waits on is counted: a `--snap --settle` capture waits for it.
#[tokio::test(start_paused = true)]
async fn pending_loads_cover_the_facts_of_the_open_channel() {
    let s = Shared::plain();
    s.hold_info.store(true, Ordering::SeqCst);
    let r = start(s).await;
    r.send(Command::OpenChannel("C2".into()));
    let v = r
        .until(|v| v.selected.as_deref() == Some("C2") && r.core.pending_loads() > 0)
        .await;
    assert_eq!(v.header_people.count, 0);
    r.s.release_info.notify_one();
    r.idle().await;
    let v = r.core.view();
    assert_eq!(v.header_people.count, 5);
    assert_eq!(v.channel_topic, "Ship it");
}

/// A facts load that fails ends the wait too: the capture shows the header without them.
#[tokio::test(start_paused = true)]
async fn failed_facts_load_stops_counting_as_pending() {
    let s = Shared::plain();
    s.infos.lock().unwrap().remove("C2");
    let r = start(s).await;
    r.send(Command::OpenChannel("C2".into()));
    r.until(|v| v.selected.as_deref() == Some("C2")).await;
    r.idle().await;
    assert_eq!(r.core.view().header_people.count, 0);
    assert!(r.s.info_calls.load(Ordering::SeqCst) >= 1);
}

/// Counting a load costs no publish: one open is as many view changes as its loads make.
#[tokio::test(start_paused = true)]
async fn counting_loads_adds_no_publish() {
    let r = start(Shared::plain()).await;
    let before = r.changes.load(Ordering::SeqCst);
    r.send(Command::OpenChannel("C2".into()));
    r.until(|v| v.selected.as_deref() == Some("C2")).await;
    r.idle().await;
    r.settle().await;
    let opened = r.changes.load(Ordering::SeqCst) - before;
    assert!(opened <= LIMIT, "one open published {opened} times");
}

/// Publishes one open makes: 6 with the counter silent, 10 when each load's end published.
const LIMIT: usize = 6;
