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
async fn self_refuses_any_other_conversation_or_file() {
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
    let mut r = runner(&s);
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
    let mut r = runner(&s);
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
    let mut r = runner(&s);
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
    let mut r = runner(&s);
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

#[tokio::test]
async fn retry_after_is_honoured_and_persisted_for_every_process() {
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
    let dir = pace_dir();
    let pacer = || Pacer::new(&dir).with_gap(Duration::ZERO);
    let mut r = runner_with(&s, pacer());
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
    // The runner's retry went through the pacer: both attempts count against the budget.
    assert_eq!(calls(&s, "team.info").await.len(), 2);
    assert_eq!(pacer().count_today(), 2);

    // A Retry-After beyond 10 s: no retry, recorded, and a second process refuses.
    let s2 = server().await;
    Mock::given(path("/api/team.info"))
        .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "30"))
        .mount(&s2)
        .await;
    let mut limited = runner_with(&s2, pacer());
    let start = Instant::now();
    let error = api_error(
        limited
            .step(&step(Mode::Read, "team.info", json!({})))
            .await,
    );
    assert_eq!(error, "ratelimited");
    assert!(start.elapsed() < Duration::from_secs(5));
    assert_eq!(calls(&s2, "team.info").await.len(), 1);
    assert!(Pacer::new(&dir).check().is_err());
    let mut next = runner_with(&s2, pacer());
    let error = api_error(next.step(&step(Mode::Read, "team.info", json!({}))).await);
    assert_eq!(error, "rate_limited_until");
    assert_eq!(calls(&s2, "team.info").await.len(), 1);
}

/// A longer limit another process recorded meanwhile: no wait, no retry, one call.
#[tokio::test]
async fn a_longer_limit_from_another_process_ends_the_call() {
    let s = server().await;
    Mock::given(path("/api/team.info"))
        .respond_with(
            ResponseTemplate::new(429)
                .insert_header("Retry-After", "1")
                .set_delay(Duration::from_millis(300)),
        )
        .mount(&s)
        .await;
    let dir = pace_dir();
    let mut r = runner_with(&s, Pacer::new(&dir).with_gap(Duration::ZERO));
    // The runner holds the pace lock through the request, so the other process's record
    // lands in the file directly.
    let other = dir.clone();
    let record = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(100)).await;
        plant(&other, "limited_until_ms", wall_ms() + 30_000);
    });
    let start = Instant::now();
    let error = api_error(r.step(&step(Mode::Read, "team.info", json!({}))).await);
    record.await.unwrap();
    assert_eq!(error, "ratelimited");
    assert!(start.elapsed() < Duration::from_secs(1), "waited");
    assert_eq!(calls(&s, "team.info").await.len(), 1);
}

/// A retry wait that would cross the run deadline is not started.
#[tokio::test]
async fn a_retry_never_waits_past_the_deadline() {
    let s = server().await;
    Mock::given(path("/api/team.info"))
        .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "1"))
        .mount(&s)
        .await;
    let mut r = runner(&s).with_run_deadline(Duration::from_millis(500));
    let start = Instant::now();
    let error = api_error(r.step(&step(Mode::Read, "team.info", json!({}))).await);
    assert_eq!(error, "ratelimited");
    assert!(start.elapsed() < Duration::from_millis(400), "waited");
    assert_eq!(calls(&s, "team.info").await.len(), 1);
}

/// `run` starts no step once its deadline has passed.
#[tokio::test]
async fn run_stops_at_its_deadline() {
    let s = server().await;
    Mock::given(path("/api/team.info"))
        .respond_with(ok(json!({"ok": true})).set_delay(Duration::from_millis(200)))
        .mount(&s)
        .await;
    let mut r = runner(&s).with_run_deadline(Duration::from_millis(100));
    let steps = vec![step(Mode::Read, "team.info", json!({})); 3];
    let (out, ok) = r.run(&steps).await;
    assert!(!ok);
    assert_eq!(out.len(), 2);
    assert_eq!(out[0]["ok"], true);
    assert_eq!(
        out[1],
        json!({"ok": false, "error": "run_deadline", "step": 1})
    );
    assert_eq!(calls(&s, "team.info").await.len(), 1);
    // What the watchdog prints on a hard stop: every finished step.
    assert_eq!(*r.finished_steps().lock().unwrap(), out);
}

