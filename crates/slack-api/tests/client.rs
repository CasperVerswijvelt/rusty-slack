//! Client tests against a local `wiremock` server. No network.

use std::time::{Duration, Instant};

use slack_api::{Client, ConversationKind, EmojiValue, Error, MediaError, Reaction, Session};
use url::Url;
use wiremock::matchers::{any, body_string_contains, header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const TOKEN: &str = "xoxc-1111-2222-test-token";
const COOKIE: &str = "xoxd-test-cookie-value";
const UA: &str = "rusty-slack-test/1.0";

fn fixture(name: &str) -> String {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(path).expect("fixture")
}

fn ok_json(name: &str) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_raw(fixture(name), "application/json")
}

fn slack_error(code: &str) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_raw(
        format!(r#"{{"ok":false,"error":"{code}"}}"#),
        "application/json",
    )
}

fn api_base(server_uri: &str) -> Url {
    Url::parse(&format!("{server_uri}/api/")).unwrap()
}

fn client(server: &MockServer) -> Client {
    Client::new(Session::new(TOKEN, COOKIE), api_base(&server.uri()), UA)
        .with_max_retry_wait(Duration::from_millis(100))
}

#[tokio::test]
async fn sends_token_in_form_body_and_d_cookie() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/auth.test"))
        .and(header("content-type", "application/x-www-form-urlencoded"))
        .and(header("cookie", format!("d={COOKIE}").as_str()))
        .and(header("user-agent", UA))
        .and(body_string_contains(format!("token={TOKEN}").as_str()))
        .respond_with(ok_json("auth_test.json"))
        .expect(1)
        .mount(&server)
        .await;

    let auth = client(&server).auth_test().await.unwrap();
    assert_eq!(auth.user_id, "U0ALICE");
    assert_eq!(auth.team_id, "T0EXAMPLE");
    assert_eq!(auth.team, "Example Team");
    assert_eq!(auth.url.as_str(), "https://example-team.slack.com/");

    // The token is never in the URL.
    let requests = server.received_requests().await.unwrap();
    assert!(!requests[0].url.as_str().contains(TOKEN));
}

#[tokio::test]
async fn invalid_auth_maps_to_invalid_auth() {
    let server = MockServer::start().await;
    Mock::given(path("/api/auth.test"))
        .respond_with(slack_error("invalid_auth"))
        .mount(&server)
        .await;
    Mock::given(path("/api/client.counts"))
        .respond_with(slack_error("not_authed"))
        .mount(&server)
        .await;
    Mock::given(path("/api/users.info"))
        .respond_with(slack_error("user_not_found"))
        .mount(&server)
        .await;

    let c = client(&server);
    assert!(matches!(c.auth_test().await, Err(Error::InvalidAuth)));
    assert!(matches!(c.counts().await, Err(Error::InvalidAuth)));
    match c.user_info("U0NOPE").await {
        Err(Error::Slack { code }) => assert_eq!(code, "user_not_found"),
        other => panic!("expected Slack error, got {other:?}"),
    }
}

#[tokio::test]
async fn rate_limited_retries_once_after_retry_after() {
    let server = MockServer::start().await;
    Mock::given(path("/api/auth.test"))
        .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "1"))
        .up_to_n_times(1)
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(path("/api/auth.test"))
        .respond_with(ok_json("auth_test.json"))
        .expect(1)
        .mount(&server)
        .await;

    let started = Instant::now();
    let auth = client(&server)
        .with_max_retry_wait(Duration::from_secs(2))
        .auth_test()
        .await
        .unwrap();
    assert_eq!(auth.user_id, "U0ALICE");
    // The full Retry-After, within the cap.
    let elapsed = started.elapsed();
    assert!(elapsed >= Duration::from_secs(1), "{elapsed:?}");
}

/// A `Retry-After` beyond the cap fails at once: never a retry before Slack's wait is over.
#[tokio::test]
async fn rate_limited_beyond_the_cap_fails_without_a_retry() {
    let server = MockServer::start().await;
    Mock::given(path("/api/auth.test"))
        .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "1"))
        .expect(1)
        .mount(&server)
        .await;

    let started = Instant::now();
    match client(&server).auth_test().await {
        Err(Error::RateLimited { retry_after }) => assert_eq!(retry_after, Duration::from_secs(1)),
        other => panic!("expected RateLimited, got {other:?}"),
    }
    assert!(started.elapsed() < Duration::from_millis(900));
}

#[tokio::test]
async fn rate_limited_twice_returns_error() {
    let server = MockServer::start().await;
    Mock::given(path("/api/auth.test"))
        .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "0"))
        .expect(2)
        .mount(&server)
        .await;

    match client(&server).auth_test().await {
        Err(Error::RateLimited { retry_after }) => assert_eq!(retry_after, Duration::ZERO),
        other => panic!("expected RateLimited, got {other:?}"),
    }
}

#[tokio::test]
async fn ratelimited_body_error_is_rate_limited() {
    let server = MockServer::start().await;
    Mock::given(path("/api/auth.test"))
        .respond_with(slack_error("ratelimited").insert_header("Retry-After", "0"))
        .expect(2)
        .mount(&server)
        .await;

    assert!(matches!(
        client(&server).auth_test().await,
        Err(Error::RateLimited { .. })
    ));
}

#[tokio::test]
async fn history_parses_messages_and_next_cursor() {
    let server = MockServer::start().await;
    Mock::given(path("/api/conversations.history"))
        .and(body_string_contains("channel=C0GENERAL"))
        .and(body_string_contains("limit=100"))
        .and(body_string_contains("cursor=abc"))
        .respond_with(ok_json("history.json"))
        .expect(1)
        .mount(&server)
        .await;

    let page = client(&server)
        .conversation_history("C0GENERAL", 100, Some("abc"))
        .await
        .unwrap();
    assert!(page.has_more);
    assert_eq!(
        page.next_cursor.as_deref(),
        Some("bmV4dF90czoxNzAwMDAwMDAw")
    );
    assert_eq!(page.messages.len(), 4);

    let edited = &page.messages[0];
    assert_eq!(edited.ts, "1700000400.000400");
    assert_eq!(edited.user.as_deref(), Some("U0BOB"));
    assert_eq!(edited.text, "Lunch at *noon*?");
    assert!(edited.edited);
    assert_eq!(edited.reply_count, 0);
    assert_eq!(edited.subtype, None);

    let thread = &page.messages[1];
    assert!(!thread.edited);
    assert_eq!(thread.reply_count, 3);
    assert_eq!(thread.thread_ts.as_deref(), Some("1700000300.000300"));

    assert_eq!(page.messages[2].subtype.as_deref(), Some("channel_join"));

    let bot = &page.messages[3];
    assert_eq!(bot.user, None);
    assert_eq!(bot.bot_id.as_deref(), Some("B0DEPLOY"));
    assert_eq!(bot.username.as_deref(), Some("deploybot"));
}

