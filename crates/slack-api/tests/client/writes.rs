use serde_json::json;
use slack_api::{Error, Reaction};
use wiremock::matchers::{body_string_contains, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use crate::support::*;

#[tokio::test]
async fn post_message_sends_channel_text_and_thread_fields() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/chat.postMessage"))
        .and(body_string_contains("channel=C0GENERAL"))
        .and(body_string_contains("text=Hello+%26amp%3B+welcome"))
        .and(body_string_contains("thread_ts=1700000300.000300"))
        .and(body_string_contains("reply_broadcast=true"))
        .respond_with(ok_json("post_message.json"))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(path("/api/chat.postMessage"))
        .and(body_string_contains("text=top"))
        .respond_with(ok_json("post_message.json"))
        .expect(2)
        .mount(&server)
        .await;
    Mock::given(path("/api/chat.postMessage"))
        .and(body_string_contains("text=reply"))
        .respond_with(ok_json("post_message.json"))
        .expect(1)
        .mount(&server)
        .await;

    let c = client(&server);
    c.post_message(
        "C0GENERAL",
        "Hello &amp; welcome",
        Some("1700000300.000300"),
        true,
    )
    .await
    .unwrap();
    // No thread: neither thread field is sent, and broadcast without a thread is dropped.
    c.post_message("C0GENERAL", "top", None, false)
        .await
        .unwrap();
    c.post_message("C0GENERAL", "top", None, true)
        .await
        .unwrap();
    // Reply without broadcast: thread_ts only.
    c.post_message("C0GENERAL", "reply", Some("1700000300.000300"), false)
        .await
        .unwrap();

    let requests = server.received_requests().await.unwrap();
    for r in &requests[1..3] {
        let body = String::from_utf8_lossy(&r.body);
        assert!(!body.contains("thread_ts"), "{body}");
        assert!(!body.contains("reply_broadcast"), "{body}");
    }
    let reply = String::from_utf8_lossy(&requests[3].body);
    assert!(reply.contains("thread_ts=1700000300.000300"), "{reply}");
    assert!(!reply.contains("reply_broadcast"), "{reply}");
}

#[tokio::test]
async fn post_message_returns_posted_message() {
    let server = MockServer::start().await;
    Mock::given(path("/api/chat.postMessage"))
        .respond_with(ok_json("post_message.json"))
        .mount(&server)
        .await;

    let posted = client(&server)
        .post_message("C0GENERAL", "Hello", Some("1700000300.000300"), false)
        .await
        .unwrap();
    assert_eq!(posted.ts, "1700000500.000500");
    assert_eq!(posted.user.as_deref(), Some("U0ALICE"));
    assert_eq!(posted.text, "Hello &amp; welcome");
    assert_eq!(posted.thread_ts.as_deref(), Some("1700000300.000300"));
    assert!(posted.reactions.is_empty());
}

#[tokio::test]
async fn post_message_takes_ts_from_reply_when_message_lacks_it() {
    let server = MockServer::start().await;
    Mock::given(path("/api/chat.postMessage"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"ok":true,"channel":"C0GENERAL","ts":"1700000600.000600",
                "message":{"type":"message","user":"U0ALICE","text":"hi"}}"#,
            "application/json",
        ))
        .mount(&server)
        .await;

    let posted = client(&server)
        .post_message("C0GENERAL", "hi", None, false)
        .await
        .unwrap();
    assert_eq!(posted.ts, "1700000600.000600");
    assert_eq!(posted.text, "hi");
}

/// Slack took it: an error here would invite a second send.
#[tokio::test]
async fn a_post_with_an_odd_reply_is_still_sent() {
    for (reply, ts) in [
        (json!({"ok": true}), ""),
        (json!({"ok": 1, "ts": null, "message": []}), ""),
        (
            json!({"ok": "true", "ts": 1700000500.0005}),
            "1700000500.000500",
        ),
        (
            json!({"ok": true, "message": {"text": 7, "ts": "1700000500.000500"}}),
            "1700000500.000500",
        ),
    ] {
        let server = MockServer::start().await;
        Mock::given(path("/api/chat.postMessage"))
            .respond_with(ResponseTemplate::new(200).set_body_json(&reply))
            .expect(1)
            .mount(&server)
            .await;
        let posted = (client(&server).post_message("C0GENERAL", "hi", None, false))
            .await
            .unwrap_or_else(|e| panic!("{reply}: {e}"));
        assert_eq!(posted.ts, ts, "{reply}");
        assert_eq!(posted.text, "hi", "{reply}");
    }
}

