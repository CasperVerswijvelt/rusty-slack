//! Threads, activity, `messages.list` and thread counts against a local `wiremock` server.
//! No network.

mod common;

use common::{client, field, json_field, ok_body, ok_json, requests};
use serde_json::json;
use slack_api::ActivityKind;
use wiremock::matchers::{body_string_contains, path};
use wiremock::{Mock, MockServer};

#[tokio::test]
async fn threads_view_parses_root_and_replies() {
    let server = MockServer::start().await;
    Mock::given(path("/api/subscriptions.thread.getView"))
        .respond_with(ok_json("threads_view.json"))
        .mount(&server)
        .await;

    let view = client(&server).threads_view(None, 20).await.unwrap();
    assert!(view.has_more);
    assert_eq!(view.max_ts.as_deref(), Some("1700000900.000900"));
    assert_eq!(view.total_unread_replies, 3);
    assert_eq!(view.new_threads_count, 1);
    // The thread whose root has no channel is dropped.
    assert_eq!(view.threads.len(), 2);

    let first = &view.threads[0];
    assert_eq!(first.channel, "C0GENERAL");
    assert_eq!(first.root.ts, "1700000100.000100");
    assert_eq!(first.root.text, "Release plan for Friday");
    assert_eq!(first.root.reply_count, 5);
    assert_eq!(
        first.root.latest_reply.as_deref(),
        Some("1700000900.000900")
    );
    assert_eq!(first.last_read.as_deref(), Some("1700000300.000300"));
    assert!(first.subscribed);
    let latest: Vec<_> = first.latest_replies.iter().map(|m| m.ts.as_str()).collect();
    assert_eq!(latest, ["1700000800.000800", "1700000900.000900"]);
    // The reply without a ts is dropped.
    assert_eq!(first.unread_replies.as_ref().map(Vec::len), Some(2));

    let second = &view.threads[1];
    assert_eq!(second.channel, "D0BOB");
    // `null` reads as absent, as a real thread without the key does.
    assert_eq!(second.unread_replies, None);
    assert_eq!(second.latest_replies[0].user.as_deref(), Some("U0ALICE"));
}

