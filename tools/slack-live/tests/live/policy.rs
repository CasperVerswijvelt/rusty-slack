//! Self-DM policy: the read allowlist, the `self` mode guards and redacted replies.

use super::*;

#[tokio::test]
async fn call_refuses_methods_off_the_read_allowlist_without_a_request() {
    let s = server().await;
    let (_tmp, mut r) = runner(&s);
    for m in [
        "chat.postMessage",
        "users.list",
        "auth.signout",
        "chat.command",
    ] {
        refused(r.step(&step(Mode::Read, m, json!({}))).await);
    }
    refused(
        r.step(&step(Mode::Read, "conversations.history", json!("C1")))
            .await,
    );
    assert!(s.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn call_returns_a_redacted_reply() {
    let s = server().await;
    Mock::given(path("/api/conversations.history"))
        .respond_with(ok(json!({"ok": true, "has_more": true, "messages": [
            {"type": "message", "user": "U0JANE1234", "text": "quarterly numbers", "ts": "1700000002.000100"},
            {"type": "message", "user": "U0JANE1234", "text": "[rusty-slack test] x", "ts": "1700000001.000100"}
        ]})))
        .mount(&s)
        .await;
    let (_tmp, mut r) = runner(&s);
    let out = r
        .step(&step(
            Mode::Read,
            "conversations.history",
            json!({"channel": "C0PUBLIC12", "limit": 2}),
        ))
        .await
        .unwrap();
    let text = out.to_string();
    for leak in ["quarterly", "U0JANE", "1700000", "rusty-slack test", TOKEN] {
        assert!(!text.contains(leak), "{leak} in {text}");
    }
    assert_eq!(out["ok"], true);
    assert_eq!(out["has_more"], true);
    assert_eq!(out["messages"][0]["text"], "str(17)");
    assert_eq!(out["messages"][0]["user"], out["messages"][1]["user"]);
    assert_eq!(out["messages"][0]["ts"], "ts(#1)");
    let sent = &calls(&s, "conversations.history").await[0];
    assert_eq!(field(sent, "channel").as_deref(), Some("C0PUBLIC12"));
    assert_eq!(field(sent, "limit").as_deref(), Some("2"));
}

#[tokio::test]
async fn self_resolves_the_dm_from_the_users_own_id_and_prefixes_text() {
    let s = server().await;
    Mock::given(path("/api/chat.postMessage"))
        .respond_with(ok(
            json!({"ok": true, "channel": DM, "ts": "1700000005.000100",
            "message": {"type": "message", "user": ME, "text": "[rusty-slack test] hello"}}),
        ))
        .mount(&s)
        .await;
    let (_tmp, mut r) = runner(&s);
    let out = r
        .step(&step(
            Mode::SelfDm,
            "chat.postMessage",
            json!({"channel": "self", "text": "hello"}),
        ))
        .await
        .unwrap();
    let open = &calls(&s, "conversations.open").await[0];
    assert_eq!(field(open, "users").as_deref(), Some(ME));
    let post = &calls(&s, "chat.postMessage").await[0];
    assert_eq!(field(post, "channel").as_deref(), Some(DM));
    assert_eq!(
        field(post, "text").as_deref(),
        Some("[rusty-slack test] hello")
    );
    // The test's own text and ts are visible; ids stay hashed.
    assert_eq!(out["message"]["text"], "[rusty-slack test] hello");
    assert_eq!(out["ts"], "1700000005.000100");
    assert!(!out.to_string().contains(DM));

    // A blocks-only post still gets a prefixed text.
    r.step(&step(
        Mode::SelfDm,
        "chat.postMessage",
        json!({"channel": "self", "blocks": []}),
    ))
    .await
    .unwrap();
    let post = &calls(&s, "chat.postMessage").await[1];
    assert_eq!(field(post, "text").as_deref(), Some(PREFIX));
}

#[tokio::test]
async fn self_refuses_any_other_conversation_or_file() {
    let s = server().await;
    let (_tmp, mut r) = runner(&s);
    let cases = [
        (
            "chat.postMessage",
            json!({"channel": "C0OTHER123", "text": "x"}),
        ),
        ("chat.postMessage", json!({"text": "no channel"})),
        (
            "reactions.add",
            json!({"channel": "self", "name": "eyes", "file": "F0ABC1234"}),
        ),
        (
            "reactions.remove",
            json!({"channel": "self", "name": "eyes", "file": "F0ABC1234"}),
        ),
        (
            "chat.postMessage",
            json!({"channel": "self", "text": "<#C0OTHER123>"}),
        ),
        (
            "files.upload",
            json!({"channel": "C0OTHER123", "content": "x"}),
        ),
        ("chat.shareMessage", json!({"channel": "self"})),
        ("users.profile.set", json!({"channel": "self"})),
    ];
    for (m, p) in cases {
        refused(r.step(&step(Mode::SelfDm, m, p)).await);
    }
    // Refused before any lookup: not even the self-DM was resolved.
    assert!(s.received_requests().await.unwrap().is_empty());
}

/// Casper's own notes in the self-DM, top-level or in a thread, are never edited, deleted,
/// unpinned, unreacted, replied to or marked read.
#[tokio::test]
async fn self_writes_touch_only_prefixed_test_messages() {
    let s = server().await;
    mount_dm_messages(&s).await;
    let cases = [
        (
            "chat.update",
            json!({"channel": "self", "ts": "$ts", "text": "edit"}),
        ),
        ("chat.delete", json!({"channel": "self", "ts": "$ts"})),
        (
            "reactions.remove",
            json!({"channel": "self", "name": "eyes", "timestamp": "$ts"}),
        ),
        (
            "pins.remove",
            json!({"channel": "self", "timestamp": "$ts"}),
        ),
        (
            "conversations.mark",
            json!({"channel": "self", "ts": "$ts"}),
        ),
        (
            "subscriptions.thread.mark",
            json!({"channel": "self", "thread_ts": "$ts", "ts": "$ts", "read": 1}),
        ),
        (
            "chat.postMessage",
            json!({"channel": "self", "text": "reply", "thread_ts": "$ts"}),
        ),
        (
            "chat.scheduleMessage",
            json!({"channel": "self", "text": "later", "post_at": 1900000000, "thread_ts": "$ts"}),
        ),
    ];
    for (m, _) in &cases {
        Mock::given(path(format!("/api/{m}")))
            .respond_with(ok(json!({"ok": true})))
            .mount(&s)
            .await;
    }
    let (_tmp, mut r) = runner(&s);
    for (m, p) in &cases {
        let with = |ts: &str| {
            let mut p = p.clone();
            for v in p.as_object_mut().unwrap().values_mut() {
                if v == "$ts" {
                    *v = json!(ts);
                }
            }
            p
        };
        for note in [NOTE_TS, NOTE_REPLY_TS] {
            let reason = refused(r.step(&step(Mode::SelfDm, m, with(note))).await);
            assert!(
                reason.contains("not a test message"),
                "{m} {note}: {reason}"
            );
        }
        let reason = refused(
            r.step(&step(Mode::SelfDm, m, with("1600000000.000000")))
                .await,
        );
        assert!(reason.contains("no message"), "{m}: {reason}");
        assert!(calls(&s, m).await.is_empty(), "{m} sent for a note");
        for own in [TEST_TS, TEST_REPLY_TS] {
            r.step(&step(Mode::SelfDm, m, with(own))).await.unwrap();
        }
        assert_eq!(calls(&s, m).await.len(), 2, "{m}");
    }
    let lookup = &calls(&s, "conversations.history").await[0];
    assert_eq!(field(lookup, "channel").as_deref(), Some(DM));
    assert_eq!(field(lookup, "inclusive").as_deref(), Some("true"));

    // Required targets: a read mark without a ts is refused.
    refused(
        r.step(&step(
            Mode::SelfDm,
            "conversations.mark",
            json!({"channel": "self"}),
        ))
        .await,
    );
    // An upload into a note's thread is refused before any upload call.
    let reason = refused(
        r.step(&step(
            Mode::SelfDm,
            "files.upload",
            json!({"content": "x", "thread_ts": NOTE_TS}),
        ))
        .await,
    );
    assert!(reason.contains("not a test message"), "{reason}");
    assert!(calls(&s, "files.getUploadURLExternal").await.is_empty());
}

/// Only scheduled messages the tool made can be deleted.
#[tokio::test]
async fn self_deletes_only_prefixed_scheduled_messages() {
    let s = server().await;
    mount_dm_messages(&s).await;
    Mock::given(path("/api/chat.deleteScheduledMessage"))
        .respond_with(ok(json!({"ok": true})))
        .mount(&s)
        .await;
    let (_tmp, mut r) = runner(&s);
    let delete = |id: &str| {
        step(
            Mode::SelfDm,
            "chat.deleteScheduledMessage",
            json!({"channel": "self", "scheduled_message_id": id}),
        )
    };
    let reason = refused(r.step(&delete("Q0NOTE1234")).await);
    assert!(reason.contains("not a test message"), "{reason}");
    refused(r.step(&delete("Q0GONE1234")).await);
    assert!(calls(&s, "chat.deleteScheduledMessage").await.is_empty());
    r.step(&delete("Q0TEST1234")).await.unwrap();
    let sent = &calls(&s, "chat.deleteScheduledMessage").await[0];
    assert_eq!(
        field(sent, "scheduled_message_id").as_deref(),
        Some("Q0TEST1234")
    );
    let list = &calls(&s, "chat.scheduledMessages.list").await[0];
    assert_eq!(field(list, "channel").as_deref(), Some(DM));
}

#[tokio::test]
async fn self_reads_show_only_prefixed_text() {
    let s = server().await;
    Mock::given(path("/api/conversations.history"))
        .respond_with(ok(json!({"ok": true, "messages": [
            {"type": "message", "text": "my private note", "ts": "1700000002.000100",
             "attachments": [{"text": "quoted secret"}]},
            {"type": "message", "text": "[rusty-slack test] probe", "ts": "1700000001.000100"}
        ]})))
        .mount(&s)
        .await;
    let (_tmp, mut r) = runner(&s);
    let out = r
        .step(&step(
            Mode::SelfDm,
            "conversations.history",
            json!({"channel": "self"}),
        ))
        .await
        .unwrap();
    assert_eq!(out["messages"][0]["text"], "str(15)");
    assert_eq!(out["messages"][0]["attachments"][0]["text"], "str(13)");
    assert_eq!(out["messages"][1]["text"], "[rusty-slack test] probe");
}

#[tokio::test]
async fn run_fills_references_from_raw_replies_but_never_self_text() {
    let s = server().await;
    Mock::given(path("/api/client.userBoot"))
        .respond_with(ok(
            json!({"ok": true, "channels": [{"id": "C0FIRST123", "name": "secret"}]}),
        ))
        .mount(&s)
        .await;
    Mock::given(path("/api/conversations.history"))
        .respond_with(ok(json!({"ok": true, "messages": [
            {"text": "leak me", "ts": "1700000001.000100"}]})))
        .mount(&s)
        .await;
    let (_tmp, mut r) = runner(&s);
    let steps: Vec<Step> = [
        json!({"call": "client.userBoot"}),
        json!({"call": "conversations.history", "params": {"channel": "$0/channels/0/id"}}),
        json!({"self": "chat.postMessage", "params": {"channel": "self", "text": "$1/messages/0/text"}}),
    ]
    .iter()
    .map(|v| Step::parse(v).unwrap())
    .collect();
    let (out, ok) = r.run(&steps).await;
    assert!(!ok);
    let sent = &calls(&s, "conversations.history").await[0];
    assert_eq!(field(sent, "channel").as_deref(), Some("C0FIRST123"));
    assert_eq!(out[1]["ok"], true);
    assert_eq!(out[2]["step"], 2);
    assert!(out[2]["refused"].as_str().unwrap().contains("text"));
    assert!(calls(&s, "chat.postMessage").await.is_empty());
    assert!(!json!(out).to_string().contains("C0FIRST123"));

    // A self step never takes even a timestamp from a read reply.
    let (_tmp, mut r) = runner(&s);
    let steps: Vec<Step> = [
        json!({"call": "conversations.history", "params": {"channel": "C0FIRST123"}}),
        json!({"self": "chat.delete", "params": {"channel": "self", "ts": "$0/messages/0/ts"}}),
    ]
    .iter()
    .map(|v| Step::parse(v).unwrap())
    .collect();
    let (out, ok) = r.run(&steps).await;
    assert!(!ok);
    assert!(
        out[1]["refused"]
            .as_str()
            .unwrap()
            .contains("earlier self step"),
        "{out:?}"
    );
    assert!(calls(&s, "chat.delete").await.is_empty());

    let many = vec![step(Mode::Read, "auth.test", json!({})); 51];
    let (out, ok) = r.run(&many).await;
    assert!(!ok && out[0]["refused"].is_string());
}
