//! Client tests against a local `wiremock` server. No network.

use std::time::{Duration, Instant};

use slack_api::{Client, ConversationKind, Error, Session};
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
    let auth = client(&server).auth_test().await.unwrap();
    let elapsed = started.elapsed();
    assert_eq!(auth.user_id, "U0ALICE");
    // Waited, but capped at the 100 ms max instead of the 1 s Retry-After.
    assert!(elapsed >= Duration::from_millis(100), "{elapsed:?}");
    assert!(elapsed < Duration::from_millis(900), "{elapsed:?}");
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
