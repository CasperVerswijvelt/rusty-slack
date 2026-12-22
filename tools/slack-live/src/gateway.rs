//! Records realtime event shapes from the web client gateway for a fixed time, alone or while
//! `self` steps run on the web API. Sends nothing on the socket
//! but `{"type":"ping"}` frames (and the websocket's own pong replies). No reconnect.

use crate::pace::Admitted;
use crate::policy::{Step, check_recording_steps};
use crate::redact::Redactor;
use crate::runner::{Failure, Runner};
use crate::shape::error_code;
use futures_util::{SinkExt, StreamExt};
use secrecy::{ExposeSecret, SecretString};
use serde_json::{Map, Value, json};
use slack_api::Session;
use std::collections::BTreeMap;
use std::time::Duration;
use tokio::time::Instant;
use tokio_tungstenite::Connector;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::header::{COOKIE, ORIGIN, USER_AGENT};
use tokio_tungstenite::tungstenite::http::{HeaderValue, StatusCode};
use tokio_tungstenite::tungstenite::{Error as WsError, Message as Frame};
use url::Url;

/// Events kept in full (redacted); the counts cover every event.
const MAX_EVENTS: usize = 200;
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(20);
/// No step starts in the last part of a recording, so its events can still arrive.
pub const STEP_MARGIN: Duration = Duration::from_secs(5);

pub struct Recording {
    /// `wss://wss-primary.slack.com/` (`ws://` only to loopback, for tests).
    pub base: Url,
    pub team_id: String,
    pub duration: Duration,
    pub ping_every: Duration,
    /// Keep only events in this conversation (the self-DM), and show its prefixed text.
    pub only_channel: Option<String>,
    pub user_agent: String,
}

/// Connects and records until `duration` after the call (the handshake included), and returns the redacted summary.
/// `admitted` (the pace lock) is held until the handshake returns, then released.
pub async fn record(
    session: &Session,
    rec: &Recording,
    redactor: &Redactor,
    admitted: Option<Admitted>,
) -> Value {
    record_while(session, rec, redactor, admitted, std::future::ready(())).await
}

/// As [`record`], and runs `steps` (`self` steps only) on `runner` once the first event came.
/// No step starts within [`STEP_MARGIN`] of the end, and one still running at the end is
/// dropped (`"error": "recording_ended"`): it may have landed. Without a handshake or a first
/// event no step ran (`"error": "not_started"` at step 0). Adds `steps` as `run` prints
/// them, and `ok` is false when one failed.
pub async fn record_with_steps(
    session: &Session,
    rec: &Recording,
    redactor: &Redactor,
    admitted: Option<Admitted>,
    runner: &mut Runner,
    steps: &[Step],
) -> Value {
    if let Err(r) = check_recording_steps(steps) {
        return Failure::from(r).to_json();
    }
    runner.set_run_deadline(rec.duration.saturating_sub(STEP_MARGIN));
    let (mut started, mut result) = (false, None);
    let work = async {
        started = true;
        result = Some(runner.run(steps).await);
    };
    let mut out = record_while(session, rec, redactor, admitted, work).await;
    let (done, steps_ok) = result.unwrap_or_else(|| {
        let finished = runner.finished_steps();
        let mut done = finished.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let error = if started {
            "recording_ended"
        } else {
            "not_started"
        };
        done.push(json!({"ok": false, "error": error, "step": done.len()}));
        (done, false)
    });
    out["ok"] = json!(out["ok"] == true && steps_ok);
    out["steps"] = Value::Array(done);
    out
}

