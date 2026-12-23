//! slack-live against a local mock server and a local websocket server. No network.

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use slack_api::{Client, Session};
use slack_live::gateway::{Recording, record};
use slack_live::pace::{MAX_LIMIT, Pacer};
use slack_live::policy::{Mode, PREFIX, Step};
use slack_live::redact::Redactor;
use slack_live::runner::{Failure, Runner, api_failure};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message as Frame;
use url::Url;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

mod media;
mod pace;
mod pictures;
mod policy;
mod sheet;
#[cfg(target_os = "macos")]
mod signing;
mod transport;

const TOKEN: &str = "xoxc-1111-2222-live-secret";
const COOKIE: &str = "xoxd-live-secret-cookie";
const ME: &str = "U0ME123456";
const DM: &str = "D0SELF1234";
/// A test message of the tool and one of Casper's own notes in the self-DM.
const TEST_TS: &str = "1700000001.000100";
const NOTE_TS: &str = "1700000002.000200";
/// Thread replies: only `conversations.replies` returns them.
const TEST_REPLY_TS: &str = "1700000003.000300";
const NOTE_REPLY_TS: &str = "1700000004.000400";

fn ok(v: Value) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(v)
}

/// A fresh pace state directory per test.
fn pace_dir() -> PathBuf {
    static SEQ: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "slack-live-test-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// Plants one field of `pace.json` directly, as another process (or a clock step) left it.
fn plant(dir: &std::path::Path, key: &str, value: u64) {
    std::fs::create_dir_all(dir).unwrap();
    let file = dir.join("pace.json");
    let mut state: Value = std::fs::read(&file)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_else(|| json!({}));
    state[key] = json!(value);
    std::fs::write(&file, state.to_string()).unwrap();
}

/// A lock-wait deadline no test reaches.
fn later() -> Instant {
    Instant::now() + Duration::from_secs(60)
}

fn wall_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

/// A server that knows the user (`auth.test`), their self-DM (`conversations.open`) and two
/// self-DM messages: a prefixed test message and a note.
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

/// Serves `conversations.history` for the two self-DM messages, by the `latest` sent.
async fn mount_dm_messages(s: &MockServer) {
    struct ByLatest;
    impl wiremock::Respond for ByLatest {
        fn respond(&self, r: &Request) -> ResponseTemplate {
            let latest = field(r, "latest").unwrap_or_default();
            let messages = match latest.as_str() {
                TEST_TS => {
                    json!([{"type": "message", "ts": TEST_TS, "text": "[rusty-slack test] mine"}])
                }
                NOTE_TS => json!([{"type": "message", "ts": NOTE_TS, "text": "my private note"}]),
                _ => json!([]),
            };
            ok(json!({"ok": true, "messages": messages}))
        }
    }
    Mock::given(path("/api/conversations.history"))
        .respond_with(ByLatest)
        .mount(s)
        .await;
    struct ByTs;
    impl wiremock::Respond for ByTs {
        fn respond(&self, r: &Request) -> ResponseTemplate {
            let parent =
                json!({"type": "message", "ts": TEST_TS, "text": "[rusty-slack test] mine"});
            let messages = match field(r, "ts").unwrap_or_default().as_str() {
                TEST_REPLY_TS => json!([parent,
                    {"type": "message", "ts": TEST_REPLY_TS, "text": "[rusty-slack test] reply"}]),
                NOTE_REPLY_TS => json!([parent,
                    {"type": "message", "ts": NOTE_REPLY_TS, "text": "a note in a thread"}]),
                _ => json!([]),
            };
            ok(json!({"ok": true, "messages": messages}))
        }
    }
    Mock::given(path("/api/conversations.replies"))
        .respond_with(ByTs)
        .mount(s)
        .await;
    Mock::given(path("/api/chat.scheduledMessages.list"))
        .respond_with(ok(json!({"ok": true, "scheduled_messages": [
            {"id": "Q0TEST1234", "text": "[rusty-slack test] later"},
            {"id": "Q0NOTE1234", "text": "remind me to call"}]})))
        .mount(s)
        .await;
}

fn client(s: &MockServer) -> Client {
    let base = Url::parse(&format!("{}/api/", s.uri())).unwrap();
    // As the CLI: the client never retries, the runner does.
    Client::new(Session::new(TOKEN, COOKIE), base, "test/1.0").with_max_retry_wait(Duration::ZERO)
}

fn runner_with(s: &MockServer, pacer: Pacer) -> Runner {
    Runner::new(client(s), Redactor::new(b"test-salt"), pacer)
}

fn runner(s: &MockServer) -> Runner {
    runner_with(s, Pacer::new(pace_dir()).with_gap(Duration::ZERO))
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

fn api_error(r: Result<Value, Failure>) -> String {
    match r {
        Err(Failure::Api { error, .. }) => error,
        other => panic!("expected an API failure, got {other:?}"),
    }
}
