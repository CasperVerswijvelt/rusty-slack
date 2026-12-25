use super::*;
use crate::press::tests::{TS, app_message, says, target};
use slack_api::Session;
use wiremock::matchers::path;
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

const DM: &str = "D0SELF1234";

async fn mount(s: &MockServer, method: &str, status: u16, reply: Value) {
    Mock::given(path(format!("/api/{method}")))
        .respond_with(ResponseTemplate::new(status).set_body_json(reply))
        .mount(s)
        .await;
}

async fn server() -> MockServer {
    let s = MockServer::start().await;
    let auth = json!({"ok": true, "user_id": "U0ME123456", "team_id": "T0TEAM1234"});
    mount(&s, "auth.test", 200, auth).await;
    let open = json!({"ok": true, "channel": {"id": DM}});
    mount(&s, "conversations.open", 200, open).await;
    s
}

/// A runner whose pace state is in a temp folder: keep the guard bound.
fn runner(s: &MockServer) -> (tempfile::TempDir, Runner) {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("pace");
    let base = format!("{}/api/", s.uri()).parse().unwrap();
    // The default retry wait: a press must not use it.
    let client = Client::new(Session::new("xoxc-test", "xoxd-test"), base, "test/1.0");
    let runner = Runner::new(
        client,
        Redactor::new(b"salt"),
        Pacer::new(dir).with_gap(Duration::ZERO),
    );
    (tmp, runner)
}

async fn sent(s: &MockServer, method: &str) -> Vec<Request> {
    let all = s.received_requests().await.unwrap();
    let p = format!("/api/{method}");
    all.into_iter().filter(|r| r.url.path() == p).collect()
}

fn field(r: &Request, key: &str) -> Option<String> {
    url::form_urlencoded::parse(&r.body)
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.into_owned())
}

fn refused<T: std::fmt::Debug>(r: Result<T, Failure>) -> String {
    match r {
        Err(Failure::Refused(r)) => r.0,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

async fn press_server(status: u16, reply: Value) -> MockServer {
    let s = server().await;
    let history = json!({"ok": true, "messages": [app_message()]});
    mount(&s, "conversations.history", 200, history).await;
    mount(&s, "blocks.actions", status, reply).await;
    s
}

#[tokio::test]
async fn a_press_without_the_approval_sends_nothing() {
    let s = press_server(200, json!({"ok": true})).await;
    let (_tmp, mut r) = runner(&s);
    refused(r.press_with(&target(2), &mut says(false)).await);
    // The refused try was this process's one press.
    let mut yes = says(true);
    assert!(refused(r.press_with(&target(2), &mut yes).await).contains("one press"));
    assert!(yes.asked.is_empty());

    // The dialog never outlasts the run, and an approval after the deadline is too late.
    struct Slow(Duration);
    impl Approve for Slow {
        fn approve(&mut self, _: &str, wait: Duration) -> Result<(), Refusal> {
            self.0 = wait;
            std::thread::sleep(wait + Duration::from_millis(50));
            Ok(())
        }
    }
    let (_tmp, late) = runner(&s);
    let mut late = late.with_run_deadline(Duration::from_secs(5));
    let mut slow = Slow(Duration::MAX);
    assert!(late.press_with(&target(2), &mut slow).await.is_err());
    assert!(slow.0 <= Duration::from_secs(5), "{:?}", slow.0);
    assert!(sent(&s, "blocks.actions").await.is_empty());
}

/// `press`, the only way in for the CLI, asks the system (a refusing stand-in here).
#[tokio::test]
async fn the_public_press_asks_the_system_dialog() {
    let s = press_server(200, json!({"ok": true})).await;
    let (_tmp, mut r) = runner(&s);
    let r = refused(r.press(&target(2)).await);
    assert!(r.starts_with("system dialog, 60s: press a button"), "{r}");
    assert!(sent(&s, "blocks.actions").await.is_empty());
}

#[tokio::test]
async fn a_confirmed_press_is_sent_once_with_redacted_output() {
    let reply = json!({"ok": true, "note": "secret-value", "id": "C0PUBLIC12"});
    let s = press_server(200, reply).await;
    let (_tmp, mut r) = runner(&s);
    let mut yes = says(true);
    let out = r
        .press_with(&target(2), &mut yes)
        .await
        .unwrap()
        .to_string();
    assert!(
        !out.contains("secret") && !out.contains("C0PUBLIC12"),
        "{out}"
    );
    refused(r.press_with(&target(2), &mut yes).await);
    let calls = sent(&s, "blocks.actions").await;
    assert_eq!(calls.len(), 1);
    assert!(field(&calls[0], "container").unwrap().contains(TS));
}

#[tokio::test]
async fn a_failed_press_is_never_retried() {
    let limited = Mock::given(path("/api/blocks.actions"))
        .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "1"));
    let s = server().await;
    let history = json!({"ok": true, "messages": [app_message()]});
    mount(&s, "conversations.history", 200, history).await;
    limited.mount(&s).await;
    let broken = press_server(500, json!({})).await;
    for s in [s, broken] {
        let (_tmp, mut r) = runner(&s);
        let out = r.press_with(&target(2), &mut says(true)).await;
        assert!(matches!(out, Err(Failure::Api { .. })), "{out:?}");
        assert_eq!(sent(&s, "blocks.actions").await.len(), 1);
    }
}