/// Two processes (two pacers on one state directory) share the gap between calls.
#[tokio::test]
async fn calls_are_paced_across_processes() {
    let s = server().await;
    Mock::given(path("/api/team.info"))
        .respond_with(ok(json!({"ok": true})))
        .mount(&s)
        .await;
    let dir = pace_dir();
    let gap = Duration::from_millis(150);
    let mut a = runner_with(&s, Pacer::new(&dir).with_gap(gap));
    let mut b = runner_with(&s, Pacer::new(&dir).with_gap(gap));
    let start = Instant::now();
    for _ in 0..2 {
        a.step(&step(Mode::Read, "team.info", json!({})))
            .await
            .unwrap();
        b.step(&step(Mode::Read, "team.info", json!({})))
            .await
            .unwrap();
    }
    assert!(
        start.elapsed() >= gap * 3,
        "not paced: {:?}",
        start.elapsed()
    );
}

/// A stamp in the future (the wall clock stepped back) waits one gap, not until the stamp.
#[tokio::test]
async fn future_stamp_is_clamped_to_one_gap() {
    let dir = pace_dir();
    plant(&dir, "last_call_ms", wall_ms() + 3_600_000);
    let gap = Duration::from_millis(200);
    let pacer = Pacer::new(&dir).with_gap(gap);
    let start = Instant::now();
    drop(pacer.admit(later()).await.unwrap());
    let waited = start.elapsed();
    assert!(waited < gap * 2, "waited {waited:?}");
}

/// The admitted call keeps the pace lock until its send is done: another process cannot
/// admit meanwhile, and the two sends are at least one gap apart.
#[tokio::test]
async fn lock_is_held_until_send() {
    let dir = pace_dir();
    let gap = Duration::from_millis(100);
    let a = Pacer::new(&dir).with_gap(gap);
    let b = Pacer::new(&dir).with_gap(gap);
    let start = Instant::now();
    let guard = a.admit(later()).await.unwrap();
    let a_sent = start.elapsed();
    let second = tokio::spawn(async move {
        let guard = b.admit(later()).await.unwrap();
        (start.elapsed(), guard)
    });
    // A slow send: longer than the gap.
    tokio::time::sleep(gap * 4).await;
    assert!(!second.is_finished(), "admitted while the lock was held");
    let a_done = start.elapsed();
    drop(guard);
    let (b_sent, _guard) = second.await.unwrap();
    assert!(
        b_sent >= a_done,
        "admitted at {b_sent:?}, before {a_done:?}"
    );
    assert!(b_sent - a_sent >= gap, "sends {a_sent:?} and {b_sent:?}");
}

/// The runner keeps the pace lock while its request is in flight: another process admits
/// only after the reply has arrived.
#[tokio::test]
async fn runner_holds_the_lock_until_the_reply() {
    let s = server().await;
    let delay = Duration::from_millis(400);
    Mock::given(path("/api/team.info"))
        .respond_with(ok(json!({"ok": true})).set_delay(delay))
        .mount(&s)
        .await;
    let dir = pace_dir();
    let mut a = runner_with(&s, Pacer::new(&dir).with_gap(Duration::ZERO));
    let b = Pacer::new(&dir).with_gap(Duration::ZERO);
    let start = Instant::now();
    let first = tokio::spawn(async move {
        a.step(&step(Mode::Read, "team.info", json!({})))
            .await
            .unwrap();
    });
    tokio::time::sleep(Duration::from_millis(100)).await;
    let _guard = b.admit(later()).await.unwrap();
    let b_admitted = start.elapsed();
    first.await.unwrap();
    assert_eq!(calls(&s, "team.info").await.len(), 1);
    assert!(
        b_admitted >= delay,
        "admitted at {b_admitted:?}, before the reply"
    );
}

