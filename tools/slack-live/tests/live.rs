//! slack-live against a local mock server and a local websocket server. No network.

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use slack_api::{Client, Session};
use slack_live::gateway::{Recording, record};
use slack_live::policy::{Mode, PREFIX};
use slack_live::redact::Redactor;
use slack_live::runner::{Failure, Runner, Step};
use std::time::{Duration, Instant};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message as Frame;
use url::Url;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

const TOKEN: &str = "xoxc-1111-2222-live-secret";
const COOKIE: &str = "xoxd-live-secret-cookie";
const ME: &str = "U0ME123456";
const DM: &str = "D0SELF1234";

fn ok(v: Value) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(v)
}

/// A server that knows the user (`auth.test`) and their self-DM (`conversations.open`).
async fn server() -> MockServer {
    let s = MockServer::start().await;
    Mock::given(path("/api/auth.test"))
        .respond_with(ok(
            json!({"ok": true, "user_id": ME, "team_id": "T0TEAM1234", "user": "jane"}),
        ))
        .mount(&s)
        .await;
    Mock::given(path("/api/conversations.open"))
        .respond_with(ok(json!({"ok": true, "channel": {"id": DM}})))
        .mount(&s)
        .await;
    s
}

fn runner(s: &MockServer) -> Runner {
    let base = Url::parse(&format!("{}/api/", s.uri())).unwrap();
    let client = Client::new(Session::new(TOKEN, COOKIE), base, "test/1.0")
        .with_max_retry_wait(Duration::from_secs(2));
    Runner::new(client, Redactor::new(b"test-salt")).with_gap(Duration::ZERO)
}

fn step(mode: Mode, method: &str, params: Value) -> Step {
    Step {
        mode,
        method: method.into(),
        params,
    }
}

fn form(r: &Request) -> Vec<(String, String)> {
    url::form_urlencoded::parse(&r.body)
        .into_owned()
        .filter(|(k, _)| k != "token")
        .collect()
}

