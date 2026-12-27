use std::time::Duration;

use serde_json::{Value, json};
use slack_api::{EmojiChange, EmojiValue, Event, GatewayEvent, OutFrame, Presence, User};

use crate::support::*;

#[tokio::test]
async fn presence_change_single_and_batched_forms() {
    let (_server, mut gateway, mut conn) = connected().await;

    conn.send(json!({"type": "presence_change", "user": "U1", "presence": "away"}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::PresenceChange {
            users: vec!["U1".into()],
            presence: Presence::Away
        }
    );
    conn.send(json!({"type": "presence_change", "users": ["U1", "U2"], "presence": "active"}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::PresenceChange {
            users: vec!["U1".into(), "U2".into()],
            presence: Presence::Active
        }
    );
    // Dropped: an unknown presence value, no users at all.
    conn.send(json!({"type": "presence_change", "user": "U1", "presence": "busy"}))
        .await;
    conn.send(json!({"type": "presence_change", "presence": "away"}))
        .await;
    conn.send(json!({"type": "presence_change", "users": [], "presence": "away"}))
        .await;
    conn.send(json!({"type": "presence_change", "users": ["U3"], "presence": "away"}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::PresenceChange {
            users: vec!["U3".into()],
            presence: Presence::Away
        }
    );
}

#[tokio::test]
async fn manual_presence_change_parsed() {
    let (_server, mut gateway, mut conn) = connected().await;
    conn.send(json!({"type": "manual_presence_change", "presence": "away"}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::ManualPresenceChange {
            presence: Presence::Away
        }
    );
    conn.send(json!({"type": "manual_presence_change", "presence": "active"}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::ManualPresenceChange {
            presence: Presence::Active
        }
    );
}

#[tokio::test]
async fn user_typing_parsed_with_optional_thread() {
    let (_server, mut gateway, mut conn) = connected().await;
    conn.send(json!({"type": "user_typing", "channel": "C1", "user": "U1", "id": 7}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::UserTyping {
            channel: "C1".into(),
            user: "U1".into(),
            thread_ts: None
        }
    );
    conn.send(json!({"type": "user_typing", "channel": "C1", "user": "U2",
        "thread_ts": "1.000100"}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::UserTyping {
            channel: "C1".into(),
            user: "U2".into(),
            thread_ts: Some("1.000100".into())
        }
    );
}

#[tokio::test]
async fn im_created_mpim_joined_im_close_parsed() {
    let (_server, mut gateway, mut conn) = connected().await;
    conn.send(json!({"type": "im_created", "user": "U1",
        "channel": {"id": "D1", "is_im": true, "user": "U1"}}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::ImCreated {
            channel: "D1".into(),
            user: Some("U1".into())
        }
    );
    // The peer from the channel object, and a plain channel id.
    conn.send(json!({"type": "im_created", "channel": {"id": "D2", "user": "U2"}}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::ImCreated {
            channel: "D2".into(),
            user: Some("U2".into())
        }
    );
    conn.send(json!({"type": "im_created", "channel": "D3"}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::ImCreated {
            channel: "D3".into(),
            user: None
        }
    );
    conn.send(
        json!({"type": "mpim_joined", "channel": {"id": "G1", "is_mpim": true,
        "members": ["U1", "U2", "U3"]}}),
    )
    .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::MpimJoined {
            channel: "G1".into()
        }
    );
    conn.send(json!({"type": "im_close", "user": "U1", "channel": "D1"}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::ImClose {
            channel: "D1".into()
        }
    );
}

#[tokio::test]
async fn im_open_mpim_open_and_mpim_close_parsed() {
    let (_server, mut gateway, mut conn) = connected().await;
    // As Slack documents im_open.
    conn.send(json!({"type": "im_open", "user": "U024BE7LH", "channel": "D024BE91L"}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::ImOpen {
            channel: "D024BE91L".into(),
            user: Some("U024BE7LH".into())
        }
    );
    conn.send(json!({"type": "im_open", "channel": {"id": "D2"}}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::ImOpen {
            channel: "D2".into(),
            user: None
        }
    );
    conn.send(json!({"type": "mpim_open", "channel": "G1"}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::MpimOpen {
            channel: "G1".into()
        }
    );
    // Without a channel it is dropped.
    conn.send(json!({"type": "mpim_close", "user": "U1"})).await;
    conn.send(json!({"type": "mpim_close", "user": "U1", "channel": "G1"}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::MpimClose {
            channel: "G1".into()
        }
    );
}

#[tokio::test]
async fn user_change_parsed() {
    let (_server, mut gateway, mut conn) = connected().await;
    // Hand-written from the documented RTM shape: the same user object as `users.info`.
    conn.send(json!({"type": "user_change", "user": {
        "id": "U1", "team_id": "T1", "name": "alice", "deleted": false,
        "real_name": "Alice New", "is_bot": false, "updated": 1700000001,
        "profile": {"real_name": "Alice New", "display_name": "ali",
            "image_48": "https://avatars.example/U1_48.png",
            "image_72": "https://avatars.example/U1_72.png"}
    }}))
    .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::UserChange(User {
            id: "U1".into(),
            name: "alice".into(),
            real_name: Some("Alice New".into()),
            display_name: Some("ali".into()),
            is_bot: false,
            deleted: false,
            avatar_url: Some("https://avatars.example/U1_72.png".into()),
            ..Default::default()
        })
    );
    // Without a user or its id the frame is dropped. Without its handle it is a partial user,
    // which would blank the cached names: read as a changed profile.
    conn.send(json!({"type": "user_change"})).await;
    conn.send(json!({"type": "user_change", "user": {"name": "x"}}))
        .await;
    conn.send(json!({"type": "user_change", "user": {"id": "U2"}}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::UserProfileChanged(User {
            id: "U2".into(),
            ..Default::default()
        })
    );
    conn.send(json!({"type": "user_change", "user": {"id": "U3", "name": "carol"}}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::UserChange(User {
            id: "U3".into(),
            name: "carol".into(),
            real_name: None,
            display_name: None,
            is_bot: false,
            deleted: false,
            avatar_url: None,
            ..Default::default()
        })
    );
}

#[tokio::test]
async fn pref_change_parsed() {
    let (_server, mut gateway, mut conn) = connected().await;
    conn.send(json!({"type": "pref_change", "name": "muted_channels", "value": "C1,C2"}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::PrefChange {
            name: "muted_channels".into(),
            value: json!("C1,C2")
        }
    );
    // A pref without a value reads as null; one without a name is dropped.
    conn.send(json!({"type": "pref_change", "value": true}))
        .await;
    conn.send(json!({"type": "pref_change", "name": "dnd_enabled"}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::PrefChange {
            name: "dnd_enabled".into(),
            value: Value::Null
        }
    );
}

#[tokio::test]
async fn sender_writes_presence_sub_and_typing_frames() {
    let (_server, gateway, mut conn) = connected().await;
    let sender = gateway.sender();

    assert!(sender.send(OutFrame::PresenceSub {
        ids: vec!["U1".into(), "U2".into()]
    }));
    assert_eq!(
        conn.recv().await,
        Some(json!({"type": "presence_sub", "ids": ["U1", "U2"], "id": 1}))
    );
    assert!(sender.clone().send(OutFrame::PresenceQuery {
        ids: vec!["U3".into()]
    }));
    assert_eq!(
        conn.recv().await,
        Some(json!({"type": "presence_query", "ids": ["U3"], "id": 2}))
    );
    assert!(sender.send(OutFrame::Typing {
        channel: "C1".into(),
        thread_ts: None
    }));
    assert_eq!(
        conn.recv().await,
        Some(json!({"type": "typing", "channel": "C1", "id": 3}))
    );
    assert!(sender.send(OutFrame::Typing {
        channel: "C1".into(),
        thread_ts: Some("1.000100".into())
    }));
    assert_eq!(
        conn.recv().await,
        Some(json!({"type": "typing", "channel": "C1", "thread_ts": "1.000100", "id": 4}))
    );
}

#[tokio::test]
async fn frames_queued_while_disconnected_are_dropped() {
    let mut server = Server::accept_all().await;
    let mut config = server.config();
    config.backoff_initial = Duration::from_millis(300);
    config.backoff_max = Duration::from_millis(300);
    let mut gateway = server.gateway(config);
    let sender = gateway.sender();
    let mut conn = server.conn().await;
    conn.hello().await;
    assert_eq!(next(&mut gateway).await, Some(GatewayEvent::Connected));
    drop(conn);
    retry_in(&mut gateway).await;

    // Queued during the backoff wait: stale by the time the next connection is up.
    assert!(sender.send(OutFrame::Typing {
        channel: "C1".into(),
        thread_ts: None
    }));
    let mut conn = server.conn().await;
    conn.hello().await;
    assert_eq!(next(&mut gateway).await, Some(GatewayEvent::Connected));
    assert!(sender.send(OutFrame::PresenceSub {
        ids: vec!["U1".into()]
    }));
    // The id counter starts again on each connection.
    assert_eq!(
        conn.recv().await,
        Some(json!({"type": "presence_sub", "ids": ["U1"], "id": 1}))
    );
}

#[tokio::test]
async fn frames_before_hello_are_dropped() {
    let mut server = Server::accept_all().await;
    let mut gateway = server.gateway(server.config());
    let sender = gateway.sender();
    let mut conn = server.conn().await;
    // Let the client reach its read loop, so the frame is queued on a live socket.
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(sender.send(OutFrame::Typing {
        channel: "C1".into(),
        thread_ts: None
    }));
    tokio::time::sleep(Duration::from_millis(100)).await;
    conn.hello().await;
    assert_eq!(next(&mut gateway).await, Some(GatewayEvent::Connected));
    assert!(sender.send(OutFrame::PresenceSub {
        ids: vec!["U1".into()]
    }));
    // The first frame the server sees is the one sent after hello.
    assert_eq!(
        conn.recv().await,
        Some(json!({"type": "presence_sub", "ids": ["U1"], "id": 1}))
    );
}

#[tokio::test]
async fn sender_after_shutdown_returns_false() {
    let (_server, gateway, _conn) = connected().await;
    let sender = gateway.sender();
    gateway.shutdown();
    assert!(!sender.send(OutFrame::PresenceSub {
        ids: vec!["U1".into()]
    }));

    // Also once the gateway stopped on an auth failure.
    let server = Server::start(|_| Some(401)).await;
    let mut gateway = server.gateway(server.config());
    let sender = gateway.sender();
    assert_eq!(next(&mut gateway).await, Some(GatewayEvent::AuthFailed));
    assert_eq!(next(&mut gateway).await, None);
    assert!(!sender.send(OutFrame::Typing {
        channel: "C1".into(),
        thread_ts: None
    }));
}

#[tokio::test]
async fn emoji_changed_by_subtype() {
    let (_server, mut gateway, mut conn) = connected().await;
    let url = "https://emoji.slack-edge.com/T/a/1.png";
    let mut seen = Vec::new();
    for event in [
        json!({"subtype": "add", "name": "a", "value": url}),
        json!({"subtype": "add", "name": "b", "value": "alias:a"}),
        json!({"subtype": "remove", "names": ["a", "b"]}),
        json!({"subtype": "rename", "old_name": "a", "new_name": "c", "value": url}),
        json!({"subtype": "rename", "old_name": "a", "new_name": "c"}),
        // Read again: no subtype, an unknown one, a field missing.
        json!({}),
        json!({"subtype": "recoloured", "name": "a"}),
        json!({"subtype": "add", "name": "a"}),
        json!({"subtype": "remove", "names": []}),
    ] {
        let mut event = event;
        event["type"] = "emoji_changed".into();
        conn.send(event).await;
        let Event::EmojiChanged(change) = next_event(&mut gateway).await else {
            panic!("not an emoji change");
        };
        seen.push(change);
    }
    let image = EmojiValue::Url(url.into());
    let rename = |value| EmojiChange::Rename {
        old_name: "a".into(),
        new_name: "c".into(),
        value,
    };
    let add = |name: &str, value| EmojiChange::Add {
        name: name.into(),
        value,
    };
    assert_eq!(
        seen,
        [
            add("a", image.clone()),
            add("b", EmojiValue::Alias("a".into())),
            EmojiChange::Remove {
                names: vec!["a".into(), "b".into()]
            },
            rename(Some(image)),
            rename(None),
            EmojiChange::Reload,
            EmojiChange::Reload,
            EmojiChange::Reload,
            EmojiChange::Reload,
        ]
    );
}