#[tokio::test]
async fn history_without_more_has_no_cursor() {
    let server = MockServer::start().await;
    Mock::given(path("/api/conversations.history"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"ok":true,"messages":[],"has_more":false,"response_metadata":{"next_cursor":""}}"#,
            "application/json",
        ))
        .mount(&server)
        .await;

    let page = client(&server)
        .conversation_history("C0GENERAL", 100, None)
        .await
        .unwrap();
    assert!(!page.has_more);
    assert_eq!(page.next_cursor, None);
    let requests = server.received_requests().await.unwrap();
    let body = String::from_utf8_lossy(&requests[0].body);
    assert!(!body.contains("cursor"), "{body}");
}

#[tokio::test]
async fn user_boot_parses_channels_ims_and_mpims() {
    let server = MockServer::start().await;
    Mock::given(path("/api/client.userBoot"))
        .respond_with(ok_json("user_boot.json"))
        .expect(1)
        .mount(&server)
        .await;

    let boot = client(&server).user_boot().await.unwrap();
    assert_eq!(boot.self_user.id, "U0ALICE");
    assert_eq!(boot.self_user.display_name.as_deref(), Some("alice"));
    assert_eq!(boot.team.id, "T0EXAMPLE");
    assert_eq!(boot.team.name, "Example Team");
    assert_eq!(boot.is_open, vec!["D0BOB", "G0TRIO"]);

    let ids: Vec<_> = boot.channels.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, ["C0GENERAL", "C0RANDOM", "G0SECRET"]);
    let general = &boot.channels[0];
    assert_eq!(general.name, "general");
    assert_eq!(general.kind, ConversationKind::Channel);
    assert!(general.is_member);
    assert!(!general.is_private);
    assert_eq!(general.latest.as_deref(), Some("1700000400.000400"));
    assert!(!boot.channels[1].is_member);
    assert!(boot.channels[2].is_private);

    assert_eq!(boot.ims.len(), 2);
    let bob = &boot.ims[0];
    assert_eq!(bob.id, "D0BOB");
    assert_eq!(bob.kind, ConversationKind::Im);
    assert_eq!(bob.user.as_deref(), Some("U0BOB"));
    assert!(bob.is_member);
    assert_eq!(boot.ims[1].latest, None);

    assert_eq!(boot.mpims.len(), 1);
    let trio = &boot.mpims[0];
    assert_eq!(trio.id, "G0TRIO");
    assert_eq!(trio.kind, ConversationKind::Mpim);
    assert_eq!(trio.members, ["U0ALICE", "U0BOB", "U0CAROL"]);
    assert_eq!(trio.latest, None);
}

#[tokio::test]
async fn counts_parses_unreads_and_mentions() {
    let server = MockServer::start().await;
    Mock::given(path("/api/client.counts"))
        .respond_with(ok_json("counts.json"))
        .expect(1)
        .mount(&server)
        .await;

    let counts = client(&server).counts().await.unwrap();
    assert_eq!(counts.channels.len(), 2);
    let general = &counts.channels[0];
    assert_eq!(general.id, "C0GENERAL");
    assert!(general.has_unreads);
    assert_eq!(general.mention_count, 2);
    assert_eq!(general.latest.as_deref(), Some("1700000400.000400"));
    assert_eq!(general.last_read.as_deref(), Some("1700000300.000300"));
    assert!(!counts.channels[1].has_unreads);

    assert_eq!(counts.mpims[0].id, "G0TRIO");
    assert!(counts.mpims[0].has_unreads);
    assert_eq!(counts.ims[0].id, "D0BOB");
    assert_eq!(counts.ims[0].mention_count, 1);
}

/// The layout of a real `client.userBoot` (wee-slack's typings, slack-mcp-server's model):
/// channels carry no `is_member` (the list holds only the user's conversations), group DMs
/// sit in `channels` with `is_mpim`, and each DM carries its own `is_open`.
#[tokio::test]
async fn user_boot_parses_real_shape() {
    let server = MockServer::start().await;
    Mock::given(path("/api/client.userBoot"))
        .respond_with(ok_json("user_boot_real.json"))
        .mount(&server)
        .await;

    let boot = client(&server).user_boot().await.unwrap();
    assert_eq!(boot.self_user.id, "U0ME");
    let ids: Vec<_> = boot.channels.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, ["C0ALPHA", "G0PRIVATE", "C0OLD"]);
    assert!(
        boot.channels.iter().all(|c| c.is_member),
        "absent is_member means member"
    );
    assert!(boot.channels[1].is_private);
    assert!(boot.channels[2].is_archived);

    let open: Vec<_> = boot.ims.iter().map(|c| c.is_open).collect();
    assert_eq!(open, [Some(true), Some(false), Some(true)]);
    assert_eq!(boot.ims[1].user.as_deref(), Some("U0PEER2"));
    assert_eq!(boot.is_open, ["D0PEER1", "D0SLACKBOT", "G0GROUPDM"]);

    assert_eq!(boot.mpims.len(), 1);
    assert_eq!(boot.mpims[0].kind, ConversationKind::Mpim);
    assert_eq!(boot.mpims[0].members, ["U0ME", "U0PEER1", "U0PEER2"]);
    assert_eq!(boot.channel_sort.as_deref(), Some("recent"));
}