/// The recording itself, polling `work` from the first event on. `work` is dropped at the end.
async fn record_while(
    session: &Session,
    rec: &Recording,
    redactor: &Redactor,
    admitted: Option<Admitted>,
    work: impl Future<Output = ()>,
) -> Value {
    // The handshake counts against the recording time, so a run never outlasts `duration`.
    let deadline = Instant::now() + rec.duration;
    let loopback = matches!(rec.base.host_str(), Some("127.0.0.1" | "localhost"));
    if !(rec.base.scheme() == "wss" || (rec.base.scheme() == "ws" && loopback)) {
        return json!({"ok": false, "error": "gateway_base_not_wss"});
    }
    let url = gateway_url(&rec.base, &session.token, &rec.team_id);
    let Ok(mut request) = url.expose_secret().into_client_request() else {
        return json!({"ok": false, "error": "bad_gateway_url"});
    };
    let Ok(mut cookie) = HeaderValue::from_str(&format!("d={}", session.d_cookie.expose_secret()))
    else {
        return json!({"ok": false, "error": "bad_cookie"});
    };
    cookie.set_sensitive(true);
    let headers = request.headers_mut();
    headers.insert(COOKIE, cookie);
    if let Ok(ua) = HeaderValue::from_str(&rec.user_agent) {
        headers.insert(USER_AGENT, ua);
    }
    headers.insert(ORIGIN, HeaderValue::from_static("https://app.slack.com"));
    let connector = Connector::Rustls(slack_api::gateway_tls_config());
    let handshake =
        tokio_tungstenite::connect_async_tls_with_config(request, None, true, Some(connector));
    let handshake_until = (Instant::now() + HANDSHAKE_TIMEOUT).min(deadline);
    let connected = tokio::time::timeout_at(handshake_until, handshake).await;
    drop(admitted);
    let mut ws = match connected {
        Ok(Ok((ws, _))) => ws,
        // The error may hold the URL: reduce it to a code.
        Ok(Err(WsError::Http(r)))
            if matches!(r.status(), StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) =>
        {
            return json!({"ok": false, "error": "auth_failed"});
        }
        Ok(Err(_)) => return json!({"ok": false, "error": "connect_failed"}),
        Err(_) => return json!({"ok": false, "error": "connect_timeout"}),
    };

    let redactor = redactor.clone().self_dm(rec.only_channel.is_some());
    let mut ping = tokio::time::interval_at(Instant::now() + rec.ping_every, rec.ping_every);
    let mut ping_id = 0u64;
    let mut counts: BTreeMap<String, u64> = BTreeMap::new();
    let mut events = Vec::new();
    let (mut skipped, mut closed) = (0u64, false);
    let mut work = std::pin::pin!(work);
    let (mut live, mut worked) = (false, false);
    loop {
        tokio::select! {
            () = tokio::time::sleep_until(deadline) => break,
            () = &mut work, if live && !worked => worked = true,
            _ = ping.tick() => {
                ping_id += 1;
                let frame = json!({"type": "ping", "id": ping_id}).to_string();
                if ws.send(Frame::text(frame)).await.is_err() {
                    closed = true;
                    break;
                }
            }
            frame = ws.next() => match frame {
                Some(Ok(Frame::Text(text))) => {
                    live = true;
                    let Ok(event) = serde_json::from_str::<Value>(&text) else {
                        *counts.entry("<not json>".into()).or_default() += 1;
                        continue;
                    };
                    if let Some(only) = &rec.only_channel
                        && channel_of(&event).as_deref() != Some(only.as_str())
                    {
                        skipped += 1;
                        continue;
                    }
                    *counts.entry(kind(&event)).or_default() += 1;
                    if events.len() < MAX_EVENTS {
                        events.push(redactor.redact(&event));
                    }
                }
                Some(Ok(_)) => {}
                Some(Err(_)) | None => {
                    closed = true;
                    break;
                }
            }
        }
    }
    let _ = ws.close(None).await;
    let mut out = Map::new();
    out.insert("ok".into(), json!(true));
    out.insert("closed_by_server".into(), json!(closed));
    out.insert("counts".into(), json!(counts));
    if rec.only_channel.is_some() {
        out.insert("skipped_other_channels".into(), json!(skipped));
    }
    out.insert("events".into(), Value::Array(events));
    Value::Object(out)
}

/// `type` or `type/subtype`, plain characters only.
fn kind(event: &Value) -> String {
    let t = error_code(event["type"].as_str().unwrap_or("<no type>"));
    match event["subtype"].as_str() {
        Some(s) => format!("{t}/{}", error_code(s)),
        None => t,
    }
}

/// The conversation an event belongs to, where it names one.
fn channel_of(event: &Value) -> Option<String> {
    [
        &event["channel"],
        &event["channel"]["id"],
        &event["item"]["channel"],
        &event["channel_id"],
    ]
    .into_iter()
    .find_map(|v| v.as_str().map(String::from))
}