fn draft(id: &str, channel: &str, text: &str) -> Value {
    json!({"id": id, "last_updated_ts": "1700000000.000100", "is_sent": false,
            "is_deleted": false, "destinations": [{"channel_id": channel}],
            "blocks": [{"type": "rich_text", "elements": [{"type": "rich_text_section",
                "elements": [{"type": "text", "text": text}]}]}]})
}

async fn draft_server() -> MockServer {
    let s = server().await;
    let drafts = json!({"ok": true, "has_more": false, "files": [{"name": "private.pdf"}],
            "drafts": [
                draft("Dr0NOTE1234", DM, "my own plan"),
                draft("Dr0OTHER123", "C0OTHER123", "[rusty-slack test] elsewhere"),
                draft("Dr0TEST1234", DM, "[rusty-slack test] later")]});
    mount(&s, "drafts.list", 200, drafts).await;
    for m in ["drafts.create", "drafts.update", "drafts.delete"] {
        mount(&s, m, 200, json!({"ok": true})).await;
    }
    s
}

fn step(method: &str, params: Value) -> Step {
    Step {
        mode: Mode::SelfDm,
        method: method.into(),
        params,
    }
}

#[tokio::test]
async fn only_the_tools_own_drafts_are_changed_or_listed() {
    let s = draft_server().await;
    let (_tmp, mut r) = runner(&s);
    let update = |id: &str| {
        step(
            "drafts.update",
            json!({"draft_id": id, "destinations": [{"channel_id": "self"}],
                    "text": "moved", "date_scheduled": 1900000000}),
        )
    };
    let delete = |id: &str| step("drafts.delete", json!({"draft_id": id}));
    for id in ["Dr0NOTE1234", "Dr0OTHER123", "Dr0GONE1234"] {
        for st in [update(id), delete(id)] {
            assert!(
                refused(r.step(&st).await).contains("not a test draft"),
                "{id}"
            );
        }
    }
    assert!(sent(&s, "drafts.update").await.is_empty());
    assert!(sent(&s, "drafts.delete").await.is_empty());

    r.step(&update("Dr0TEST1234")).await.unwrap();
    r.step(&delete("Dr0TEST1234")).await.unwrap();
    let now = json!({"draft_id": "Dr0TEST1234", "client_last_updated_ts": "now"});
    r.step(&step("drafts.delete", now)).await.unwrap();
    let version = |r: &Request| field(r, "client_last_updated_ts").unwrap();
    let updates = sent(&s, "drafts.update").await;
    assert_eq!(version(&updates[0]), "1700000000.0001000");
    assert!(field(&updates[0], "client_msg_id").is_some());
    let deletes = sent(&s, "drafts.delete").await;
    assert_eq!(version(&deletes[0]), "1700000000.0001000");
    assert!(is_ts(&version(&deletes[1])) && version(&deletes[1]) != "1700000000.000100");

    let out = r.step(&step("drafts.list", json!({}))).await.unwrap();
    assert_eq!(out["drafts"].as_array().unwrap().len(), 1);
    assert_eq!(out["other_drafts_hidden"], 2);
    assert!(out.get("files").is_none());
    // References see the filtered list too.
    let last = r.replies.last().unwrap().to_string();
    assert!(!last.contains("my own plan") && !last.contains("elsewhere"));
}

#[tokio::test]
async fn a_scheduled_draft_is_addressed_to_the_self_dm() {
    let s = draft_server().await;
    let p = json!({"destinations": [{"channel_id": "self"}], "text": "later",
            "date_scheduled": 1900000000});
    let (_tmp, mut r) = runner(&s);
    r.step(&step("drafts.create", p)).await.unwrap();
    let c = &sent(&s, "drafts.create").await[0];
    assert_eq!(
        field(c, "destinations").unwrap(),
        format!(r#"[{{"channel_id":"{DM}"}}]"#)
    );
    assert_eq!(field(c, "is_from_composer").as_deref(), Some("true"));
    let id = field(c, "client_msg_id").unwrap();
    assert_eq!(id.len(), 36);
    assert_eq!(&id[14..15], "4");
}