#[tokio::test]
async fn counts_parses_real_shape() {
    let server = MockServer::start().await;
    Mock::given(path("/api/client.counts"))
        .respond_with(ok_json("counts_real.json"))
        .mount(&server)
        .await;

    let counts = client(&server).counts().await.unwrap();
    let ids: Vec<_> = counts.all().map(|c| c.id.as_str()).collect();
    assert_eq!(
        ids,
        ["C0ALPHA", "G0PRIVATE", "G0GROUPDM", "D0PEER1", "D0PEER2"]
    );
    let peer2 = &counts.ims[1];
    assert!(peer2.has_unreads);
    assert_eq!(peer2.mention_count, 2);
    assert_eq!(peer2.latest.as_deref(), Some("1700000600.000600"));
}

/// A field sent as `null` reads as its default instead of failing the whole reply.
#[tokio::test]
async fn null_fields_read_as_defaults() {
    let server = MockServer::start().await;
    let body = r#"{"ok":true,"self":{"id":"U0ME","name":"me"},"team":{"id":"T0","name":"T"},
        "channels":[{"id":"C0X","name":null,"is_private":null,"members":null,"is_member":null}],
        "ims":[{"id":"D0X","user":null,"is_open":null}],"is_open":null}"#;
    Mock::given(path("/api/client.userBoot"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(body, "application/json"))
        .mount(&server)
        .await;
    Mock::given(path("/api/client.counts"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"ok":true,"channels":null,"ims":[{"id":"D0X","has_unreads":null,"mention_count":null}]}"#,
            "application/json",
        ))
        .mount(&server)
        .await;

    let c = client(&server);
    let boot = c.user_boot().await.unwrap();
    assert_eq!(boot.channels[0].name, "");
    assert!(boot.channels[0].is_member);
    assert_eq!(boot.ims[0].is_open, None);
    assert!(boot.is_open.is_empty());
    let counts = c.counts().await.unwrap();
    assert!(counts.channels.is_empty());
    assert!(!counts.ims[0].has_unreads);
}

/// `threads` is web-only: an odd shape must not fail the counts.
#[tokio::test]
async fn counts_with_odd_threads_shape_still_parses() {
    let server = MockServer::start().await;
    Mock::given(path("/api/client.counts"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"ok":true,"channels":[{"id":"C0X","has_unreads":true,"mention_count":1}],
                "threads":{"has_unreads":"yes","mention_count":[1]}}"#,
            "application/json",
        ))
        .mount(&server)
        .await;
    let counts = client(&server).counts().await.unwrap();
    assert_eq!(counts.channels[0].id, "C0X");
    assert!(!counts.threads.has_unreads);
    assert_eq!(counts.threads.mention_count, 0);
}

#[tokio::test]
async fn user_info_parses_names() {
    let server = MockServer::start().await;
    Mock::given(path("/api/users.info"))
        .and(body_string_contains("user=U0BOB"))
        .respond_with(ok_json("user_info.json"))
        .mount(&server)
        .await;

    let user = client(&server).user_info("U0BOB").await.unwrap();
    assert_eq!(user.id, "U0BOB");
    assert_eq!(user.name, "bob");
    assert_eq!(user.real_name.as_deref(), Some("Bob Example"));
    assert_eq!(user.display_name.as_deref(), Some("bobby"));
    assert!(!user.is_bot);
    assert!(!user.deleted);
}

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

#[tokio::test]
async fn redirect_is_not_followed() {
    let server = MockServer::start().await;
    Mock::given(path("/api/auth.test"))
        .respond_with(
            ResponseTemplate::new(302)
                .insert_header("Location", format!("{}/elsewhere", server.uri()).as_str()),
        )
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(path("/elsewhere"))
        .respond_with(ok_json("auth_test.json"))
        .expect(0)
        .mount(&server)
        .await;

    assert!(client(&server).auth_test().await.is_err());
}

#[tokio::test]
async fn plain_http_is_refused_except_on_loopback() {
    // 127.0.0.2 is not on the allow list. Refused before connecting (a builder
    // error, not a connect error), so nothing leaves the machine either way.
    let remote = Client::new(
        Session::new(TOKEN, COOKIE),
        Url::parse("http://127.0.0.2:9/api/").unwrap(),
        UA,
    );
    match remote.auth_test().await.unwrap_err() {
        Error::Http(e) => assert!(e.is_builder(), "{e:?}"),
        other => panic!("{other:?}"),
    }

    let server = MockServer::start().await;
    Mock::given(any())
        .respond_with(ok_json("auth_test.json"))
        .expect(1)
        .mount(&server)
        .await;
    client(&server).auth_test().await.unwrap();
}

fn assert_clean(what: &str, text: &str) {
    assert!(!text.contains(TOKEN), "{what} leaks the token: {text}");
    assert!(!text.contains(COOKIE), "{what} leaks the cookie: {text}");
}

#[tokio::test]
async fn error_and_debug_output_never_contain_token_or_cookie() {
    let server = MockServer::start().await;
    Mock::given(path("/api/auth.test"))
        .respond_with(slack_error("invalid_auth"))
        .mount(&server)
        .await;
    Mock::given(path("/api/users.info"))
        .respond_with(slack_error("user_not_found"))
        .mount(&server)
        .await;
    Mock::given(path("/api/client.counts"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server)
        .await;
    Mock::given(path("/api/client.userBoot"))
        .respond_with(ResponseTemplate::new(200).set_body_raw("not json", "application/json"))
        .mount(&server)
        .await;
    Mock::given(path("/api/conversations.history"))
        .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "0"))
        .mount(&server)
        .await;
    for (method_path, response) in [
        ("/api/chat.postMessage", slack_error("channel_not_found")),
        ("/api/chat.update", slack_error("cant_update_message")),
        ("/api/chat.delete", ResponseTemplate::new(500)),
        ("/api/conversations.mark", slack_error("invalid_auth")),
        ("/api/reactions.add", slack_error("too_many_reactions")),
        (
            "/api/reactions.remove",
            ResponseTemplate::new(200).set_body_raw("not json", "application/json"),
        ),
        (
            "/api/conversations.replies",
            slack_error("thread_not_found"),
        ),
    ] {
        Mock::given(path(method_path))
            .respond_with(response)
            .mount(&server)
            .await;
    }

    let c = client(&server);
    assert_clean(
        "Session debug",
        &format!("{:?}", Session::new(TOKEN, COOKIE)),
    );
    assert_clean("Client debug", &format!("{c:?}"));

    let errors = [
        c.auth_test().await.unwrap_err(),
        c.user_info("U0NOPE").await.unwrap_err(),
        c.counts().await.unwrap_err(),
        c.user_boot().await.unwrap_err(),
        c.conversation_history("C0GENERAL", 1, None)
            .await
            .unwrap_err(),
        c.post_message("C0GENERAL", "hi", Some("1.0"), true)
            .await
            .unwrap_err(),
        c.update_message("C0GENERAL", "1.0", "hi")
            .await
            .unwrap_err(),
        c.delete_message("C0GENERAL", "1.0").await.unwrap_err(),
        c.mark("C0GENERAL", "1.0").await.unwrap_err(),
        c.add_reaction("C0GENERAL", "1.0", "tada")
            .await
            .unwrap_err(),
        c.remove_reaction("C0GENERAL", "1.0", "tada")
            .await
            .unwrap_err(),
        c.replies("C0GENERAL", "1.0", 1, None).await.unwrap_err(),
    ];
    assert!(matches!(errors[2], Error::Http(_)));
    assert!(matches!(errors[3], Error::Decode(_)));

    // A transport error (connection refused) carries the URL; the token is in the body.
    let closed_port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let gone = Client::new(
        Session::new(TOKEN, COOKIE),
        api_base(&format!("http://127.0.0.1:{closed_port}")),
        UA,
    );
    let transport = gone.auth_test().await.unwrap_err();
    assert!(matches!(transport, Error::Http(_)), "{transport:?}");

    for e in errors.iter().chain([&transport]) {
        assert_clean("Error display", &e.to_string());
        assert_clean("Error debug", &format!("{e:?}"));
        let mut source = std::error::Error::source(e);
        while let Some(s) = source {
            assert_clean("Error source", &format!("{s} {s:?}"));
            source = s.source();
        }
    }
}