/// The only place the token goes into a URL. Same query as the app's gateway.
fn gateway_url(base: &Url, token: &SecretString, team_id: &str) -> SecretString {
    let mut url = base.clone();
    url.query_pairs_mut()
        .clear()
        .append_pair("token", token.expose_secret())
        .append_pair("gateway_server", &format!("{team_id}-1"))
        .append_pair("slack_client", "desktop")
        .append_pair("batch_presence_aware", "1");
    SecretString::from(String::from(url))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pace::Pacer;
    use crate::policy::Mode;
    use slack_api::Client;
    use tokio::net::TcpListener;
    use wiremock::matchers::path;
    use wiremock::{Mock, MockServer, ResponseTemplate};

    /// A gateway that sends one event (`hello`) or nothing, then keeps the socket open.
    async fn gateway(hello: bool) -> Url {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}/", l.local_addr().unwrap());
        tokio::spawn(async move {
            let (tcp, _) = l.accept().await.unwrap();
            let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
            if hello {
                let _ = ws.send(Frame::text(r#"{"type": "hello"}"#)).await;
            }
            while ws.next().await.is_some() {}
        });
        url.parse().unwrap()
    }

    /// Records for `ms` with one post, whose reply takes `slow`. Returns the output and the
    /// number of posts sent.
    async fn run(hello: bool, ms: u64, slow: Duration, steps: &[Step]) -> (Value, usize) {
        let s = MockServer::start().await;
        for (m, reply, delay) in [
            (
                "auth.test",
                json!({"ok": true, "user_id": "U0ME123456"}),
                Duration::ZERO,
            ),
            (
                "conversations.open",
                json!({"ok": true, "channel": {"id": "D0SELF1234"}}),
                Duration::ZERO,
            ),
            (
                "chat.postMessage",
                json!({"ok": true, "ts": "1700000001.000100"}),
                slow,
            ),
        ] {
            Mock::given(path(format!("/api/{m}")))
                .respond_with(
                    ResponseTemplate::new(200)
                        .set_body_json(reply)
                        .set_delay(delay),
                )
                .mount(&s)
                .await;
        }
        let session = Session::new("xoxc-test", "xoxd-test");
        let base = format!("{}/api/", s.uri()).parse().unwrap();
        let dir = std::env::temp_dir().join(format!(
            "slack-live-gateway-{}-{}",
            std::process::id(),
            s.address().port()
        ));
        let redactor = Redactor::new(b"salt");
        let mut runner = Runner::new(
            Client::new(session.clone(), base, "test/1.0"),
            redactor.clone(),
            Pacer::new(dir).with_gap(Duration::ZERO),
        );
        let rec = Recording {
            base: gateway(hello).await,
            team_id: "T0TEAM1234".into(),
            duration: Duration::from_millis(ms),
            ping_every: Duration::from_secs(10),
            only_channel: None,
            user_agent: "test/1.0".into(),
        };
        let out = record_with_steps(&session, &rec, &redactor, None, &mut runner, steps).await;
        let all = s.received_requests().await.unwrap();
        let posts = all
            .iter()
            .filter(|r| r.url.path() == "/api/chat.postMessage")
            .count();
        (out, posts)
    }

    fn post(mode: Mode) -> Vec<Step> {
        vec![Step {
            mode,
            method: "chat.postMessage".into(),
            params: json!({"channel": "self", "text": "x"}),
        }]
    }

    #[tokio::test]
    async fn steps_run_during_the_recording_and_within_its_deadline() {
        let margin = STEP_MARGIN.as_millis() as u64;
        let own = post(Mode::SelfDm);
        let (out, posts) = run(true, margin + 1000, Duration::ZERO, &own).await;
        assert_eq!((&out["ok"], posts), (&json!(true), 1), "{out}");
        assert_eq!(out["counts"]["hello"], 1);
        assert_eq!(out["steps"][0]["ok"], true);

        // Too short a recording leaves no time for a step.
        let (out, posts) = run(true, 500, Duration::ZERO, &own).await;
        assert_eq!((&out["ok"], posts), (&json!(false), 0), "{out}");
        assert_eq!(out["steps"][0]["error"], "run_deadline");

        // A step still waiting at the end is dropped and reported.
        let (out, posts) = run(true, margin + 1000, Duration::from_secs(20), &own).await;
        assert_eq!((&out["ok"], posts), (&json!(false), 1), "{out}");
        assert_eq!(out["steps"][0]["error"], "recording_ended");
    }

    #[tokio::test]
    async fn no_step_runs_before_the_first_event_or_off_the_policy() {
        let (out, posts) = run(false, 5500, Duration::ZERO, &post(Mode::SelfDm)).await;
        assert_eq!((&out["ok"], posts), (&json!(false), 0), "{out}");
        assert_eq!(out["steps"][0]["error"], "not_started");
        let (out, posts) = run(true, 5500, Duration::ZERO, &post(Mode::Read)).await;
        assert!(out["refused"].is_string(), "{out}");
        assert_eq!(posts, 0);
    }
}