#[tokio::test]
async fn a_refused_post_is_an_error_however_it_says_so() {
    for ok in [json!(false), json!(0), json!("false"), json!(null)] {
        let server = MockServer::start().await;
        let reply = json!({"ok": ok, "error": "is_archived"});
        Mock::given(path("/api/chat.postMessage"))
            .respond_with(ResponseTemplate::new(200).set_body_json(&reply))
            .mount(&server)
            .await;
        let e = (client(&server).post_message("C0GENERAL", "hi", None, false))
            .await
            .unwrap_err();
        assert!(e.to_string().contains("is_archived"), "{reply}: {e}");
    }
}

#[tokio::test]
async fn a_new_section_without_an_id_is_looked_up() {
    let server = MockServer::start().await;
    Mock::given(path("/api/users.channelSections.create"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"ok": true})))
        .expect(1)
        .mount(&server)
        .await;
    let section = |id: &str, name: &str, updated: i64| json!({"channel_section_id": id, "name": name, "type": "standard", "last_updated": updated});
    let list = json!({"ok": true, "channel_sections": [
        section("L0OLD", "Plans", 1700000000),
        section("L0NEW", "Plans", 1700000900),
        section("L0OTHER", "Other", 1700000950),
    ]});
    Mock::given(path("/api/users.channelSections.list"))
        .respond_with(ResponseTemplate::new(200).set_body_json(list))
        .mount(&server)
        .await;
    let id = client(&server).create_section("Plans", "").await.unwrap();
    assert_eq!(id, "L0NEW");
}

#[tokio::test]
async fn update_and_delete_send_channel_and_ts() {
    let server = MockServer::start().await;
    Mock::given(path("/api/chat.update"))
        .and(body_string_contains("channel=C0GENERAL"))
        .and(body_string_contains("ts=1700000400.000400"))
        .and(body_string_contains("text=Lunch+at+one"))
        .respond_with(ok_json("ok.json"))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(path("/api/chat.delete"))
        .and(body_string_contains("channel=C0GENERAL"))
        .and(body_string_contains("ts=1700000400.000400"))
        .respond_with(ok_json("ok.json"))
        .expect(1)
        .mount(&server)
        .await;

    let c = client(&server);
    c.update_message("C0GENERAL", "1700000400.000400", "Lunch at one")
        .await
        .unwrap();
    c.delete_message("C0GENERAL", "1700000400.000400")
        .await
        .unwrap();
}

#[tokio::test]
async fn mark_sends_channel_and_ts() {
    let server = MockServer::start().await;
    Mock::given(path("/api/conversations.mark"))
        .and(body_string_contains("channel=D0BOB"))
        .and(body_string_contains("ts=1700000400.000400"))
        .respond_with(ok_json("ok.json"))
        .expect(1)
        .mount(&server)
        .await;

    client(&server)
        .mark("D0BOB", "1700000400.000400")
        .await
        .unwrap();
}

#[tokio::test]
async fn add_reaction_already_reacted_is_ok() {
    let server = MockServer::start().await;
    Mock::given(path("/api/reactions.add"))
        .and(body_string_contains("channel=C0GENERAL"))
        .and(body_string_contains("timestamp=1700000400.000400"))
        .and(body_string_contains("name=%2B1"))
        .respond_with(slack_error("already_reacted"))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(path("/api/reactions.add"))
        .and(body_string_contains("name=tada"))
        .respond_with(ok_json("ok.json"))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(path("/api/reactions.add"))
        .and(body_string_contains("name=nope"))
        .respond_with(slack_error("invalid_name"))
        .mount(&server)
        .await;

    let c = client(&server);
    c.add_reaction("C0GENERAL", "1700000400.000400", "+1")
        .await
        .unwrap();
    c.add_reaction("C0GENERAL", "1700000400.000400", "tada")
        .await
        .unwrap();
    match c
        .add_reaction("C0GENERAL", "1700000400.000400", "nope")
        .await
    {
        Err(Error::Slack { code }) => assert_eq!(code, "invalid_name"),
        other => panic!("expected Slack error, got {other:?}"),
    }
}

#[tokio::test]
async fn remove_reaction_no_reaction_is_ok() {
    let server = MockServer::start().await;
    Mock::given(path("/api/reactions.remove"))
        .and(body_string_contains("channel=C0GENERAL"))
        .and(body_string_contains("timestamp=1700000400.000400"))
        .and(body_string_contains("name=-1"))
        .respond_with(slack_error("no_reaction"))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(path("/api/reactions.remove"))
        .and(body_string_contains("name=tada"))
        .respond_with(ok_json("ok.json"))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(path("/api/reactions.remove"))
        .and(body_string_contains("name=gone"))
        .respond_with(slack_error("message_not_found"))
        .mount(&server)
        .await;

    let c = client(&server);
    c.remove_reaction("C0GENERAL", "1700000400.000400", "-1")
        .await
        .unwrap();
    c.remove_reaction("C0GENERAL", "1700000400.000400", "tada")
        .await
        .unwrap();
    assert!(matches!(
        c.remove_reaction("C0GENERAL", "1700000400.000400", "gone")
            .await,
        Err(Error::Slack { .. })
    ));
}