// Phase 2: media, custom emoji, files and avatars.

/// A loopback client whose media requests go to `addr` whatever the host name,
/// so allowlisted host names can be served locally. Redirects stay off, as in
/// the real media client.
fn media_client_to(server: &MockServer, addr: std::net::SocketAddr) -> Client {
    let http = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .dns_resolver(std::sync::Arc::new(FixedResolver(addr)))
        .build()
        .unwrap();
    client(server).with_media_http(http)
}

fn media_client(server: &MockServer) -> Client {
    media_client_to(server, *server.address())
}

struct FixedResolver(std::net::SocketAddr);

impl reqwest::dns::Resolve for FixedResolver {
    fn resolve(&self, _name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let addrs: reqwest::dns::Addrs = Box::new(std::iter::once(self.0));
        Box::pin(std::future::ready(Ok(addrs)))
    }
}

/// `http://<host>:<port><path>`: the test resolver sends it to the mock server.
fn media_url(server: &MockServer, host: &str, path_and_query: &str) -> String {
    format!("http://{host}:{}{path_and_query}", server.address().port())
}

fn bytes(body: &[u8]) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_raw(body.to_vec(), "image/png")
}

fn redirect_to(location: &str) -> ResponseTemplate {
    ResponseTemplate::new(302).insert_header("Location", location)
}

fn cookie_of(request: &wiremock::Request) -> Option<String> {
    request
        .headers
        .get("cookie")
        .map(|v| v.to_str().unwrap().to_owned())
}

#[tokio::test]
async fn get_media_sends_cookie_to_slack_hosts_only() {
    let server = MockServer::start().await;
    for (p, body) in [
        ("/files", b"slack-files".as_slice()),
        ("/edge", b"slack-edge"),
        ("/slackfiles", b"slack-files-com"),
        ("/gravatar", b"gravatar"),
        ("/loopback", b"loopback"),
    ] {
        Mock::given(method("GET"))
            .and(path(p))
            .respond_with(bytes(body))
            .expect(1)
            .mount(&server)
            .await;
    }

    let c = media_client(&server);
    let max = 1024;
    let got = c
        .get_media(&media_url(&server, "files.slack.com", "/files"), max)
        .await
        .unwrap();
    assert_eq!(got.bytes, b"slack-files");
    assert_eq!(got.content_type.as_deref(), Some("image/png"));
    c.get_media(&media_url(&server, "emoji.slack-edge.com", "/edge"), max)
        .await
        .unwrap();
    c.get_media(
        &media_url(&server, "a.b.slack-files.com", "/slackfiles"),
        max,
    )
    .await
    .unwrap();
    c.get_media(&media_url(&server, "secure.gravatar.com", "/gravatar"), max)
        .await
        .unwrap();
    // Loopback is allowed because the API base is loopback.
    c.get_media(&format!("{}/loopback", server.uri()), max)
        .await
        .unwrap();

    let expected_cookie = format!("d={COOKIE}");
    for request in server.received_requests().await.unwrap() {
        assert_eq!(request.method.as_str(), "GET");
        let p = request.url.path();
        let slack = matches!(p, "/files" | "/edge" | "/slackfiles");
        assert_eq!(
            cookie_of(&request).as_deref(),
            slack.then_some(expected_cookie.as_str()),
            "{p}"
        );
        assert!(request.headers.get("authorization").is_none(), "{p}");
        assert!(!request.url.as_str().contains(TOKEN), "{p}");
        assert!(request.body.is_empty(), "{p}");
    }
}

#[tokio::test]
async fn get_media_allows_the_image_proxy_without_cookie() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/imgs"))
        .respond_with(bytes(b"proxied"))
        .expect(1)
        .mount(&server)
        .await;
    let c = media_client(&server);
    let url = media_url(&server, "slack-imgs.com", "/imgs?c=1&o1=ro&url=x");
    assert_eq!(c.get_media(&url, 1024).await.unwrap().bytes, b"proxied");
    let requests = server.received_requests().await.unwrap();
    assert!(cookie_of(&requests[0]).is_none());
    for host in [
        "slack-imgs.com.example",
        "evil-slack-imgs.com",
        "a.slack-imgs.com",
    ] {
        match c.get_media(&media_url(&server, host, "/imgs"), 1024).await {
            Err(MediaError::NotAllowed) => {}
            other => panic!("{host}: {other:?}"),
        }
    }
    assert!(slack_api::is_media_host("slack-imgs.com"));
    assert!(slack_api::is_media_host("files.slack.com"));
    assert!(!slack_api::is_media_host("example.com"));
}