fn field(r: &Request, key: &str) -> Option<String> {
    form(r).into_iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

async fn calls(s: &MockServer, m: &str) -> Vec<Request> {
    let p = format!("/api/{m}");
    s.received_requests()
        .await
        .unwrap()
        .into_iter()
        .filter(|r| r.url.path() == p)
        .collect()
}

fn refused(r: Result<Value, Failure>) -> String {
    match r {
        Err(Failure::Refused(r)) => r.0,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[tokio::test]
async fn call_refuses_methods_off_the_read_allowlist_without_a_request() {
    let s = server().await;
    let mut r = runner(&s);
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
    let mut r = runner(&s);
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
    let mut r = runner(&s);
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
async fn self_refuses_any_other_conversation() {
    let s = server().await;
    let mut r = runner(&s);
    let cases = [
        (
            "chat.postMessage",
            json!({"channel": "C0OTHER123", "text": "x"}),
        ),
        ("chat.postMessage", json!({"text": "no channel"})),
        (
            "reactions.add",
            json!({"channel": "self", "name": "x", "timestamp": "1.1", "item_id": "G0OTHER123"}),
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
    for m in [
        "chat.postMessage",
        "reactions.add",
        "files.getUploadURLExternal",
        "chat.shareMessage",
        "users.profile.set",
    ] {
        assert!(calls(&s, m).await.is_empty(), "{m} was sent");
    }
}

#[tokio::test]
async fn self_reads_show_only_prefixed_text() {
    let s = server().await;
    Mock::given(path("/api/conversations.history"))
        .respond_with(ok(json!({"ok": true, "messages": [
            {"type": "message", "text": "my private note", "ts": "1700000002.000100"},
            {"type": "message", "text": "[rusty-slack test] probe", "ts": "1700000001.000100"}
        ]})))
        .mount(&s)
        .await;
    let mut r = runner(&s);
    let out = r
        .step(&step(
            Mode::SelfDm,
            "conversations.history",
            json!({"channel": "self"}),
        ))
        .await
        .unwrap();
    assert_eq!(out["messages"][0]["text"], "str(15)");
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
    let mut r = runner(&s);
    let (out, ok) = r
        .run(&[
            json!({"call": "client.userBoot"}),
            json!({"call": "conversations.history", "params": {"channel": "$0/channels/0/id"}}),
            json!({"self": "chat.postMessage", "params": {"channel": "self", "text": "$1/messages/0/text"}}),
        ])
        .await;
    assert!(!ok);
    let sent = &calls(&s, "conversations.history").await[0];
    assert_eq!(field(sent, "channel").as_deref(), Some("C0FIRST123"));
    assert_eq!(out[1]["ok"], true);
    assert_eq!(out[2]["step"], 2);
    assert!(out[2]["refused"].as_str().unwrap().contains("text"));
    assert!(calls(&s, "chat.postMessage").await.is_empty());
    assert!(!json!(out).to_string().contains("C0FIRST123"));
}

#[tokio::test]
async fn rate_limits_honour_retry_after_and_calls_are_paced() {
    let s = server().await;
    Mock::given(path("/api/team.info"))
        .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "1"))
        .up_to_n_times(1)
        .mount(&s)
        .await;
    Mock::given(path("/api/team.info"))
        .respond_with(ok(json!({"ok": true})))
        .mount(&s)
        .await;
    let mut r = runner(&s).with_gap(Duration::from_millis(200));
    let start = Instant::now();
    let out = r
        .step(&step(Mode::Read, "team.info", json!({})))
        .await
        .unwrap();
    assert_eq!(out["ok"], true);
    assert!(
        start.elapsed() >= Duration::from_secs(1),
        "Retry-After ignored"
    );
    let start = Instant::now();
    r.step(&step(Mode::Read, "team.info", json!({})))
        .await
        .unwrap();
    r.step(&step(Mode::Read, "team.info", json!({})))
        .await
        .unwrap();
    assert!(start.elapsed() >= Duration::from_millis(200), "not paced");
}

#[tokio::test]
async fn upload_posts_to_the_self_dm_with_a_prefixed_comment() {
    let s = server().await;
    Mock::given(path("/api/files.getUploadURLExternal"))
        .respond_with(ok(json!({"ok": true, "file_id": "F0FILE1234",
            "upload_url": format!("{}/upload/v1/abc", s.uri())})))
        .mount(&s)
        .await;
    Mock::given(method("POST"))
        .and(path("/upload/v1/abc"))
        .respond_with(ResponseTemplate::new(200))
        .mount(&s)
        .await;
    Mock::given(path("/api/files.completeUploadExternal"))
        .respond_with(ok(json!({"ok": true, "files": [{"id": "F0FILE1234"}]})))
        .mount(&s)
        .await;
    let mut r = runner(&s);
    r.step(&step(
        Mode::SelfDm,
        "files.upload",
        json!({"content": "hi", "initial_comment": "a file"}),
    ))
    .await
    .unwrap();
    let done = &calls(&s, "files.completeUploadExternal").await[0];
    assert_eq!(field(done, "channel_id").as_deref(), Some(DM));
    assert_eq!(
        field(done, "initial_comment").as_deref(),
        Some("[rusty-slack test] a file")
    );
}

/// The gateway recorder sends only pings, keeps self-DM events with `--self-only` and redacts.
#[tokio::test]
async fn gateway_sends_only_pings_and_redacts_events() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (tcp, _) = listener.accept().await.unwrap();
        let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
        for e in [
            json!({"type": "hello"}),
            json!({"type": "message", "channel": "C0OTHER123", "text": "other secret", "ts": "1700000001.000100"}),
            json!({"type": "message", "channel": DM, "text": "[rusty-slack test] live", "ts": "1700000002.000100"}),
            json!({"type": "reaction_added", "item": {"channel": DM, "ts": "1700000002.000100"}, "reaction": "wave"}),
        ] {
            ws.send(Frame::text(e.to_string())).await.unwrap();
        }
        let mut received = Vec::new();
        while let Some(Ok(frame)) = ws.next().await {
            if let Frame::Text(t) = frame {
                received.push(serde_json::from_str::<Value>(&t).unwrap());
            }
        }
        received
    });
    let rec = Recording {
        base: Url::parse(&format!("ws://{addr}/")).unwrap(),
        team_id: "T0TEAM1234".into(),
        duration: Duration::from_millis(400),
        ping_every: Duration::from_millis(100),
        only_channel: Some(DM.into()),
        user_agent: "test/1.0".into(),
    };
    let out = record(&Session::new(TOKEN, COOKIE), &rec, &Redactor::new(b"s")).await;
    let sent = server.await.unwrap();
    assert!(!sent.is_empty());
    assert!(sent.iter().all(|f| f["type"] == "ping"), "{sent:?}");
    assert_eq!(out["ok"], true);
    assert_eq!(out["counts"], json!({"message": 1, "reaction_added": 1}));
    assert_eq!(out["skipped_other_channels"], 2);
    assert_eq!(out["events"][0]["text"], "[rusty-slack test] live");
    let text = out.to_string();
    for leak in ["other secret", DM, "wave", TOKEN] {
        assert!(!text.contains(leak), "{leak} in {text}");
    }
}
