//! The calls behind the controls of app messages, against a local `wiremock` server. No network.

mod common;

use std::time::{Duration, Instant};

use common::{COOKIE, TOKEN, client, form, ok_body, requests, slack_error};
use serde_json::{Value, json};
use slack_api::{
    AppRef, AttachmentAction, AttachmentSuggestions, BlockAction, BlockSuggestions, Client,
    ClientToken, Container, ElementValue, Error, OptionGroup, Session,
};
use url::Url;
use wiremock::matchers::any;
use wiremock::{Mock, MockServer, ResponseTemplate};

const CLIENT_TOKEN: &str = "web-1700000300123";
const ACTION: &str = r#"{"type":"button","action_id":"post","value":"secret-value"}"#;
const STATE: &str = r#"{"values":{"b1":{"a1":{"type":"plain_text_input","value":"secret-text"}}}}"#;
const PAYLOAD: &str = r#"{"actions":[{"name":"go","value":"secret-value"}],"attachment_id":"1"}"#;
const VIEW: &str = "V0SECRET";

async fn server(response: ResponseTemplate) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(any())
        .respond_with(response)
        .mount(&server)
        .await;
    server
}

fn app() -> AppRef {
    AppRef {
        bot_id: "B0POLLS".into(),
        app_id: Some("A0POLLS".into()),
        team_id: "T0EXAMPLE".into(),
        function_execution_id: None,
    }
}

fn attachment(ephemeral: bool) -> Container {
    Container::Attachment {
        channel: "C0GENERAL".into(),
        ts: "1700000300.000300".into(),
        attachment_id: 1,
        ephemeral,
    }
}

fn message() -> Container {
    Container::Message {
        channel: "C0GENERAL".into(),
        ts: "1700000300.000300".into(),
        ephemeral: false,
    }
}

fn view() -> Container {
    Container::View {
        view_id: VIEW.into(),
    }
}

fn action(container: Container) -> BlockAction {
    BlockAction {
        app: app(),
        container,
        action: ElementValue(ACTION.into()),
        state: ElementValue(STATE.into()),
        client_token: ClientToken(CLIENT_TOKEN.into()),
    }
}

fn search(container: Container) -> BlockSuggestions {
    BlockSuggestions {
        app: app(),
        container,
        block_id: "b1".into(),
        action_id: "a1".into(),
        query: ElementValue("secret query".into()),
    }
}

fn legacy_action() -> AttachmentAction {
    AttachmentAction {
        bot_id: "B0POLLS".into(),
        bot_user_id: Some("U0POLLS".into()),
        app_id: Some("A0POLLS".into()),
        payload: ElementValue(PAYLOAD.into()),
        client_token: ClientToken(CLIENT_TOKEN.into()),
    }
}

fn legacy_search() -> AttachmentSuggestions {
    AttachmentSuggestions {
        bot_id: "B0POLLS".into(),
        payload: ElementValue(PAYLOAD.into()),
    }
}

/// The fields of the only request, in order, without `container`; and that one as JSON (its key
/// order depends on serde_json's features).
async fn sent(server: &MockServer, method: &str) -> (Vec<(String, String)>, Option<Value>) {
    let all = requests(server, method).await;
    assert_eq!(all.len(), 1, "{method}");
    let (container, rest): (Vec<_>, Vec<_>) = form(&all[0])
        .into_iter()
        .partition(|(k, _)| k == "container");
    let container = container
        .first()
        .map(|(_, v)| serde_json::from_str(v).unwrap());
    (rest, container)
}

fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(k, v)| ((*k).into(), (*v).into()))
        .collect()
}

fn containers() -> [(Container, Value); 4] {
    let attached = |ephemeral: bool| {
        json!({"type": "message_attachment", "message_ts": "1700000300.000300",
            "attachment_id": 1, "channel_id": "C0GENERAL", "is_ephemeral": ephemeral})
    };
    [
        (
            message(),
            json!({"type": "message", "message_ts": "1700000300.000300",
                "channel_id": "C0GENERAL", "is_ephemeral": false}),
        ),
        (attachment(false), attached(false)),
        (attachment(true), attached(true)),
        (view(), json!({"type": "view", "view_id": VIEW})),
    ]
}