#[tokio::test]
async fn get_media_rejects_foreign_host() {
    let server = MockServer::start().await;
    Mock::given(any())
        .respond_with(bytes(b"nope"))
        .expect(0)
        .mount(&server)
        .await;
    let c = media_client(&server);
    let port = server.address().port();
    let rejected = [
        media_url(&server, "evil.example.com", "/x"),
        media_url(&server, "slack.com.evil.example", "/x"),
        media_url(&server, "evilslack.com", "/x"),
        media_url(&server, "slack-edge.com.example", "/x"),
        media_url(&server, "gravatar.com", "/x"),
        media_url(&server, "www.gravatar.com", "/x"),
        media_url(&server, "wp.com", "/x"),
        media_url(&server, "i3.wp.com", "/x"),
        media_url(&server, "i0.wp.com.example", "/x"),
        format!("http://user:pass@files.slack.com:{port}/x"),
        format!("ftp://files.slack.com:{port}/x"),
        format!("http://10.0.0.1:{port}/x"),
        format!("http://127.0.0.2:{port}/x"),
        "not a url".to_owned(),
        "file:///etc/passwd".to_owned(),
    ];
    for url in &rejected {
        match c.get_media(url, 1024).await {
            Err(MediaError::NotAllowed) => {}
            other => panic!("{url}: {other:?}"),
        }
    }

    // A client for a real (https) workspace refuses plain http and loopback
    // before connecting.
    let remote = Client::new(
        Session::new(TOKEN, COOKIE),
        Url::parse("https://example-team.slack.com/api/").unwrap(),
        UA,
    );
    for url in [
        "http://files.slack.com/x".to_owned(),
        format!("https://127.0.0.1:{port}/x"),
        format!("https://localhost:{port}/x"),
        format!("https://[::1]:{port}/x"),
    ] {
        match remote.get_media(&url, 1024).await {
            Err(MediaError::NotAllowed) => {}
            other => panic!("{url}: {other:?}"),
        }
    }
}

#[tokio::test]
async fn get_media_follows_redirect_within_allowlist_only() {
    let server = MockServer::start().await;
    let edge = media_url(&server, "files-edge.slack-edge.com", "/hop2");
    let gravatar = media_url(&server, "secure.gravatar.com", "/avatar");
    let evil = media_url(&server, "evil.example.com", "/steal");
    Mock::given(path("/hop1"))
        .respond_with(redirect_to(&edge))
        .mount(&server)
        .await;
    Mock::given(path("/hop2"))
        .respond_with(redirect_to("/final"))
        .mount(&server)
        .await;
    Mock::given(path("/final"))
        .respond_with(bytes(b"final"))
        .mount(&server)
        .await;
    Mock::given(path("/to-gravatar"))
        .respond_with(redirect_to(&gravatar))
        .mount(&server)
        .await;
    // Slack's default avatar: gravatar answers with a 302 to its wp.com proxy.
    Mock::given(path("/avatar"))
        .respond_with(redirect_to(&media_url(&server, "i0.wp.com", "/wp")))
        .mount(&server)
        .await;
    Mock::given(path("/wp"))
        .respond_with(bytes(b"avatar"))
        .mount(&server)
        .await;
    Mock::given(path("/to-evil"))
        .respond_with(redirect_to(&evil))
        .mount(&server)
        .await;
    Mock::given(path("/steal"))
        .respond_with(bytes(b"stolen"))
        .expect(0)
        .mount(&server)
        .await;
    // r0 -> r1 -> r2 -> r3 -> final: four redirects, one too many.
    for n in 0..3 {
        Mock::given(path(format!("/r{n}").as_str()))
            .respond_with(redirect_to(&format!("/r{}", n + 1)))
            .mount(&server)
            .await;
    }
    Mock::given(path("/r3"))
        .respond_with(redirect_to("/final"))
        .mount(&server)
        .await;

    let c = media_client(&server);
    let files = |p: &str| media_url(&server, "files.slack.com", p);

    // Two redirects (absolute, then relative) within Slack hosts.
    let get = |p: &'static str| {
        let url = files(p);
        let c = c.clone();
        async move { c.get_media(&url, 1024).await.map(|m| m.bytes) }
    };
    assert_eq!(get("/hop1").await.unwrap(), b"final");
    // Three redirects is the most followed.
    assert_eq!(get("/r1").await.unwrap(), b"final");
    match get("/r0").await {
        Err(MediaError::TooManyRedirects) => {}
        other => panic!("{other:?}"),
    }
    // Into gravatar and on to wp.com: followed, without the cookie.
    assert_eq!(get("/to-gravatar").await.unwrap(), b"avatar");
    // Out of the allowlist: refused before any request.
    match get("/to-evil").await {
        Err(MediaError::NotAllowed) => {}
        other => panic!("{other:?}"),
    }

    let expected_cookie = format!("d={COOKIE}");
    for request in server.received_requests().await.unwrap() {
        let cookie = cookie_of(&request);
        match request.url.path() {
            "/avatar" | "/wp" => assert_eq!(cookie, None, "{}", request.url.path()),
            p => assert_eq!(cookie.as_deref(), Some(expected_cookie.as_str()), "{p}"),
        }
    }
}

/// Serves one chunked response (no content-length) of `total` bytes.
async fn chunked_server(total: usize) -> std::net::SocketAddr {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut buf = [0u8; 4096];
        let _ = socket.read(&mut buf).await;
        let head =
            "HTTP/1.1 200 OK\r\ncontent-type: image/png\r\ntransfer-encoding: chunked\r\n\r\n";
        if socket.write_all(head.as_bytes()).await.is_err() {
            return;
        }
        let chunk = vec![b'x'; 1000];
        let mut sent = 0;
        while sent < total {
            let n = chunk.len().min(total - sent);
            let frame = format!("{n:x}\r\n");
            if socket.write_all(frame.as_bytes()).await.is_err()
                || socket.write_all(&chunk[..n]).await.is_err()
                || socket.write_all(b"\r\n").await.is_err()
            {
                return;
            }
            sent += n;
        }
        let _ = socket.write_all(b"0\r\n\r\n").await;
    });
    addr
}

