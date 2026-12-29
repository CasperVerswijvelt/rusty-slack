use serde_json::json;
use slack_api::{Event, SectionKind};

use crate::support::*;

#[tokio::test]
async fn section_upserted_parses() {
    let (_server, mut gateway, mut conn) = connected().await;
    // Hand-written from docs/reference/slack-web-api.md, with an unknown field.
    conn.send(
        json!({"type": "channel_section_upserted", "channel_section_id": "L0PROJECTS",
        "name": "Work", "emoji": "rocket", "channel_section_type": "standard",
        "next_channel_section_id": "L0CHANNELS", "last_update": 1700000300,
        "is_redacted": false, "future_field": [1]}),
    )
    .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::SectionUpserted {
            id: "L0PROJECTS".into(),
            name: Some("Work".into()),
            emoji: Some("rocket".into()),
            kind: Some(SectionKind::Standard),
            next_id: Some("L0CHANNELS".into()),
            last_update: Some(1_700_000_300),
        }
    );
    // Without an id the frame is dropped; missing fields read as unknown, an unknown type is kept.
    conn.send(json!({"type": "channel_section_upserted", "name": "x"}))
        .await;
    conn.send(
        json!({"type": "channel_section_upserted", "channel_section_id": "L0NEW",
        "channel_section_type": "agents", "next_channel_section_id": null}),
    )
    .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::SectionUpserted {
            id: "L0NEW".into(),
            name: None,
            emoji: None,
            kind: Some(SectionKind::Other("agents".into())),
            next_id: None,
            last_update: None,
        }
    );
}

#[tokio::test]
async fn section_channels_upserted_parses() {
    let (_server, mut gateway, mut conn) = connected().await;
    conn.send(json!({"type": "channel_sections_channels_upserted",
        "channel_section_id": "L0STARS", "channel_ids": ["C1", "D2"], "last_update": 1}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::SectionChannelsUpserted {
            section: "L0STARS".into(),
            channels: vec!["C1".into(), "D2".into()],
        }
    );
    conn.send(json!({"type": "channel_sections_channels_removed",
        "channel_section_id": "L0STARS", "channel_ids": ["C1"], "extra": true}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::SectionChannelsRemoved {
            section: "L0STARS".into(),
            channels: vec!["C1".into()],
        }
    );
    // Without a section id the frame is dropped; missing ids read as none.
    conn.send(json!({"type": "channel_sections_channels_removed", "channel_ids": ["C1"]}))
        .await;
    conn.send(json!({"type": "channel_sections_channels_upserted", "channel_section_id": "L1"}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::SectionChannelsUpserted {
            section: "L1".into(),
            channels: vec![],
        }
    );
}

#[tokio::test]
async fn section_deleted_parses() {
    let (_server, mut gateway, mut conn) = connected().await;
    conn.send(json!({"type": "channel_section_deleted", "last_update": 5}))
        .await;
    conn.send(
        json!({"type": "channel_section_deleted", "channel_section_id": "L0OLD",
        "last_update": 1700000400}),
    )
    .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::SectionDeleted { id: "L0OLD".into() }
    );
}

/// The shapes are unconfirmed: every name of a family says only that its list changed.
#[tokio::test]
async fn star_and_saved_events_carry_no_data() {
    let (_server, mut gateway, mut conn) = connected().await;
    for (kind, want) in [
        ("star_added", Event::StarsChanged),
        ("star_removed", Event::StarsChanged),
        ("saved_added", Event::SavedChanged),
        ("saved_updated", Event::SavedChanged),
        ("saved_deleted", Event::SavedChanged),
        ("saved_clear", Event::SavedChanged),
    ] {
        conn.send(json!({"type": kind})).await;
        assert_eq!(next_event(&mut gateway).await, want);
        conn.send(json!({"type": kind, "item": {"item_id": "C1", "ts": "1.2"}, "ts": 7}))
            .await;
        assert_eq!(next_event(&mut gateway).await, want);
    }
}

#[tokio::test]
async fn thread_marked_parses() {
    let (_server, mut gateway, mut conn) = connected().await;
    conn.send(
        json!({"type": "thread_marked", "subscription": {"type": "thread",
        "channel": "C1", "thread_ts": "1.000100", "active": true,
        "last_read": "3.000300", "date_create": 1700000000}}),
    )
    .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::ThreadMarked {
            channel: "C1".into(),
            thread_ts: "1.000100".into(),
            last_read: Some("3.000300".into()),
        }
    );
    // Without a subscription or its thread the frame is dropped.
    conn.send(json!({"type": "thread_marked"})).await;
    conn.send(json!({"type": "thread_marked", "subscription": {"channel": "C1"}}))
        .await;
    conn.send(
        json!({"type": "thread_marked", "subscription": {"channel": "C2",
        "thread_ts": "2.000200"}}),
    )
    .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::ThreadMarked {
            channel: "C2".into(),
            thread_ts: "2.000200".into(),
            last_read: None,
        }
    );
}

