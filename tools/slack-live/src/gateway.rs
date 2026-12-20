//! Records realtime event shapes from the web client gateway for a fixed time. Sends nothing
//! but `{"type":"ping"}` frames (and the websocket's own pong replies). No reconnect.

use crate::pace::Admitted;
use crate::redact::Redactor;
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
    loop {
        tokio::select! {
            () = tokio::time::sleep_until(deadline) => break,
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