#[tokio::test]
async fn get_media_caps_size() {
    let server = MockServer::start().await;
    Mock::given(path("/big"))
        .respond_with(bytes(&[7u8; 2048]))
        .mount(&server)
        .await;
    let c = media_client(&server);
    let big = media_url(&server, "files.slack.com", "/big");

    // Refused by content-length.
    match c.get_media(&big, 2047).await {
        Err(MediaError::TooLarge { max_bytes: 2047 }) => {}
        other => panic!("{other:?}"),
    }
    // Exactly the cap is fine.
    assert_eq!(c.get_media(&big, 2048).await.unwrap().bytes.len(), 2048);

    // Without a content-length the body is capped while streaming.
    let addr = chunked_server(50_000).await;
    let streamed = media_client_to(&server, addr);
    let url = format!("http://files.slack.com:{}/stream", addr.port());
    match streamed.get_media(&url, 10_000).await {
        Err(MediaError::TooLarge { max_bytes: 10_000 }) => {}
        other => panic!("{other:?}"),
    }
    let addr = chunked_server(3_000).await;
    let streamed = media_client_to(&server, addr);
    let url = format!("http://files.slack.com:{}/stream", addr.port());
    let media = streamed.get_media(&url, 3_000).await.unwrap();
    assert_eq!(media.bytes.len(), 3_000);
}