#[tokio::test]
async fn thread_subscriptions_and_reply_parents_parse() {
    let (_server, mut gateway, mut conn) = connected().await;
    for (kind, active) in [("thread_subscribed", true), ("thread_unsubscribed", false)] {
        conn.send(json!({"type": kind, "subscription": {"type": "thread",
            "channel": "C1", "thread_ts": "1.000100"}}))
            .await;
        assert_eq!(
            next_event(&mut gateway).await,
            Event::ThreadSubscription {
                channel: "C1".into(),
                thread_ts: "1.000100".into(),
                active,
            }
        );
    }
    conn.send(json!({"type": "message", "channel": "C1", "ts": "2.000200",
        "thread_ts": "1.000100", "parent_user_id": "U1", "user": "U2", "text": "a"}))
        .await;
    let Event::Message { message, .. } = next_event(&mut gateway).await else {
        panic!("not a message");
    };
    assert_eq!(message.parent_user_id.as_deref(), Some("U1"));
    assert_eq!(message.subscribed, None);
    conn.send(json!({"type": "message", "channel": "C1", "ts": "1.000100",
        "user": "U1", "text": "q", "subscribed": false}))
        .await;
    let Event::Message { message, .. } = next_event(&mut gateway).await else {
        panic!("not a message");
    };
    assert_eq!(message.subscribed, Some(false));
}