#[tokio::test]
async fn threads_view_sends_current_ts() {
    let server = MockServer::start().await;
    Mock::given(path("/api/subscriptions.thread.getView"))
        .respond_with(ok_body(r#"{"ok":true,"threads":[]}"#))
        .expect(2)
        .mount(&server)
        .await;

    let c = client(&server);
    let empty = c.threads_view(None, 20).await.unwrap();
    assert!(empty.threads.is_empty() && !empty.has_more);
    c.threads_view(Some("1700000700.000700"), 10).await.unwrap();

    let sent = requests(&server, "subscriptions.thread.getView").await;
    for request in &sent {
        assert_eq!(
            field(request, "fetch_threads_state").as_deref(),
            Some("true")
        );
        assert_eq!(field(request, "priority_mode").as_deref(), Some("all"));
    }
    assert_eq!(field(&sent[0], "limit").as_deref(), Some("20"));
    assert_eq!(field(&sent[0], "current_ts"), None);
    assert_eq!(field(&sent[1], "limit").as_deref(), Some("10"));
    assert_eq!(
        field(&sent[1], "current_ts").as_deref(),
        Some("1700000700.000700")
    );
}

#[tokio::test]
async fn thread_mark_sends_read_flag() {
    let server = MockServer::start().await;
    Mock::given(path("/api/subscriptions.thread.mark"))
        .respond_with(ok_json("ok.json"))
        .expect(2)
        .mount(&server)
        .await;

    let c = client(&server);
    c.thread_mark("C0GENERAL", "1700000100.000100", "1700000900.000900", true)
        .await
        .unwrap();
    c.thread_mark("C0GENERAL", "1700000100.000100", "1700000800.000800", false)
        .await
        .unwrap();

    let sent = requests(&server, "subscriptions.thread.mark").await;
    assert_eq!(field(&sent[0], "channel").as_deref(), Some("C0GENERAL"));
    assert_eq!(
        field(&sent[0], "thread_ts").as_deref(),
        Some("1700000100.000100")
    );
    assert_eq!(field(&sent[0], "ts").as_deref(), Some("1700000900.000900"));
    assert_eq!(field(&sent[0], "read").as_deref(), Some("1"));
    assert_eq!(field(&sent[1], "read").as_deref(), Some("0"));
}

#[tokio::test]
async fn activity_feed_parses_mention_thread_reaction() {
    let server = MockServer::start().await;
    Mock::given(path("/api/activity.feed"))
        .respond_with(ok_json("activity_feed.json"))
        .expect(1)
        .mount(&server)
        .await;

    let page = client(&server)
        .activity_feed(
            &["at_user", "thread_v2", "message_reaction"],
            Some("abc"),
            30,
        )
        .await
        .unwrap();
    let sent = requests(&server, "activity.feed").await;
    assert_eq!(
        field(&sent[0], "types").as_deref(),
        Some("at_user,thread_v2,message_reaction")
    );
    assert_eq!(field(&sent[0], "mode").as_deref(), Some("chrono_v1"));
    assert_eq!(field(&sent[0], "limit").as_deref(), Some("30"));
    assert_eq!(field(&sent[0], "cursor").as_deref(), Some("abc"));

    assert_eq!(page.next_cursor.as_deref(), Some("next-page"));
    // The item without a key is dropped.
    assert_eq!(page.items.len(), 4);

    let mention = &page.items[0];
    assert_eq!(mention.kind, ActivityKind::Mention);
    assert_eq!(mention.item_type, "at_user");
    assert_eq!(mention.key, "at_user-C0GENERAL-1700000900.000900");
    assert_eq!(mention.feed_ts, "1700000900.000900");
    assert!(mention.is_unread);
    assert_eq!(mention.channel.as_deref(), Some("C0GENERAL"));
    assert_eq!(mention.ts.as_deref(), Some("1700000900.000900"));
    assert_eq!(mention.thread_ts.as_deref(), Some("1700000100.000100"));
    assert_eq!(mention.author.as_deref(), Some("U0BOB"));

    let thread = &page.items[1];
    assert_eq!(thread.kind, ActivityKind::Thread);
    assert!(!thread.is_unread);
    assert_eq!(thread.channel.as_deref(), Some("C0GENERAL"));
    assert_eq!(thread.thread_ts.as_deref(), Some("1700000100.000100"));
    assert_eq!(thread.ts.as_deref(), Some("1700000800.000800"));
    assert_eq!(thread.unread_replies, 2);

    let reaction = &page.items[2];
    assert_eq!(reaction.kind, ActivityKind::Reaction);
    // A numeric feed_ts is kept as text.
    assert_eq!(reaction.feed_ts, "1700000700");
    assert_eq!(reaction.channel.as_deref(), Some("C0ALPHA"));
    assert_eq!(reaction.author.as_deref(), Some("U0ALICE"));
    assert_eq!(reaction.reaction.as_deref(), Some("tada"));
    assert_eq!(reaction.reactor.as_deref(), Some("U0CAROL"));

    // `keyword` counts as a mention.
    assert_eq!(page.items[3].kind, ActivityKind::Mention);
}

#[tokio::test]
async fn activity_feed_unknown_type_is_other() {
    let server = MockServer::start().await;
    Mock::given(path("/api/activity.feed"))
        .respond_with(ok_json("activity_feed_other.json"))
        .mount(&server)
        .await;

    let page = client(&server).activity_feed(&[], None, 20).await.unwrap();
    assert_eq!(page.next_cursor, None);
    let item = &page.items[0];
    assert_eq!(
        item.kind,
        ActivityKind::Other("list_record_assigned".into())
    );
    assert_eq!(item.channel, None);
    assert_eq!(item.ts, None);
    let sent = requests(&server, "activity.feed").await;
    assert_eq!(field(&sent[0], "cursor"), None);
}

#[tokio::test]
async fn activity_mark_read_sends_entries_json() {
    let server = MockServer::start().await;
    Mock::given(path("/api/activity.feed"))
        .respond_with(ok_json("activity_feed.json"))
        .mount(&server)
        .await;
    Mock::given(path("/api/activity.markRead"))
        .respond_with(ok_json("ok.json"))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(path("/api/activity.markUnread"))
        .respond_with(ok_json("ok.json"))
        .expect(1)
        .mount(&server)
        .await;

    let c = client(&server);
    let page = c.activity_feed(&["at_user"], None, 20).await.unwrap();
    let entries: Vec<_> = page.items[..2].iter().map(|i| i.entry()).collect();
    c.activity_mark(&entries, true).await.unwrap();
    c.activity_mark(&entries[..1], false).await.unwrap();

    let read = requests(&server, "activity.markRead").await;
    assert_eq!(
        json_field(&read[0], "entries"),
        json!([
            {"type": "at_user", "key": "at_user-C0GENERAL-1700000900.000900",
             "feed_ts": "1700000900.000900"},
            {"type": "thread_v2", "key": "thread_v2-C0GENERAL-1700000100.000100",
             "feed_ts": "1700000800.000800"}
        ])
    );
    let unread = requests(&server, "activity.markUnread").await;
    assert_eq!(
        json_field(&unread[0], "entries"),
        json!([{"type": "at_user", "key": "at_user-C0GENERAL-1700000900.000900",
                "feed_ts": "1700000900.000900"}])
    );
}

#[tokio::test]
async fn messages_list_sends_message_ids_json() {
    let server = MockServer::start().await;
    Mock::given(path("/api/messages.list"))
        .and(body_string_contains("org_wide_aware=true"))
        .respond_with(ok_json("messages_list.json"))
        .expect(1)
        .mount(&server)
        .await;

    let ids = [
        (
            "C0GENERAL".to_owned(),
            vec![
                "1700000900.000900".to_owned(),
                "1700000100.000100".to_owned(),
            ],
        ),
        ("C0ALPHA".to_owned(), vec!["1700000600.000600".to_owned()]),
    ];
    let found = client(&server).messages_list(&ids).await.unwrap();
    let sent = requests(&server, "messages.list").await;
    assert_eq!(
        json_field(&sent[0], "message_ids"),
        json!([
            {"channel": "C0GENERAL", "timestamps": ["1700000900.000900", "1700000100.000100"]},
            {"channel": "C0ALPHA", "timestamps": ["1700000600.000600"]}
        ])
    );
    assert_eq!(found["C0GENERAL"].len(), 2);
    assert_eq!(found["C0GENERAL"][0].text, "Hey <@U0ALICE>");
    // The message without a ts is dropped.
    assert_eq!(found["C0ALPHA"].len(), 1);
    assert_eq!(found["C0ALPHA"][0].reactions[0].name, "tada");
}

#[tokio::test]
async fn messages_list_chunks_over_eight_channels() {
    let server = MockServer::start().await;
    Mock::given(path("/api/messages.list"))
        .and(body_string_contains("C1%22"))
        .respond_with(ok_body(
            r#"{"ok":true,"messages_data":{"C1":{"messages":[{"ts":"1.1","text":"one"}]}}}"#,
        ))
        .with_priority(1)
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(path("/api/messages.list"))
        .respond_with(ok_body(
            r#"{"ok":true,"messages_data":{"C9":{"messages":[{"ts":"9.9","text":"nine"}]}}}"#,
        ))
        .expect(1)
        .mount(&server)
        .await;

    let ids: Vec<_> = (1..=9)
        .map(|n| (format!("C{n}"), vec![format!("{n}.{n}")]))
        .collect();
    let found = client(&server).messages_list(&ids).await.unwrap();
    let sent = requests(&server, "messages.list").await;
    assert_eq!(sent.len(), 2);
    let channels = |n: usize| -> Vec<String> {
        json_field(&sent[n], "message_ids")
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["channel"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(
        channels(0),
        (1..=8).map(|n| format!("C{n}")).collect::<Vec<_>>()
    );
    assert_eq!(channels(1), ["C9"]);
    assert_eq!(found["C1"][0].text, "one");
    assert_eq!(found["C9"][0].text, "nine");

    // Nothing to fetch makes no call.
    let none = client(&server).messages_list(&[]).await.unwrap();
    assert!(none.is_empty());
    assert_eq!(requests(&server, "messages.list").await.len(), 2);
}

#[tokio::test]
async fn counts_parses_thread_unreads() {
    let server = MockServer::start().await;
    Mock::given(path("/api/client.counts"))
        .and(body_string_contains("thread_counts_by_channel=true"))
        .respond_with(ok_body(
            r#"{"ok":true,"threads":{"has_unreads":true,"mention_count":2},"channels":[],"ims":[]}"#,
        ))
        .with_priority(1)
        .expect(1)
        .mount(&server)
        .await;

    let counts = client(&server).counts().await.unwrap();
    assert!(counts.threads.has_unreads);
    assert_eq!(counts.threads.mention_count, 2);

    // Missing or null `threads` reads as no thread unreads.
    let server = MockServer::start().await;
    Mock::given(path("/api/client.counts"))
        .respond_with(ok_body(r#"{"ok":true,"threads":null,"channels":[]}"#))
        .mount(&server)
        .await;
    let counts = client(&server).counts().await.unwrap();
    assert!(!counts.threads.has_unreads);
    assert_eq!(counts.threads.mention_count, 0);
}