#[tokio::test]
async fn get_media_error_hides_query_and_cookie() {
    const QUERY: &str = "secret-query-value";
    let server = MockServer::start().await;
    Mock::given(path("/missing"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;
    Mock::given(path("/big"))
        .respond_with(bytes(&[0u8; 100]))
        .mount(&server)
        .await;
    Mock::given(path("/loop"))
        .respond_with(redirect_to(&format!("/loop?t={QUERY}")))
        .mount(&server)
        .await;
    Mock::given(path("/no-location"))
        .respond_with(ResponseTemplate::new(302))
        .mount(&server)
        .await;
    let c = media_client(&server);
    let files = |p: &str| media_url(&server, "files.slack.com", &format!("{p}?t={QUERY}"));

    let closed_port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let closed: std::net::SocketAddr = format!("127.0.0.1:{closed_port}").parse().unwrap();
    let gone = media_client_to(&server, closed);

    let mut errors = vec![
        c.get_media(&files("/missing"), 1024).await.unwrap_err(),
        c.get_media(&files("/big"), 10).await.unwrap_err(),
        c.get_media(&files("/loop"), 1024).await.unwrap_err(),
        c.get_media(&files("/no-location"), 1024).await.unwrap_err(),
        c.get_media(
            &media_url(&server, "evil.example.com", &format!("/x?t={QUERY}")),
            1024,
        )
        .await
        .unwrap_err(),
    ];
    let transport = gone
        .get_media(
            &format!("http://files.slack.com:{closed_port}/x?t={QUERY}"),
            1024,
        )
        .await
        .unwrap_err();
    assert!(matches!(transport, MediaError::Http(_)), "{transport:?}");
    errors.push(transport);
    assert!(
        matches!(errors[0], MediaError::Status(404)),
        "{:?}",
        errors[0]
    );

    for e in &errors {
        let mut texts = vec![e.to_string(), format!("{e:?}")];
        let mut source = std::error::Error::source(e);
        while let Some(s) = source {
            texts.push(format!("{s} {s:?}"));
            source = s.source();
        }
        for text in texts {
            assert_clean("media error", &text);
            assert!(!text.contains(QUERY), "media error leaks the query: {text}");
            assert!(
                !text.contains("slack.com"),
                "media error leaks the URL: {text}"
            );
        }
    }
}

#[tokio::test]
async fn emoji_list_parses_urls_and_aliases() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/emoji.list"))
        .and(body_string_contains(format!("token={TOKEN}").as_str()))
        .respond_with(ok_json("emoji_list.json"))
        .expect(1)
        .mount(&server)
        .await;

    let list = client(&server).emoji_list().await.unwrap();
    assert_eq!(list.emoji.len(), 4);
    assert_eq!(
        list.emoji["party-blob"],
        EmojiValue::Url(
            "https://emoji.slack-edge.com/T0EXAMPLE/party-blob/0123abcd.gif".to_owned()
        )
    );
    assert!(matches!(&list.emoji["ship-it"], EmojiValue::Url(u) if u.ends_with(".png")));
    assert_eq!(
        list.emoji["blob-dance"],
        EmojiValue::Alias("party-blob".to_owned())
    );
    assert_eq!(list.emoji["yes"], EmojiValue::Alias("+1".to_owned()));
}

#[tokio::test]
async fn history_parses_files() {
    let server = MockServer::start().await;
    Mock::given(path("/api/conversations.history"))
        .respond_with(ok_json("history_files.json"))
        .mount(&server)
        .await;

    let page = client(&server)
        .conversation_history("C0DESIGN", 10, None)
        .await
        .unwrap();
    let files = page.messages[0].files.as_ref().unwrap();
    // Tombstones and hidden files (both with an id) and id-less entries are dropped.
    let ids: Vec<&str> = files.iter().map(|f| f.id.as_str()).collect();
    assert_eq!(ids, ["F0IMAGE", "F0PDF"]);

    let image = &files[0];
    let url = |u: &Option<String>| u.as_deref().unwrap().to_owned();
    assert!(url(&image.url_private).ends_with("/mockup.png"));
    assert!(url(&image.url_private_download).ends_with("/download/mockup.png"));
    assert!(url(&image.thumb_480).ends_with("_480.png"));
    assert_eq!(
        (image.thumb_480_w, image.thumb_480_h),
        (Some(480), Some(360))
    );

    // Null and oddly typed fields read as none; the file survives.
    let pdf = &files[1];
    assert_eq!(pdf.thumb_360, None);
    assert_eq!(
        (pdf.size, pdf.thumb_360_w, pdf.original_w),
        (None, None, None)
    );

    // `files: null` and a missing key read as none (unknown); a list whose only
    // entry is a tombstone reads as an empty list (the last file was deleted).
    assert_eq!(page.messages[1].files, None);
    assert_eq!(page.messages[2].files, None);
    assert_eq!(page.messages[3].files, Some(vec![]));
}

#[tokio::test]
async fn users_info_parses_avatar() {
    let server = MockServer::start().await;
    Mock::given(path("/api/users.info"))
        .respond_with(ok_json("user_info.json"))
        .mount(&server)
        .await;
    Mock::given(path("/api/client.userBoot"))
        .respond_with(ok_json("user_boot_real.json"))
        .mount(&server)
        .await;

    let c = client(&server);
    let user = c.user_info("U0BOB").await.unwrap();
    // The 72 px image (36 px avatar at 2x) wins over the 48 px one.
    assert_eq!(
        user.avatar_url.as_deref(),
        Some("https://avatars.slack-edge.com/2023-01-01/0000_bob_72.png")
    );
    // The userBoot self user carries its avatar too.
    let boot = c.user_boot().await.unwrap();
    assert_eq!(
        boot.self_user.avatar_url.as_deref(),
        Some("https://avatars.example.invalid/72.png")
    );
}

#[tokio::test]
async fn history_range_sends_bounds_and_inclusive() {
    let server = MockServer::start().await;
    Mock::given(path("/api/conversations.history"))
        .respond_with(ok_json("history.json"))
        .expect(3)
        .mount(&server)
        .await;
    let c = client(&server);

    let page = c
        .history_range(
            "C1",
            Some("1700000100.000100"),
            Some("1700000400.000400"),
            true,
            51,
        )
        .await
        .unwrap();
    assert_eq!(page.messages.len(), 4);
    assert!(page.has_more);
    c.history_range("C1", Some("1700000100.000100"), None, false, 25)
        .await
        .unwrap();
    c.history_range("C1", None, None, false, 25).await.unwrap();

    let requests = server.received_requests().await.unwrap();
    let forms: Vec<Vec<(String, String)>> = requests
        .iter()
        .map(|r| {
            url::form_urlencoded::parse(&r.body)
                .into_owned()
                .filter(|(k, _)| k != "token")
                .collect()
        })
        .collect();
    let pairs = |list: &[(&str, &str)]| -> Vec<(String, String)> {
        list.iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    };
    assert_eq!(
        forms[0],
        pairs(&[
            ("channel", "C1"),
            ("oldest", "1700000100.000100"),
            ("latest", "1700000400.000400"),
            ("inclusive", "true"),
            ("limit", "51"),
        ])
    );
    assert_eq!(
        forms[1],
        pairs(&[
            ("channel", "C1"),
            ("oldest", "1700000100.000100"),
            ("inclusive", "false"),
            ("limit", "25"),
        ])
    );
    assert_eq!(
        forms[2],
        pairs(&[("channel", "C1"), ("inclusive", "false"), ("limit", "25")])
    );
}

#[tokio::test]
async fn search_messages_parses_matches_and_paging() {
    let server = MockServer::start().await;
    Mock::given(path("/api/search.messages"))
        .respond_with(ok_json("search_messages.json"))
        .expect(1)
        .mount(&server)
        .await;

    let page = client(&server)
        .search_messages("lunch", 2, 20)
        .await
        .unwrap();
    assert_eq!((page.total, page.page, page.pages), (41, 2, 3));
    // Matches without a channel id or a ts are dropped.
    assert_eq!(page.matches.len(), 4);

    let first = &page.matches[0];
    assert_eq!(first.ts, "1700000400.000400");
    assert_eq!(first.channel_id, "C1");
    assert_eq!(first.channel_name.as_deref(), Some("general"));
    assert!(!first.is_im && !first.is_mpim);
    assert_eq!(first.user.as_deref(), Some("U1"));
    assert_eq!(first.username.as_deref(), Some("user1"));
    // Highlight markers stay in the text.
    assert_eq!(first.text, "\u{e000}Lunch\u{e001} at *noon*?");

    let dm = &page.matches[2];
    assert_eq!(dm.channel_id, "D1");
    assert!(dm.is_im && !dm.is_mpim);

    let bot = &page.matches[3];
    assert_eq!(bot.channel_id, "G1");
    assert!(bot.is_mpim && !bot.is_im);
    assert_eq!(bot.user, None);
    assert_eq!(bot.username.as_deref(), Some("deploybot"));
    assert_eq!(bot.thread_ts, None);
}

#[tokio::test]
async fn search_messages_paging_falls_back_and_tolerates_gaps() {
    let server = MockServer::start().await;
    Mock::given(path("/api/search.messages"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"ok":true,"messages":{"pagination":{"total_count":3,"page":1,"page_count":1},
            "matches":[{"channel":{"id":"C1"},"ts":"1.000100","text":null,"permalink":"not a url"}]}}"#,
            "application/json",
        ))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(path("/api/search.messages"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(r#"{"ok":true}"#, "application/json"))
        .mount(&server)
        .await;
    let c = client(&server);

    let page = c.search_messages("x", 1, 20).await.unwrap();
    assert_eq!((page.total, page.page, page.pages), (3, 1, 1));
    assert_eq!(page.matches.len(), 1);
    assert_eq!(page.matches[0].text, "");
    assert_eq!(page.matches[0].thread_ts, None);
    assert_eq!(page.matches[0].channel_name, None);

    let empty = c.search_messages("x", 1, 20).await.unwrap();
    assert_eq!((empty.total, empty.pages), (0, 0));
    assert!(empty.matches.is_empty());
}

#[tokio::test]
async fn search_messages_thread_ts_from_permalink() {
    let server = MockServer::start().await;
    Mock::given(path("/api/search.messages"))
        .respond_with(ok_json("search_messages.json"))
        .mount(&server)
        .await;

    let page = client(&server)
        .search_messages("lunch", 2, 20)
        .await
        .unwrap();
    assert_eq!(page.matches[0].thread_ts, None);
    assert_eq!(
        page.matches[1].thread_ts.as_deref(),
        Some("1700000300.000300")
    );
}

#[tokio::test]
async fn search_messages_sends_query_and_highlight() {
    let server = MockServer::start().await;
    Mock::given(path("/api/search.messages"))
        .respond_with(ok_json("search_messages.json"))
        .expect(1)
        .mount(&server)
        .await;

    client(&server)
        .search_messages("in:#general \"next week\" from:@U1", 2, 20)
        .await
        .unwrap();
    let requests = server.received_requests().await.unwrap();
    let form: Vec<(String, String)> = url::form_urlencoded::parse(&requests[0].body)
        .into_owned()
        .collect();
    let get = |key: &str| form.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str());
    assert_eq!(get("query"), Some("in:#general \"next week\" from:@U1"));
    assert_eq!(get("page"), Some("2"));
    assert_eq!(get("count"), Some("20"));
    assert_eq!(get("sort"), Some("score"));
    assert_eq!(get("sort_dir"), Some("desc"));
    assert_eq!(get("highlight"), Some("true"));
    assert_eq!(get("token"), Some(TOKEN));
    // The token stays out of the URL.
    assert!(!requests[0].url.as_str().contains(TOKEN));
}

#[tokio::test]
async fn user_boot_reads_muted_channels_both_forms() {
    let server = MockServer::start().await;
    Mock::given(path("/api/client.userBoot"))
        .respond_with(ok_json("user_boot_prefs.json"))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    // Prefs under `self`, a broken notifications string, a non-string list.
    Mock::given(path("/api/client.userBoot"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"ok":true,"self":{"id":"U1","prefs":{"muted_channels":"C7"}},
            "team":{"id":"T1","name":"Team One"},
            "prefs":{"all_notifications_prefs":"{not json","muted_channels":42}}"#,
            "application/json",
        ))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    let c = client(&server);

    let boot = c.user_boot().await.unwrap();
    assert_eq!(boot.muted_ids(), ["C1", "C2", "C3", "C4"]);
    assert_eq!(boot.muted["muted_channels"], ["C1", "C2", "C3"]);
    assert_eq!(boot.muted["all_notifications_prefs"], ["C3", "C4"]);
    let boot = c.user_boot().await.unwrap();
    assert_eq!(boot.muted_ids(), ["C7"]);
    assert_eq!(boot.muted.keys().collect::<Vec<_>>(), ["muted_channels"]);
}

#[tokio::test]
async fn user_boot_reads_team_icon() {
    let server = MockServer::start().await;
    Mock::given(path("/api/client.userBoot"))
        .respond_with(ok_json("user_boot_prefs.json"))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(path("/api/client.userBoot"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"ok":true,"self":{"id":"U1"},
            "team":{"id":"T1","name":"Team One","icon":{"image_68":"https://a.example/68.png","image_132":""}}}"#,
            "application/json",
        ))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(path("/api/client.userBoot"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"ok":true,"self":{"id":"U1"},"team":{"id":"T1","name":"Team One","icon":[]}}"#,
            "application/json",
        ))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    // The recorded real shape: a default icon with only `image_34`.
    Mock::given(path("/api/client.userBoot"))
        .respond_with(ok_json("user_boot_real.json"))
        .mount(&server)
        .await;
    let c = client(&server);

    let icon = |boot: slack_api::UserBoot| boot.team.icon;
    assert_eq!(
        icon(c.user_boot().await.unwrap()).as_deref(),
        Some("https://avatars.example.slack-edge.com/T1_132.png")
    );
    assert_eq!(
        icon(c.user_boot().await.unwrap()).as_deref(),
        Some("https://a.example/68.png")
    );
    assert_eq!(icon(c.user_boot().await.unwrap()), None);
    assert_eq!(icon(c.user_boot().await.unwrap()), None);
}