#[tokio::test]
async fn replies_parse_parent_and_replies() {
    let server = MockServer::start().await;
    Mock::given(path("/api/conversations.replies"))
        .and(body_string_contains("channel=C0GENERAL"))
        .and(body_string_contains("ts=1700000300.000300"))
        .and(body_string_contains("limit=200"))
        .and(body_string_contains("cursor=xyz"))
        .respond_with(ok_json("replies.json"))
        .expect(1)
        .mount(&server)
        .await;

    let page = client(&server)
        .replies("C0GENERAL", "1700000300.000300", 200, Some("xyz"))
        .await
        .unwrap();
    // Slack skips replies when `oldest` and a cursor page together: never sent.
    for r in server.received_requests().await.unwrap() {
        let body = String::from_utf8_lossy(&r.body);
        assert!(
            !body.contains("oldest=") && !body.contains("latest="),
            "{body}"
        );
    }
    assert!(page.has_more);
    assert_eq!(page.next_cursor.as_deref(), Some("cmVwbHlfY3Vyc29y"));
    let ts: Vec<_> = page.messages.iter().map(|m| m.ts.as_str()).collect();
    assert_eq!(
        ts,
        [
            "1700000300.000300",
            "1700000310.000000",
            "1700000350.000000"
        ]
    );
    let parent = &page.messages[0];
    assert_eq!(parent.reply_count, 2);
    assert_eq!(parent.latest_reply.as_deref(), Some("1700000350.000000"));
    assert_eq!(parent.reactions[0].name, "eyes");
    for reply in &page.messages[1..] {
        assert_eq!(reply.thread_ts.as_deref(), Some("1700000300.000300"));
        assert_eq!(reply.reply_count, 0);
    }
    assert_eq!(
        page.messages[2].subtype.as_deref(),
        Some("thread_broadcast")
    );
}

#[tokio::test]
async fn message_parses_reactions_and_latest_reply() {
    let server = MockServer::start().await;
    Mock::given(path("/api/conversations.history"))
        .respond_with(ok_json("history.json"))
        .mount(&server)
        .await;
    Mock::given(path("/api/conversations.replies"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"ok":true,"messages":[{"ts":"1.0","text":"x","reactions":null,"latest_reply":null}]}"#,
            "application/json",
        ))
        .mount(&server)
        .await;

    let c = client(&server);
    let page = c
        .conversation_history("C0GENERAL", 100, None)
        .await
        .unwrap();
    let thread = &page.messages[1];
    assert_eq!(thread.latest_reply.as_deref(), Some("1700000350.000000"));
    assert_eq!(
        thread.reactions,
        [
            Reaction {
                name: "+1".into(),
                count: 3,
                users: vec!["U0ALICE".into(), "U0BOB".into(), "U0CAROL".into()],
            },
            Reaction {
                name: "white_check_mark::skin-tone-2".into(),
                count: 1,
                users: vec!["U0BOB".into()],
            },
        ]
    );
    // A message without reactions or replies.
    assert!(page.messages[0].reactions.is_empty());
    assert_eq!(page.messages[0].latest_reply, None);

    // `null` reads as empty.
    let nulls = c.replies("C0GENERAL", "1.0", 10, None).await.unwrap();
    assert!(nulls.messages[0].reactions.is_empty());
    assert_eq!(nulls.messages[0].latest_reply, None);
}

#[test]
fn a_parent_names_its_repliers() {
    let users = |json: &str| {
        let m: slack_api::Message = serde_json::from_str(json).unwrap();
        m.reply_users
    };
    assert_eq!(
        users(r#"{"ts":"1.0","reply_users":["U1","U2"]}"#),
        ["U1", "U2"]
    );
    // Missing or of another type: nobody, and the message still reads.
    for json in [
        r#"{"ts":"1.0"}"#,
        r#"{"ts":"1.0","reply_users":null}"#,
        r#"{"ts":"1.0","reply_users":"U1"}"#,
        r#"{"ts":"1.0","reply_users":{"a":1}}"#,
    ] {
        assert!(users(json).is_empty(), "{json}");
    }
}