/// Waiting for another process's lock ends at the run deadline with `run_deadline`, not at
/// the watchdog's hard stop.
#[tokio::test]
async fn the_lock_wait_ends_at_the_run_deadline() {
    let s = server().await;
    Mock::given(path("/api/team.info"))
        .respond_with(ok(json!({"ok": true})))
        .mount(&s)
        .await;
    let dir = pace_dir();
    let held = Pacer::new(&dir)
        .with_gap(Duration::ZERO)
        .admit(later())
        .await
        .unwrap();
    let mut r = runner_with(&s, Pacer::new(&dir).with_gap(Duration::ZERO))
        .with_run_deadline(Duration::from_millis(300));
    let start = Instant::now();
    let (out, ok) = r.run(&[step(Mode::Read, "team.info", json!({}))]).await;
    let waited = start.elapsed();
    drop(held);
    assert!(!ok);
    assert_eq!(
        out,
        vec![json!({"ok": false, "error": "run_deadline", "step": 0})]
    );
    assert!(waited < Duration::from_secs(1), "waited {waited:?}");
    assert!(calls(&s, "team.info").await.is_empty());
}

/// A limit stored far ahead (the wall clock stepped back after a `Retry-After`) refuses calls
/// for at most `MAX_LIMIT`.
#[tokio::test]
async fn a_limit_far_ahead_is_capped() {
    let dir = pace_dir();
    plant(&dir, "limited_until_ms", wall_ms() + 3_600_000);
    let pacer = Pacer::new(&dir);
    match pacer.check() {
        Err(Failure::Api { error, retry_after }) => {
            assert_eq!(error, "rate_limited_until");
            assert_eq!(retry_after, Some(MAX_LIMIT.as_secs()));
        }
        other => panic!("expected a limit, got {other:?}"),
    }
    let wait = pacer.limited(Duration::from_secs(5));
    assert!(wait <= MAX_LIMIT + Duration::from_millis(5), "{wait:?}");
}

/// A forward clock step makes the shared stamp look old; the process's own last call still
/// holds the gap.
#[tokio::test]
async fn own_gap_holds_after_a_forward_clock_step() {
    let dir = pace_dir();
    let gap = Duration::from_millis(200);
    let pacer = Pacer::new(&dir).with_gap(gap);
    drop(pacer.admit(later()).await.unwrap());
    let first = Instant::now();
    plant(&dir, "last_call_ms", wall_ms() - 3_600_000);
    drop(pacer.clone().admit(later()).await.unwrap());
    let apart = first.elapsed();
    assert!(
        apart >= gap - Duration::from_millis(2),
        "calls {apart:?} apart"
    );
}

/// The stored call time never lies before the call: a time rounded down to the millisecond
/// lets the next process start up to 1 ms early, so two calls land under the gap.
#[tokio::test]
async fn the_stamped_call_time_is_not_before_the_call() {
    let dir = pace_dir();
    let pacer = Pacer::new(&dir).with_gap(Duration::ZERO);
    let micros = || {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_micros() as u64
    };
    for _ in 0..50 {
        let before = micros();
        drop(pacer.admit(later()).await.unwrap());
        let state: Value =
            serde_json::from_slice(&std::fs::read(dir.join("pace.json")).unwrap()).unwrap();
        let stamp = state["last_call_ms"].as_u64().unwrap() * 1000;
        assert!(stamp >= before, "stamp {stamp} before the call at {before}");
    }
}

#[tokio::test]
async fn the_daily_budget_is_shared_and_enforced() {
    let s = server().await;
    Mock::given(path("/api/team.info"))
        .respond_with(ok(json!({"ok": true})))
        .mount(&s)
        .await;
    let dir = pace_dir();
    let pacer = || Pacer::new(&dir).with_gap(Duration::ZERO).with_budget(3);
    let mut a = runner_with(&s, pacer());
    let mut b = runner_with(&s, pacer());
    for use_a in [true, false, true] {
        let r = if use_a { &mut a } else { &mut b };
        r.step(&step(Mode::Read, "team.info", json!({})))
            .await
            .unwrap();
    }
    assert_eq!(pacer().count_today(), 3);
    let error = api_error(b.step(&step(Mode::Read, "team.info", json!({}))).await);
    assert_eq!(error, "daily_budget_spent");
    assert!(pacer().check().is_err());
    assert_eq!(calls(&s, "team.info").await.len(), 3);
}