#[tokio::test]
async fn gateway_parses_pin_bookmark_and_user_change_events() {
    let (_server, mut gateway, mut conn) = connected().await;
    // Pins: the channel is `channel_id`; the message ts is inside `item.message`.
    conn.send(
        json!({"type": "pin_added", "user": "U1", "channel_id": "C1",
        "item": {"type": "message", "channel": "C1", "created": 1700000000, "created_by": "U2",
                 "message": {"type": "message", "ts": "1700000000.000100", "text": "x"}},
        "event_ts": "1700000001.000100"}),
    )
    .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::PinAdded {
            channel: "C1".into(),
            ts: Some("1700000000.000100".into()),
            created_by: Some("U2".into()),
        }
    );
    conn.send(
        json!({"type": "pin_removed", "user": "U1", "channel_id": "C1", "has_pins": false,
        "item": {"type": "message", "message": {"ts": "1700000000.000100"}}}),
    )
    .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::PinRemoved {
            channel: "C1".into(),
            ts: Some("1700000000.000100".into()),
            has_pins: Some(false),
        }
    );
    // A pin on a file has no message ts; the channel alone still counts.
    conn.send(json!({"type": "pin_added", "channel_id": "C1", "item": {"type": "file"}}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::PinAdded {
            channel: "C1".into(),
            ts: None,
            created_by: None
        }
    );
    // Without a channel the frame is dropped.
    conn.send(json!({"type": "pin_added", "item": {"type": "message"}}))
        .await;

    // Bookmarks: the channel id wherever the event keeps it; core refetches.
    conn.send(json!({"type": "bookmark_added", "channel_id": "C1", "bookmark": {"id": "Bk1"}}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::BookmarkAdded {
            channel: "C1".into()
        }
    );
    conn.send(json!({"type": "bookmark_updated", "bookmark": {"id": "Bk1", "channel_id": "C2"}}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::BookmarkUpdated {
            channel: "C2".into()
        }
    );
    conn.send(json!({"type": "bookmark_removed", "channel": "C3", "bookmark_id": "Bk1"}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::BookmarkRemoved {
            channel: "C3".into()
        }
    );

    // Status and profile changes carry a user; a status-only payload has no handle.
    conn.send(json!({"type": "user_status_changed", "user": {"id": "U1",
        "profile": {"status_text": "Lunch", "status_emoji": ":taco:", "status_expiration": 0}}}))
        .await;
    let Event::UserStatusChanged(user) = next_event(&mut gateway).await else {
        panic!("user_status_changed")
    };
    assert_eq!(user.id, "U1");
    assert_eq!(user.name, "");
    assert_eq!(user.status_text.as_deref(), Some("Lunch"));
    assert_eq!(user.status_emoji.as_deref(), Some(":taco:"));
    assert_eq!(user.status_expiration, Some(0));
    conn.send(
        json!({"type": "user_profile_changed", "user": {"id": "U1", "name": "alice",
        "profile": {"title": "CTO"}}}),
    )
    .await;
    let Event::UserProfileChanged(user) = next_event(&mut gateway).await else {
        panic!("user_profile_changed")
    };
    assert_eq!(user.title.as_deref(), Some("CTO"));
    // No user id: dropped. The next frame proves nothing was queued before it.
    conn.send(json!({"type": "user_status_changed", "user": {"name": "x"}}))
        .await;
    conn.send(json!({"type": "user_change", "user": {"id": "U9", "name": "zed"}}))
        .await;
    assert!(matches!(next_event(&mut gateway).await, Event::UserChange(u) if u.id == "U9"));
}

#[tokio::test]
async fn file_shared_and_file_change_parsed() {
    let (_server, mut gateway, mut conn) = connected().await;
    conn.send(
        json!({"type": "file_shared", "channel_id": "C1", "file_id": "F1",
        "user_id": "U1", "file": {"id": "F1"}, "event_ts": "1700000000.000100"}),
    )
    .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::FileShared {
            file_id: "F1".into(),
            channel: Some("C1".into())
        }
    );
    // Only the nested id.
    conn.send(json!({"type": "file_change", "file": {"id": "F2"}}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::FileChange {
            file_id: "F2".into()
        }
    );
}

#[tokio::test]
async fn file_deleted_parsed() {
    let (_server, mut gateway, mut conn) = connected().await;
    conn.send(json!({"type": "file_deleted", "file_id": "F1", "event_ts": "1700000000.000100"}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::FileDeleted {
            file_id: "F1".into()
        }
    );
}

#[tokio::test]
async fn gateway_parses_dnd_rename_archive_member_events() {
    let (_server, mut gateway, mut conn) = connected().await;
    conn.send(json!({"type": "dnd_updated", "user": "U1", "dnd_status": {
        "dnd_enabled": true, "next_dnd_start_ts": 100, "next_dnd_end_ts": 200,
        "snooze_enabled": true, "snooze_endtime": 150}}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::DndUpdated(slack_api::DndInfo {
            dnd_enabled: true,
            next_start: Some(100),
            next_end: Some(200),
            snooze_enabled: true,
            snooze_end: Some(150),
            snooze_indefinite: false,
        })
    );
    // Someone else's, here without the snooze fields.
    conn.send(
        json!({"type": "dnd_updated_user", "user": "U2", "dnd_status": {
        "dnd_enabled": true, "next_dnd_start_ts": 100, "next_dnd_end_ts": 200}}),
    )
    .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::DndUpdatedUser {
            user: "U2".into(),
            info: slack_api::DndInfo {
                dnd_enabled: true,
                next_start: Some(100),
                next_end: Some(200),
                ..Default::default()
            },
        }
    );
    for kind in ["channel_rename", "group_rename", "mpim_rename"] {
        conn.send(json!({"type": kind, "channel": {"id": "C1", "name": "new", "created": 1}}))
            .await;
        assert_eq!(
            next_event(&mut gateway).await,
            Event::ChannelRenamed {
                channel: "C1".into(),
                name: "new".into()
            }
        );
    }
    for (kind, archived) in [
        ("channel_archive", true),
        ("group_archive", true),
        ("channel_unarchive", false),
        ("group_unarchive", false),
    ] {
        conn.send(json!({"type": kind, "channel": "C1", "user": "U2"}))
            .await;
        assert_eq!(
            next_event(&mut gateway).await,
            Event::ChannelArchived {
                channel: "C1".into(),
                archived
            }
        );
    }
    for kind in ["channel_deleted", "group_deleted"] {
        conn.send(json!({"type": kind, "channel": "C1"})).await;
        assert_eq!(
            next_event(&mut gateway).await,
            Event::ChannelDeleted {
                channel: "C1".into()
            }
        );
    }
    conn.send(
        json!({"type": "member_joined_channel", "user": "U3", "channel": "C1",
        "channel_type": "C", "inviter": "U2"}),
    )
    .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::MemberJoined {
            channel: "C1".into(),
            user: "U3".into()
        }
    );
    conn.send(json!({"type": "member_left_channel", "user": "U3", "channel": "C1"}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::MemberLeft {
            channel: "C1".into(),
            user: "U3".into()
        }
    );
}

#[tokio::test]
async fn gateway_parses_subteam_events() {
    let (_server, mut gateway, mut conn) = connected().await;
    for kind in [
        "subteam_created",
        "subteam_updated",
        "subteam_deleted",
        "subteam_members_changed",
        "subteam_self_added",
        "subteam_self_removed",
    ] {
        conn.send(json!({"type": kind, "subteam": {"id": "S1"}}))
            .await;
        assert_eq!(next_event(&mut gateway).await, Event::SubteamChanged);
    }
}

#[tokio::test]
async fn gateway_keeps_topic_subtype() {
    let (_server, mut gateway, mut conn) = connected().await;
    for (subtype, text) in [
        ("channel_topic", "set the channel topic: Ship it"),
        ("channel_purpose", "set the channel purpose: Why"),
        ("channel_name", "renamed the channel from \"a\" to \"b\""),
    ] {
        conn.send(
            json!({"type": "message", "subtype": subtype, "channel": "C1",
            "user": "U2", "text": text, "topic": "Ship it", "ts": "1700000000.000100"}),
        )
        .await;
        match next_event(&mut gateway).await {
            Event::Message { channel, message } => {
                assert_eq!(channel, "C1");
                assert_eq!(message.subtype.as_deref(), Some(subtype));
                assert_eq!(message.text, text);
            }
            other => panic!("{other:?}"),
        }
    }
    // An ephemeral keeps its flag.
    conn.send(
        json!({"type": "message", "channel": "C1", "user": "USLACKBOT",
        "text": "Only you", "is_ephemeral": true, "ts": "1700000001.000100"}),
    )
    .await;
    match next_event(&mut gateway).await {
        Event::Message { message, .. } => assert!(message.is_ephemeral),
        other => panic!("{other:?}"),
    }
}