#[tokio::test]
async fn block_action_form_per_container() {
    for (container, want) in containers() {
        let s = server(ok_body(r#"{"ok":true}"#)).await;
        client(&s).block_action(&action(container)).await.unwrap();
        let (fields, container) = sent(&s, "blocks.actions").await;
        assert_eq!(container, Some(want));
        let actions = format!("[{ACTION}]");
        assert_eq!(
            fields,
            pairs(&[
                ("service_id", "B0POLLS"),
                ("service_team_id", "T0EXAMPLE"),
                ("actions", &actions),
                ("client_token", CLIENT_TOKEN),
                ("state", STATE),
                ("app_id", "A0POLLS"),
            ])
        );
    }
}

#[tokio::test]
async fn app_id_and_function_execution_id_go_only_when_known() {
    let s = server(ok_body(r#"{"ok":true}"#)).await;
    let mut a = action(message());
    a.app.app_id = None;
    a.app.function_execution_id = Some("Fx0STEP".into());
    client(&s).block_action(&a).await.unwrap();
    let (fields, _) = sent(&s, "blocks.actions").await;
    let extra: Vec<_> = fields.into_iter().skip(5).collect();
    assert_eq!(extra, pairs(&[("function_execution_id", "Fx0STEP")]));
}

#[tokio::test]
async fn block_suggestions_form_per_container() {
    for (container, want) in containers() {
        let s = server(ok_body(r#"{"ok":true}"#)).await;
        let groups = client(&s).block_suggestions(&search(container)).await;
        assert_eq!(groups.unwrap(), []);
        let (fields, container) = sent(&s, "blocks.suggestions").await;
        assert_eq!(container, Some(want));
        assert_eq!(
            fields,
            pairs(&[
                ("service_id", "B0POLLS"),
                ("service_team_id", "T0EXAMPLE"),
                ("block_id", "b1"),
                ("action_id", "a1"),
                ("value", "secret query"),
                ("app_id", "A0POLLS"),
            ])
        );
    }
}

#[tokio::test]
async fn legacy_forms() {
    let s = server(ok_body(r#"{"ok":true}"#)).await;
    let c = client(&s);
    c.attachment_action(&legacy_action()).await.unwrap();
    c.attachment_suggestions(&legacy_search()).await.unwrap();
    assert_eq!(
        sent(&s, "chat.attachmentAction").await.0,
        pairs(&[
            ("payload", PAYLOAD),
            ("service_id", "B0POLLS"),
            ("client_token", CLIENT_TOKEN),
            ("bot_user_id", "U0POLLS"),
            ("app_id", "A0POLLS"),
        ])
    );
    assert_eq!(
        sent(&s, "chat.attachmentSuggestion").await.0,
        pairs(&[("service_id", "B0POLLS"), ("payload", PAYLOAD)])
    );
}

fn labels(groups: &[OptionGroup]) -> Vec<(Option<&str>, Vec<&str>)> {
    groups
        .iter()
        .map(|g| {
            let options = g.options.iter().map(|o| o.text.text.as_str()).collect();
            (g.label.as_ref().map(|l| l.text.as_str()), options)
        })
        .collect()
}

#[tokio::test]
async fn suggestions_with_options_and_with_groups() {
    let text = |t: &str| json!({"type": "plain_text", "text": t});
    let one = json!({"text": text("High"), "value": "high", "extra": 1});
    let two = json!({"text": text("Low"), "value": "low"});

    let flat = json!({"ok": true, "options": [one, two]}).to_string();
    let s = server(ok_body(&flat)).await;
    let got = client(&s)
        .block_suggestions(&search(message()))
        .await
        .unwrap();
    assert_eq!(labels(&got), [(None, vec!["High", "Low"])]);
    let raw: Value = serde_json::from_str(&got[0].options[0].raw.0).unwrap();
    assert_eq!(raw, one, "an option is kept as received");

    let grouped = json!({"ok": true, "option_groups": [
        {"label": text("Second"), "options": [two]},
        {"label": text("First"), "options": [one]},
    ]});
    let s = server(ok_body(&grouped.to_string())).await;
    let got = client(&s)
        .block_suggestions(&search(message()))
        .await
        .unwrap();
    assert_eq!(
        labels(&got),
        [(Some("Second"), vec!["Low"]), (Some("First"), vec!["High"])]
    );

    let legacy = json!({"ok": true, "option_groups": [
        {"text": "Teams", "options": [{"text": "Blue", "value": "b"}]},
    ]});
    let s = server(ok_body(&legacy.to_string())).await;
    let got = client(&s)
        .attachment_suggestions(&legacy_search())
        .await
        .unwrap();
    assert_eq!(labels(&got), [(Some("Teams"), vec!["Blue"])]);
}

/// Both action calls against `c`.
async fn act(c: &Client) -> [Error; 2] {
    [
        c.block_action(&action(view())).await.unwrap_err(),
        c.attachment_action(&legacy_action()).await.unwrap_err(),
    ]
}

/// Even where a read would wait and retry.
#[tokio::test]
async fn a_rate_limited_action_is_sent_once() {
    for response in [ResponseTemplate::new(429), slack_error("ratelimited")] {
        let s = server(response.insert_header("Retry-After", "1")).await;
        let c = client(&s).with_max_retry_wait(Duration::from_secs(5));
        let started = Instant::now();
        for e in act(&c).await {
            assert!(
                matches!(e, Error::RateLimited { retry_after } if retry_after.as_secs() == 1),
                "{e:?}"
            );
            assert!(!e.may_have_run());
        }
        assert!(started.elapsed() < Duration::from_secs(1));
        assert_eq!(requests(&s, "blocks.actions").await.len(), 1);
        assert_eq!(requests(&s, "chat.attachmentAction").await.len(), 1);
    }
}

fn assert_clean(e: &Error) {
    let mut shown = format!("{e} {e:?}");
    let mut source = std::error::Error::source(e);
    while let Some(s) = source {
        shown += &format!(" {s} {s:?}");
        source = s.source();
    }
    assert_hidden(&shown);
}

fn assert_hidden(shown: &str) {
    for secret in [TOKEN, COOKIE, CLIENT_TOKEN, VIEW, "secret"] {
        assert!(!shown.contains(secret), "{secret} in {shown}");
    }
}

#[tokio::test]
async fn errors_tell_whether_the_app_may_have_got_it() {
    // A reply that echoes what was sent, in a shape that does not read.
    let echo = json!(format!("{CLIENT_TOKEN} {ACTION} {STATE}")).to_string();
    let odd_error = json!({"ok": CLIENT_TOKEN, "error": "x"}).to_string();
    for (what, response, ran) in [
        ("500", ResponseTemplate::new(500), true),
        ("503", ResponseTemplate::new(503), true),
        ("not JSON", ok_body("<html>"), true),
        ("empty", ok_body(""), true),
        ("echo", ok_body(&echo), true),
        ("odd ok", ok_body(&odd_error), true),
        ("404", ResponseTemplate::new(404), false),
        ("Slack error", slack_error("post_error"), false),
        ("signed out", slack_error("invalid_auth"), false),
    ] {
        let s = server(response).await;
        for e in act(&client(&s)).await {
            assert_eq!(e.may_have_run(), ran, "{what}: {e:?}");
            assert_clean(&e);
        }
        assert_eq!(s.received_requests().await.unwrap().len(), 2, "{what}");
    }
}

#[tokio::test]
async fn a_timeout_may_have_run_and_is_sent_once() {
    let slow = ok_body(r#"{"ok":true}"#).set_delay(Duration::from_secs(20));
    let s = server(slow).await;
    let http = reqwest::Client::builder()
        .timeout(Duration::from_millis(200))
        .build()
        .unwrap();
    for e in act(&client(&s).with_http(http)).await {
        assert!(
            matches!(&e, Error::Http(h) if h.is_timeout()),
            "not a timeout: {e:?}"
        );
        assert!(e.may_have_run());
        assert_clean(&e);
    }
    assert_eq!(s.received_requests().await.unwrap().len(), 2);
}

/// The server takes the request and hangs up without an answer.
#[tokio::test]
async fn a_lost_connection_may_have_run() {
    use tokio::io::AsyncReadExt;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let c = client_at(listener.local_addr().unwrap().port());
    let serve = tokio::spawn(async move {
        for _ in 0..2 {
            let (mut socket, _) = listener.accept().await.unwrap();
            let _ = socket.read(&mut [0; 4096]).await;
        }
    });
    for e in act(&c).await {
        assert!(e.may_have_run(), "{e:?}");
        assert_clean(&e);
    }
    serve.await.unwrap();
}

#[tokio::test]
async fn a_failed_connect_did_not_run() {
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    for e in act(&client_at(port)).await {
        assert!(matches!(e, Error::Http(_)), "{e:?}");
        assert!(!e.may_have_run(), "{e:?}");
        assert_clean(&e);
    }
}

fn client_at(port: u16) -> Client {
    let base = Url::parse(&format!("http://127.0.0.1:{port}/api/")).unwrap();
    Client::new(Session::new(TOKEN, COOKIE), base, "rusty-slack-test/1.0")
}

#[test]
fn debug_hides_what_is_sent() {
    assert_hidden(&format!("{:?}", action(view())));
    assert_hidden(&format!("{:?}", search(view())));
    assert_hidden(&format!("{:?}", legacy_action()));
    assert_hidden(&format!("{:?}", legacy_search()));
}