fn download_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("slack-api-dl-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[tokio::test]
async fn download_media_streams_to_file() {
    let server = MockServer::start().await;
    let body = vec![7u8; 300_000];
    Mock::given(method("GET"))
        .and(path("/file"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(body.clone(), "application/pdf"))
        .mount(&server)
        .await;
    let dir = download_dir("ok");
    let dest = dir.join("out.part");
    let ct = media_client(&server)
        .download_media(
            &media_url(&server, "files.slack.com", "/file"),
            1 << 20,
            false,
            &dest,
        )
        .await
        .unwrap();
    assert_eq!(ct.as_deref(), Some("application/pdf"));
    assert_eq!(std::fs::read(&dest).unwrap(), body);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn download_media_rejects_login_page() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/login"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_raw(b"<html>sign in</html>".to_vec(), "text/html; charset=utf-8"),
        )
        .mount(&server)
        .await;
    let dir = download_dir("html");
    let dest = dir.join("out.part");
    let c = media_client(&server);
    let url = media_url(&server, "files.slack.com", "/login");
    match c.download_media(&url, 1 << 20, false, &dest).await {
        Err(MediaError::Html) => {}
        other => panic!("{other:?}"),
    }
    assert!(!dest.exists(), "no body written");
    // A file that is a page itself is kept.
    c.download_media(&url, 1 << 20, true, &dest).await.unwrap();
    assert_eq!(std::fs::read(&dest).unwrap(), b"<html>sign in</html>");
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn download_media_over_cap_fails() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/big"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(vec![1u8; 5000], "application/zip"))
        .mount(&server)
        .await;
    let dir = download_dir("cap");
    let dest = dir.join("out.part");
    match media_client(&server)
        .download_media(
            &media_url(&server, "files.slack.com", "/big"),
            1000,
            false,
            &dest,
        )
        .await
    {
        Err(MediaError::TooLarge { max_bytes: 1000 }) => {}
        other => panic!("{other:?}"),
    }
    assert!(!dest.exists(), "part file removed");
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn download_media_over_cap_without_content_length_fails() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    // Chunked reply: no Content-Length, so only the running total can stop it.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let (mut sock, _) = listener.accept().await.unwrap();
        let mut buf = [0u8; 2048];
        let _ = sock.read(&mut buf).await;
        let head = "HTTP/1.1 200 OK\r\nContent-Type: application/zip\r\nTransfer-Encoding: chunked\r\n\r\n";
        let _ = sock.write_all(head.as_bytes()).await;
        for _ in 0..5 {
            let chunk = format!("400\r\n{}\r\n", "x".repeat(1024));
            if sock.write_all(chunk.as_bytes()).await.is_err() {
                return;
            }
        }
        let _ = sock.write_all(b"0\r\n\r\n").await;
    });
    let server = MockServer::start().await;
    let dir = download_dir("cap-chunked");
    let dest = dir.join("out.part");
    let url = format!("http://files.slack.com:{}/big", addr.port());
    match media_client_to(&server, addr)
        .download_media(&url, 2500, false, &dest)
        .await
    {
        Err(MediaError::TooLarge { max_bytes: 2500 }) => {}
        other => panic!("{other:?}"),
    }
    assert!(
        !dest.exists(),
        "part file removed after the total passed the cap"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