#[tokio::test]
async fn transport_failures_carry_no_url_or_secret() {
    // A closed local port: the request fails in transport.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    drop(listener);
    let base = Url::parse(&format!("http://{addr}/api/?secret=QUERYSECRET")).unwrap();
    let c = Client::new(Session::new(TOKEN, COOKIE), base, "test/1.0");
    let e = c.raw("team.info", &[]).await.unwrap_err();
    let out = api_failure(e).to_json().to_string();
    assert!(out.contains("http_error"), "{out}");
    for leak in [
        "127.0.0.1",
        &addr.port().to_string(),
        "QUERYSECRET",
        "team.info",
        TOKEN,
        COOKIE,
    ] {
        assert!(!out.contains(leak), "{leak} in {out}");
    }
}

#[tokio::test]
async fn upload_posts_to_the_self_dm_with_a_prefixed_comment() {
    let s = server().await;
    // The upload calls share the runner's retry: one rate limit is waited out.
    Mock::given(path("/api/files.getUploadURLExternal"))
        .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "1"))
        .up_to_n_times(1)
        .mount(&s)
        .await;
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
        json!({"content": "hi", "initial_comment": "a file", "filename": "a.txt"}),
    ))
    .await
    .unwrap();
    let slots = calls(&s, "files.getUploadURLExternal").await;
    assert_eq!(slots.len(), 2);
    let slot = &slots[1];
    assert_eq!(
        field(slot, "filename").as_deref(),
        Some("rusty-slack-test-a.txt")
    );
    let done = &calls(&s, "files.completeUploadExternal").await[0];
    assert_eq!(field(done, "channel_id").as_deref(), Some(DM));
    assert_eq!(
        field(done, "initial_comment").as_deref(),
        Some("[rusty-slack test] a file")
    );
}

/// The gateway keeps the pace lock through its handshake and releases it once connected, not
/// at the end of the recording.
#[tokio::test]
async fn gateway_holds_the_lock_through_the_handshake() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let handshake_delay = Duration::from_millis(300);
    let server = tokio::spawn(async move {
        let (tcp, _) = listener.accept().await.unwrap();
        tokio::time::sleep(handshake_delay).await;
        let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
        while let Some(Ok(_)) = ws.next().await {}
    });
    let dir = pace_dir();
    let a = Pacer::new(&dir).with_gap(Duration::ZERO);
    let b = Pacer::new(&dir).with_gap(Duration::ZERO);
    let rec = Recording {
        base: Url::parse(&format!("ws://{addr}/")).unwrap(),
        team_id: "T0TEAM1234".into(),
        duration: Duration::from_millis(1500),
        ping_every: Duration::from_secs(10),
        only_channel: None,
        user_agent: "test/1.0".into(),
    };
    let start = Instant::now();
    let admitted = a.admit(later()).await.unwrap();
    let recording = tokio::spawn(async move {
        let out = record(
            &Session::new(TOKEN, COOKIE),
            &rec,
            &Redactor::new(b"s"),
            Some(admitted),
        )
        .await;
        (out, start.elapsed())
    });
    let _guard = b.admit(later()).await.unwrap();
    let b_admitted = start.elapsed();
    let (out, ended) = recording.await.unwrap();
    server.await.unwrap();
    assert_eq!(out["ok"], true);
    assert!(
        b_admitted >= handshake_delay,
        "admitted at {b_admitted:?}, during the handshake"
    );
    assert!(
        b_admitted < ended,
        "admitted at {b_admitted:?}, after the recording"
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
    let out = record(
        &Session::new(TOKEN, COOKIE),
        &rec,
        &Redactor::new(b"s"),
        None,
    )
    .await;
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
