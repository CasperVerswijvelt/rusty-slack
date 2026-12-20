//! Realtime gateway against a local websocket server on 127.0.0.1. No network.
//! Intervals are a few milliseconds through the config; waits are bounded by `WAIT`.

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use slack_api::{
    ConversationKind, Event, Gateway, GatewayConfig, GatewayEvent, OutFrame, Presence, SavedRef,
    SectionKind, Session, User, connect,
};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message as Frame;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::http::{HeaderMap, StatusCode};
use url::Url;

const TOKEN: &str = "xoxc-1234-SECRET/TOKEN+x";
const COOKIE: &str = "xoxd-SECRET%2FCOOKIE";
const AGENT: &str = "TestAgent/1.0";
/// Upper bound for anything the test waits on. Never reached when the code is right.
const WAIT: Duration = Duration::from_secs(5);
const LONG: Duration = Duration::from_secs(60);

struct Server {
    addr: SocketAddr,
    conns: mpsc::UnboundedReceiver<Conn>,
    accepted: Arc<AtomicUsize>,
}

struct Conn {
    ws: WebSocketStream<TcpStream>,
    uri: String,
    headers: HeaderMap,
}

impl Server {
    /// `reject(n)` answers the n-th handshake (from 0) with that HTTP status instead.
    async fn start(reject: impl Fn(usize) -> Option<u16> + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, conns) = mpsc::unbounded_channel();
        let accepted = Arc::new(AtomicUsize::new(0));
        let count = accepted.clone();
        let reject = Arc::new(reject);
        tokio::spawn(async move {
            while let Ok((tcp, _)) = listener.accept().await {
                let n = count.fetch_add(1, Ordering::SeqCst);
                let status = reject(n);
                let tx = tx.clone();
                tokio::spawn(async move {
                    let mut seen = None;
                    let callback = |req: &Request, resp: Response| {
                        seen = Some((req.uri().to_string(), req.headers().clone()));
                        match status {
                            Some(code) => {
                                let mut err = ErrorResponse::new(None);
                                *err.status_mut() = StatusCode::from_u16(code).unwrap();
                                Err(err)
                            }
                            None => Ok(resp),
                        }
                    };
                    if let Ok(ws) = tokio_tungstenite::accept_hdr_async(tcp, callback).await {
                        let (uri, headers) = seen.unwrap();
                        let _ = tx.send(Conn { ws, uri, headers });
                    }
                });
            }
        });
        Self {
            addr,
            conns,
            accepted,
        }
    }

    async fn accept_all() -> Self {
        Self::start(|_| None).await
    }

    async fn conn(&mut self) -> Conn {
        tokio::time::timeout(WAIT, self.conns.recv())
            .await
            .expect("a connection in time")
            .expect("server running")
    }

    fn config(&self) -> GatewayConfig {
        let mut config = GatewayConfig::new("T123");
        config.base = Url::parse(&format!("ws://{}/", self.addr)).unwrap();
        config.ping_every = LONG;
        config.backoff_initial = Duration::from_millis(10);
        config.backoff_max = Duration::from_millis(80);
        config.backoff_reset_after = LONG;
        config
    }

    fn gateway(&self, config: GatewayConfig) -> Gateway {
        connect(Session::new(TOKEN, COOKIE), config, AGENT)
    }
}

impl Conn {
    async fn send(&mut self, value: Value) {
        self.ws.send(Frame::text(value.to_string())).await.unwrap();
    }

    async fn hello(&mut self) {
        self.send(json!({"type": "hello"})).await;
    }

    /// The next text frame as JSON, `None` once the client is gone.
    async fn recv(&mut self) -> Option<Value> {
        loop {
            match tokio::time::timeout(WAIT, self.ws.next())
                .await
                .expect("a frame in time")
            {
                Some(Ok(Frame::Text(text))) => return Some(serde_json::from_str(&text).unwrap()),
                Some(Ok(Frame::Close(_)) | Err(_)) | None => return None,
                Some(Ok(_)) => {}
            }
        }
    }
}

async fn next(gateway: &mut Gateway) -> Option<GatewayEvent> {
    tokio::time::timeout(WAIT, gateway.next())
        .await
        .expect("an event in time")
}

async fn next_event(gateway: &mut Gateway) -> Event {
    match next(gateway).await {
        Some(GatewayEvent::Event(event)) => event,
        other => panic!("expected an event, got {other:?}"),
    }
}

async fn retry_in(gateway: &mut Gateway) -> Duration {
    match next(gateway).await {
        Some(GatewayEvent::Disconnected { retry_in }) => retry_in,
        other => panic!("expected Disconnected, got {other:?}"),
    }
}

fn assert_jittered(delay: Duration, base_ms: u64) {
    let low = Duration::from_millis(base_ms * 8 / 10);
    let high = Duration::from_millis(base_ms * 12 / 10);
    assert!(
        (low..=high).contains(&delay),
        "{delay:?} not within 20% of {base_ms} ms"
    );
}

#[tokio::test]
async fn connects_with_token_query_cookie_and_gateway_params() {
    let mut server = Server::accept_all().await;
    let mut gateway = server.gateway(server.config());
    let mut conn = server.conn().await;

    let url = Url::parse(&format!("ws://localhost{}", conn.uri)).unwrap();
    let query: Vec<(String, String)> = url.query_pairs().into_owned().collect();
    let get = |key: &str| {
        query
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    };
    assert_eq!(get("token"), Some(TOKEN));
    assert_eq!(get("gateway_server"), Some("T123-1"));
    assert_eq!(get("slack_client"), Some("desktop"));
    assert_eq!(get("batch_presence_aware"), Some("1"));
    assert_eq!(conn.headers["cookie"], format!("d={COOKIE}").as_str());
    assert_eq!(conn.headers["user-agent"], AGENT);
    assert_eq!(conn.headers["origin"], "https://app.slack.com");

    conn.hello().await;
    assert_eq!(next(&mut gateway).await, Some(GatewayEvent::Connected));
}

#[tokio::test]
async fn sends_ping_every_interval() {
    let mut server = Server::accept_all().await;
    let mut config = server.config();
    let every = Duration::from_millis(200);
    config.ping_every = every;
    let start = Instant::now();
    let mut gateway = server.gateway(config);
    let mut conn = server.conn().await;
    conn.hello().await;

    // Four pings on one connection: answered pongs keep it open past two intervals.
    for id in 1..=4u64 {
        let ping = conn.recv().await.expect("a ping");
        assert_eq!(ping, json!({"type": "ping", "id": id}));
        assert!(start.elapsed() >= every * id as u32);
        conn.send(json!({"type": "pong", "reply_to": id})).await;
    }
    assert_eq!(next(&mut gateway).await, Some(GatewayEvent::Connected));
    assert_eq!(server.accepted.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn reconnects_with_backoff_after_close() {
    // Handshakes 1 to 4 fail; the rest succeed.
    let mut server = Server::start(|n| (1..=4).contains(&n).then_some(500)).await;
    let mut config = server.config();
    config.backoff_initial = Duration::from_millis(20);
    config.backoff_max = Duration::from_millis(80);
    let mut gateway = server.gateway(config);

    let mut conn = server.conn().await;
    conn.hello().await;
    assert_eq!(next(&mut gateway).await, Some(GatewayEvent::Connected));
    let start = Instant::now();
    conn.ws.close(None).await.unwrap();

    // A server close retries at once, then backs off: 20, 40, 80, capped at 80 ms.
    assert_eq!(retry_in(&mut gateway).await, Duration::ZERO);
    let mut waited = Duration::ZERO;
    for base in [20, 40, 80, 80] {
        let delay = retry_in(&mut gateway).await;
        assert_jittered(delay, base);
        waited += delay;
    }
    let mut conn = server.conn().await;
    conn.hello().await;
    assert_eq!(next(&mut gateway).await, Some(GatewayEvent::Connected));
    assert!(start.elapsed() >= waited);

    // A short connection keeps the backoff: the next close waits instead of retrying at once.
    conn.ws.close(None).await.unwrap();
    assert_jittered(retry_in(&mut gateway).await, 80);
}

#[tokio::test]
async fn backoff_resets_after_stable_connection() {
    // Handshakes 0, 1 and 3 fail.
    let mut server = Server::start(|n| [0, 1, 3].contains(&n).then_some(500)).await;
    let mut config = server.config();
    config.backoff_initial = Duration::from_millis(20);
    config.backoff_max = Duration::from_millis(80);
    config.backoff_reset_after = Duration::ZERO;
    let mut gateway = server.gateway(config);

    assert_jittered(retry_in(&mut gateway).await, 20);
    assert_jittered(retry_in(&mut gateway).await, 40);
    let mut conn = server.conn().await;
    conn.hello().await;
    assert_eq!(next(&mut gateway).await, Some(GatewayEvent::Connected));
    conn.ws.close(None).await.unwrap();

    assert_eq!(retry_in(&mut gateway).await, Duration::ZERO);
    assert_jittered(retry_in(&mut gateway).await, 20);
}

#[tokio::test]
async fn reconnects_when_pongs_stop() {
    let mut server = Server::accept_all().await;
    let mut config = server.config();
    let every = Duration::from_millis(200);
    config.ping_every = every;
    let start = Instant::now();
    let mut gateway = server.gateway(config);

    let mut conn = server.conn().await;
    conn.hello().await;
    assert_eq!(next(&mut gateway).await, Some(GatewayEvent::Connected));
    // Two pings go unanswered, then the client drops the connection.
    assert_eq!(conn.recv().await.unwrap()["id"], 1);
    assert_eq!(conn.recv().await.unwrap()["id"], 2);
    assert_eq!(conn.recv().await, None);

    assert_jittered(retry_in(&mut gateway).await, 10);
    // Pings at 1 and 2 intervals, the drop at 3.
    assert!(start.elapsed() >= every * 3);
    let mut conn = server.conn().await;
    conn.hello().await;
    assert_eq!(next(&mut gateway).await, Some(GatewayEvent::Connected));
}

#[tokio::test]
async fn goodbye_reconnects_at_once() {
    let mut server = Server::accept_all().await;
    let mut config = server.config();
    // Any wait at all would outlast WAIT.
    config.backoff_initial = LONG;
    config.backoff_max = LONG;
    let mut gateway = server.gateway(config);

    let mut conn = server.conn().await;
    conn.hello().await;
    assert_eq!(next(&mut gateway).await, Some(GatewayEvent::Connected));
    conn.send(json!({"type": "goodbye"})).await;

    assert_eq!(retry_in(&mut gateway).await, Duration::ZERO);
    let mut conn = server.conn().await;
    conn.hello().await;
    assert_eq!(next(&mut gateway).await, Some(GatewayEvent::Connected));
}

#[tokio::test]
async fn auth_failure_stops_reconnecting() {
    let mut server = Server::accept_all().await;
    let mut gateway = server.gateway(server.config());

    // An error frame without an auth code reconnects.
    let mut conn = server.conn().await;
    conn.send(json!({"type": "error", "error": {"code": 1, "msg": "Socket URL has expired"}}))
        .await;
    assert_jittered(retry_in(&mut gateway).await, 10);

    // An auth error before hello stops the gateway.
    let mut conn = server.conn().await;
    conn.send(json!({"type": "error", "error": {"code": 4, "msg": "invalid_auth"}}))
        .await;
    assert_eq!(next(&mut gateway).await, Some(GatewayEvent::AuthFailed));
    assert_eq!(next(&mut gateway).await, None);
    assert_eq!(server.accepted.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn handshake_401_is_auth_failure() {
    for status in [401, 403] {
        let server = Server::start(move |_| Some(status)).await;
        let mut gateway = server.gateway(server.config());
        assert_eq!(next(&mut gateway).await, Some(GatewayEvent::AuthFailed));
        assert_eq!(next(&mut gateway).await, None);
        assert_eq!(server.accepted.load(Ordering::SeqCst), 1, "status {status}");
    }
}

#[tokio::test]
async fn parses_message_events_and_subtypes() {
    let mut server = Server::accept_all().await;
    let mut gateway = server.gateway(server.config());
    let mut conn = server.conn().await;
    conn.hello().await;
    assert_eq!(next(&mut gateway).await, Some(GatewayEvent::Connected));

    conn.send(
        json!({"type": "message", "channel": "C1", "user": "U1", "text": "hi",
        "ts": "1700000000.000100", "team": "T123"}),
    )
    .await;
    let Event::Message { channel, message } = next_event(&mut gateway).await else {
        panic!("plain message")
    };
    assert_eq!(channel, "C1");
    assert_eq!(message.ts, "1700000000.000100");
    assert_eq!(message.user.as_deref(), Some("U1"));
    assert_eq!(message.text, "hi");
    assert_eq!(message.subtype, None);

    conn.send(
        json!({"type": "message", "channel": "C1", "user": "U2", "text": "reply",
        "ts": "1700000000.000200", "thread_ts": "1700000000.000100"}),
    )
    .await;
    let Event::Message { message, .. } = next_event(&mut gateway).await else {
        panic!("thread reply")
    };
    assert_eq!(message.thread_ts.as_deref(), Some("1700000000.000100"));

    conn.send(
        json!({"type": "message", "subtype": "thread_broadcast", "channel": "C1",
        "user": "U2", "text": "also here", "ts": "1700000000.000300",
        "thread_ts": "1700000000.000100", "root": {"ts": "1700000000.000100"}}),
    )
    .await;
    let Event::Message { message, .. } = next_event(&mut gateway).await else {
        panic!("broadcast")
    };
    assert_eq!(message.subtype.as_deref(), Some("thread_broadcast"));
    assert_eq!(message.thread_ts.as_deref(), Some("1700000000.000100"));

    conn.send(
        json!({"type": "message", "subtype": "message_changed", "hidden": true,
        "channel": "C1", "ts": "1700000000.000400",
        "message": {"type": "message", "user": "U1", "text": "hi edited",
            "ts": "1700000000.000100", "edited": {"user": "U1", "ts": "1700000000.000400"}},
        "previous_message": {"type": "message", "user": "U1", "text": "hi",
            "ts": "1700000000.000100"}}),
    )
    .await;
    let Event::MessageChanged { channel, message } = next_event(&mut gateway).await else {
        panic!("message_changed")
    };
    assert_eq!(channel, "C1");
    assert_eq!(message.ts, "1700000000.000100");
    assert_eq!(message.text, "hi edited");
    assert!(message.edited);

    conn.send(
        json!({"type": "message", "subtype": "message_replied", "hidden": true,
        "channel": "C1", "ts": "1700000000.000500",
        "message": {"type": "message", "user": "U1", "text": "hi",
            "ts": "1700000000.000100", "thread_ts": "1700000000.000100",
            "reply_count": 2, "latest_reply": "1700000000.000300"}}),
    )
    .await;
    let Event::MessageChanged { message, .. } = next_event(&mut gateway).await else {
        panic!("message_replied")
    };
    assert_eq!(message.reply_count, 2);
    assert_eq!(message.latest_reply.as_deref(), Some("1700000000.000300"));

    conn.send(
        json!({"type": "message", "subtype": "message_deleted", "hidden": true,
        "channel": "C1", "ts": "1700000000.000600", "deleted_ts": "1700000000.000200"}),
    )
    .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::MessageDeleted {
            channel: "C1".into(),
            ts: "1700000000.000200".into()
        }
    );
}

#[tokio::test]
async fn parses_reaction_marked_joined_left_events() {
    let mut server = Server::accept_all().await;
    let mut gateway = server.gateway(server.config());
    let mut conn = server.conn().await;
    conn.hello().await;
    assert_eq!(next(&mut gateway).await, Some(GatewayEvent::Connected));

    conn.send(
        json!({"type": "reaction_added", "user": "U1", "reaction": "+1",
        "item_user": "U2", "item": {"type": "message", "channel": "C1", "ts": "1.000100"},
        "event_ts": "1.000200"}),
    )
    .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::ReactionAdded {
            channel: "C1".into(),
            ts: "1.000100".into(),
            name: "+1".into(),
            user: "U1".into()
        }
    );
    conn.send(
        json!({"type": "reaction_removed", "user": "U1", "reaction": "wave::skin-tone-2",
        "item": {"type": "message", "channel": "D1", "ts": "1.000100"}}),
    )
    .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::ReactionRemoved {
            channel: "D1".into(),
            ts: "1.000100".into(),
            name: "wave::skin-tone-2".into(),
            user: "U1".into()
        }
    );

    conn.send(
        json!({"type": "channel_marked", "channel": "C1", "ts": "1.000300",
        "unread_count": 4, "unread_count_display": 3, "mention_count": 1,
        "mention_count_display": 1, "event_ts": "1.000400"}),
    )
    .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::Marked {
            channel: "C1".into(),
            ts: "1.000300".into(),
            unread_count: Some(3),
            mention_count: Some(1)
        }
    );
    conn.send(
        json!({"type": "im_marked", "channel": "D1", "ts": "1.000300",
        "mention_count_display": 2}),
    )
    .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::Marked {
            channel: "D1".into(),
            ts: "1.000300".into(),
            unread_count: None,
            mention_count: Some(2)
        }
    );
    for kind in ["group_marked", "mpim_marked"] {
        conn.send(json!({"type": kind, "channel": "G1", "ts": "1.000300"}))
            .await;
        assert!(matches!(
            next_event(&mut gateway).await,
            Event::Marked { channel, unread_count: None, mention_count: None, .. } if channel == "G1"
        ));
    }

    conn.send(
        json!({"type": "channel_joined", "channel": {"id": "C9", "name": "new-channel",
        "is_channel": true, "is_private": false, "is_member": true, "created": 1}}),
    )
    .await;
    let Event::Joined { conversation } = next_event(&mut gateway).await else {
        panic!("channel_joined")
    };
    assert_eq!(conversation.id, "C9");
    assert_eq!(conversation.name, "new-channel");
    assert_eq!(conversation.kind, ConversationKind::Channel);
    assert!(!conversation.is_private);

    conn.send(json!({"type": "group_joined", "channel": {"id": "G9",
        "name": "mpdm-a--b--c-1", "is_group": true, "is_mpim": true,
        "members": ["U1", "U2", "U3"]}}))
        .await;
    let Event::Joined { conversation } = next_event(&mut gateway).await else {
        panic!("group_joined")
    };
    assert_eq!(conversation.kind, ConversationKind::Mpim);
    assert_eq!(conversation.members, ["U1", "U2", "U3"]);

    conn.send(json!({"type": "channel_left", "channel": "C9"}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::Left {
            channel: "C9".into()
        }
    );
    conn.send(json!({"type": "group_left", "channel": "G9"}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::Left {
            channel: "G9".into()
        }
    );
}

#[tokio::test]
async fn unknown_event_is_ignored() {
    let mut server = Server::accept_all().await;
    let mut gateway = server.gateway(server.config());
    let mut conn = server.conn().await;
    conn.hello().await;
    assert_eq!(next(&mut gateway).await, Some(GatewayEvent::Connected));

    conn.send(json!({"type": "dnd_updated_user", "user": "U1"}))
        .await;
    // Malformed frames are skipped: not JSON, binary, no type, a message without its channel
    // or ts. A reaction on a file is another unknown event.
    conn.ws.send(Frame::text("not json {")).await.unwrap();
    conn.ws.send(Frame::binary(vec![1, 2, 3])).await.unwrap();
    conn.send(json!({"no": "type"})).await;
    conn.send(json!({"type": "message", "text": "no channel", "ts": "1.000100"}))
        .await;
    conn.send(json!({"type": "message", "channel": "C1", "text": "no ts"}))
        .await;
    conn.send(
        json!({"type": "reaction_added", "user": "U1", "reaction": "+1",
        "item": {"type": "file", "file": "F1"}}),
    )
    .await;
    conn.send(
        json!({"type": "message", "channel": "C1", "user": "U1", "text": "still here",
        "ts": "1.000200"}),
    )
    .await;

    assert_eq!(next_event(&mut gateway).await, Event::Unknown);
    assert_eq!(next_event(&mut gateway).await, Event::Unknown);
    let Event::Message { message, .. } = next_event(&mut gateway).await else {
        panic!("the connection survives malformed frames")
    };
    assert_eq!(message.text, "still here");
    assert_eq!(server.accepted.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn gateway_debug_and_errors_never_contain_token_or_cookie() {
    // Every handshake fails, then the port is unreachable: the event stream stays clean.
    let server = Server::start(|n| Some(if n == 0 { 500 } else { 401 })).await;
    let config = server.config();
    let config_debug = format!("{config:?}");
    let mut gateway = server.gateway(config);
    let mut shown = vec![config_debug, format!("{gateway:?}")];
    while let Some(event) = next(&mut gateway).await {
        shown.push(format!("{event:?}"));
    }
    let closed = {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        listener.local_addr().unwrap()
    };
    let mut config = server.config();
    config.base = Url::parse(&format!("ws://{closed}/")).unwrap();
    let mut gateway = server.gateway(config);
    shown.push(format!("{:?}", next(&mut gateway).await));
    shown.push(format!("{gateway:?}"));
    gateway.shutdown();

    assert!(shown.len() >= 6, "{shown:?}");
    for text in shown {
        assert!(!text.contains("SECRET"), "secret in {text}");
        assert!(!text.contains("xoxc"), "token in {text}");
    }
}

#[tokio::test]
async fn plain_ws_refused_except_loopback() {
    for base in [
        "ws://example.com/",
        "ws://localhost.example.com/",
        "ws://127.0.0.1.example.com/",
        "http://127.0.0.1/",
        "https://wss-primary.slack.com/",
    ] {
        let mut config = GatewayConfig::new("T123");
        config.base = Url::parse(base).unwrap();
        let refused = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            connect(Session::new(TOKEN, COOKIE), config, AGENT)
        }));
        let message = refused.expect_err(base);
        let text = message
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| message.downcast_ref::<String>().cloned())
            .unwrap_or_default();
        assert!(!text.contains("SECRET"), "{text}");
    }

    let mut server = Server::accept_all().await;
    let mut gateway = server.gateway(server.config());
    server.conn().await.hello().await;
    assert_eq!(next(&mut gateway).await, Some(GatewayEvent::Connected));
}

#[test]
fn tls_connector_builds_with_ring() {
    let config = slack_api::gateway_tls_config();
    #[allow(deprecated)] // rustls deprecates ring for lacking post-quantum key exchange.
    let ring = rustls::crypto::ring::default_provider();
    let suites = |p: &rustls::crypto::CryptoProvider| {
        p.cipher_suites
            .iter()
            .map(|s| s.suite())
            .collect::<Vec<_>>()
    };
    assert_eq!(suites(config.crypto_provider()), suites(&ring));
    let groups = |p: &rustls::crypto::CryptoProvider| {
        p.kx_groups.iter().map(|g| g.name()).collect::<Vec<_>>()
    };
    assert_eq!(groups(config.crypto_provider()), groups(&ring));
}

/// A gateway with one connection that said hello.
async fn connected() -> (Server, Gateway, Conn) {
    let mut server = Server::accept_all().await;
    let mut gateway = server.gateway(server.config());
    let mut conn = server.conn().await;
    conn.hello().await;
    assert_eq!(next(&mut gateway).await, Some(GatewayEvent::Connected));
    (server, gateway, conn)
}

#[tokio::test]
async fn presence_change_single_and_batched_forms() {
    let (_server, mut gateway, mut conn) = connected().await;

    conn.send(json!({"type": "presence_change", "user": "U1", "presence": "away"}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::PresenceChange {
            users: vec!["U1".into()],
            presence: Presence::Away
        }
    );
    conn.send(json!({"type": "presence_change", "users": ["U1", "U2"], "presence": "active"}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::PresenceChange {
            users: vec!["U1".into(), "U2".into()],
            presence: Presence::Active
        }
    );
    // Dropped: an unknown presence value, no users at all.
    conn.send(json!({"type": "presence_change", "user": "U1", "presence": "busy"}))
        .await;
    conn.send(json!({"type": "presence_change", "presence": "away"}))
        .await;
    conn.send(json!({"type": "presence_change", "users": [], "presence": "away"}))
        .await;
    conn.send(json!({"type": "presence_change", "users": ["U3"], "presence": "away"}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::PresenceChange {
            users: vec!["U3".into()],
            presence: Presence::Away
        }
    );
}

#[tokio::test]
async fn manual_presence_change_parsed() {
    let (_server, mut gateway, mut conn) = connected().await;
    conn.send(json!({"type": "manual_presence_change", "presence": "away"}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::ManualPresenceChange {
            presence: Presence::Away
        }
    );
    conn.send(json!({"type": "manual_presence_change", "presence": "active"}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::ManualPresenceChange {
            presence: Presence::Active
        }
    );
}

#[tokio::test]
async fn user_typing_parsed_with_optional_thread() {
    let (_server, mut gateway, mut conn) = connected().await;
    conn.send(json!({"type": "user_typing", "channel": "C1", "user": "U1", "id": 7}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::UserTyping {
            channel: "C1".into(),
            user: "U1".into(),
            thread_ts: None
        }
    );
    conn.send(json!({"type": "user_typing", "channel": "C1", "user": "U2",
        "thread_ts": "1.000100"}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::UserTyping {
            channel: "C1".into(),
            user: "U2".into(),
            thread_ts: Some("1.000100".into())
        }
    );
}

#[tokio::test]
async fn im_created_mpim_joined_im_close_parsed() {
    let (_server, mut gateway, mut conn) = connected().await;
    conn.send(json!({"type": "im_created", "user": "U1",
        "channel": {"id": "D1", "is_im": true, "user": "U1"}}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::ImCreated {
            channel: "D1".into(),
            user: Some("U1".into())
        }
    );
    // The peer from the channel object, and a plain channel id.
    conn.send(json!({"type": "im_created", "channel": {"id": "D2", "user": "U2"}}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::ImCreated {
            channel: "D2".into(),
            user: Some("U2".into())
        }
    );
    conn.send(json!({"type": "im_created", "channel": "D3"}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::ImCreated {
            channel: "D3".into(),
            user: None
        }
    );
    conn.send(
        json!({"type": "mpim_joined", "channel": {"id": "G1", "is_mpim": true,
        "members": ["U1", "U2", "U3"]}}),
    )
    .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::MpimJoined {
            channel: "G1".into()
        }
    );
    conn.send(json!({"type": "im_close", "user": "U1", "channel": "D1"}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::ImClose {
            channel: "D1".into()
        }
    );
}

#[tokio::test]
async fn im_open_and_mpim_close_parsed() {
    let (_server, mut gateway, mut conn) = connected().await;
    // As Slack documents im_open.
    conn.send(json!({"type": "im_open", "user": "U024BE7LH", "channel": "D024BE91L"}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::ImOpen {
            channel: "D024BE91L".into(),
            user: Some("U024BE7LH".into())
        }
    );
    conn.send(json!({"type": "im_open", "channel": {"id": "D2"}}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::ImOpen {
            channel: "D2".into(),
            user: None
        }
    );
    // Without a channel it is dropped.
    conn.send(json!({"type": "mpim_close", "user": "U1"})).await;
    conn.send(json!({"type": "mpim_close", "user": "U1", "channel": "G1"}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::MpimClose {
            channel: "G1".into()
        }
    );
}

#[tokio::test]
async fn user_change_parsed() {
    let (_server, mut gateway, mut conn) = connected().await;
    // Hand-written from the documented RTM shape: the same user object as `users.info`.
    conn.send(json!({"type": "user_change", "user": {
        "id": "U1", "team_id": "T1", "name": "alice", "deleted": false,
        "real_name": "Alice New", "is_bot": false, "updated": 1700000001,
        "profile": {"real_name": "Alice New", "display_name": "ali",
            "image_48": "https://avatars.example/U1_48.png",
            "image_72": "https://avatars.example/U1_72.png"}
    }}))
    .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::UserChange(User {
            id: "U1".into(),
            name: "alice".into(),
            real_name: Some("Alice New".into()),
            display_name: Some("ali".into()),
            is_bot: false,
            deleted: false,
            avatar_url: Some("https://avatars.example/U1_72.png".into()),
            ..Default::default()
        })
    );
    // Without a user, its id or its handle the frame is dropped: a partial user would blank
    // the cached names.
    conn.send(json!({"type": "user_change"})).await;
    conn.send(json!({"type": "user_change", "user": {"name": "x"}}))
        .await;
    conn.send(json!({"type": "user_change", "user": {"id": "U2"}}))
        .await;
    conn.send(json!({"type": "user_change", "user": {"id": "U2", "name": ""}}))
        .await;
    conn.send(json!({"type": "user_change", "user": {"id": "U3", "name": "carol"}}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::UserChange(User {
            id: "U3".into(),
            name: "carol".into(),
            real_name: None,
            display_name: None,
            is_bot: false,
            deleted: false,
            avatar_url: None,
            ..Default::default()
        })
    );
}

#[tokio::test]
async fn pref_change_parsed() {
    let (_server, mut gateway, mut conn) = connected().await;
    conn.send(json!({"type": "pref_change", "name": "muted_channels", "value": "C1,C2"}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::PrefChange {
            name: "muted_channels".into(),
            value: json!("C1,C2")
        }
    );
    // A pref without a value reads as null; one without a name is dropped.
    conn.send(json!({"type": "pref_change", "value": true}))
        .await;
    conn.send(json!({"type": "pref_change", "name": "dnd_enabled"}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::PrefChange {
            name: "dnd_enabled".into(),
            value: Value::Null
        }
    );
}

#[tokio::test]
async fn sender_writes_presence_sub_and_typing_frames() {
    let (_server, gateway, mut conn) = connected().await;
    let sender = gateway.sender();

    assert!(sender.send(OutFrame::PresenceSub {
        ids: vec!["U1".into(), "U2".into()]
    }));
    assert_eq!(
        conn.recv().await,
        Some(json!({"type": "presence_sub", "ids": ["U1", "U2"], "id": 1}))
    );
    assert!(sender.clone().send(OutFrame::PresenceQuery {
        ids: vec!["U3".into()]
    }));
    assert_eq!(
        conn.recv().await,
        Some(json!({"type": "presence_query", "ids": ["U3"], "id": 2}))
    );
    assert!(sender.send(OutFrame::Typing {
        channel: "C1".into(),
        thread_ts: None
    }));
    assert_eq!(
        conn.recv().await,
        Some(json!({"type": "typing", "channel": "C1", "id": 3}))
    );
    assert!(sender.send(OutFrame::Typing {
        channel: "C1".into(),
        thread_ts: Some("1.000100".into())
    }));
    assert_eq!(
        conn.recv().await,
        Some(json!({"type": "typing", "channel": "C1", "thread_ts": "1.000100", "id": 4}))
    );
}

#[tokio::test]
async fn frames_queued_while_disconnected_are_dropped() {
    let mut server = Server::accept_all().await;
    let mut config = server.config();
    config.backoff_initial = Duration::from_millis(300);
    config.backoff_max = Duration::from_millis(300);
    let mut gateway = server.gateway(config);
    let sender = gateway.sender();
    let mut conn = server.conn().await;
    conn.hello().await;
    assert_eq!(next(&mut gateway).await, Some(GatewayEvent::Connected));
    drop(conn);
    retry_in(&mut gateway).await;

    // Queued during the backoff wait: stale by the time the next connection is up.
    assert!(sender.send(OutFrame::Typing {
        channel: "C1".into(),
        thread_ts: None
    }));
    let mut conn = server.conn().await;
    conn.hello().await;
    assert_eq!(next(&mut gateway).await, Some(GatewayEvent::Connected));
    assert!(sender.send(OutFrame::PresenceSub {
        ids: vec!["U1".into()]
    }));
    // The id counter starts again on each connection.
    assert_eq!(
        conn.recv().await,
        Some(json!({"type": "presence_sub", "ids": ["U1"], "id": 1}))
    );
}

#[tokio::test]
async fn frames_before_hello_are_dropped() {
    let mut server = Server::accept_all().await;
    let mut gateway = server.gateway(server.config());
    let sender = gateway.sender();
    let mut conn = server.conn().await;
    // Let the client reach its read loop, so the frame is queued on a live socket.
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(sender.send(OutFrame::Typing {
        channel: "C1".into(),
        thread_ts: None
    }));
    tokio::time::sleep(Duration::from_millis(100)).await;
    conn.hello().await;
    assert_eq!(next(&mut gateway).await, Some(GatewayEvent::Connected));
    assert!(sender.send(OutFrame::PresenceSub {
        ids: vec!["U1".into()]
    }));
    // The first frame the server sees is the one sent after hello.
    assert_eq!(
        conn.recv().await,
        Some(json!({"type": "presence_sub", "ids": ["U1"], "id": 1}))
    );
}

#[tokio::test]
async fn sender_after_shutdown_returns_false() {
    let (_server, gateway, _conn) = connected().await;
    let sender = gateway.sender();
    gateway.shutdown();
    assert!(!sender.send(OutFrame::PresenceSub {
        ids: vec!["U1".into()]
    }));

    // Also once the gateway stopped on an auth failure.
    let server = Server::start(|_| Some(401)).await;
    let mut gateway = server.gateway(server.config());
    let sender = gateway.sender();
    assert_eq!(next(&mut gateway).await, Some(GatewayEvent::AuthFailed));
    assert_eq!(next(&mut gateway).await, None);
    assert!(!sender.send(OutFrame::Typing {
        channel: "C1".into(),
        thread_ts: None
    }));
}

#[tokio::test]
async fn section_upserted_parses() {
    let (_server, mut gateway, mut conn) = connected().await;
    // Hand-written from docs/reference/slack-web-api.md, with an unknown field.
    conn.send(
        json!({"type": "channel_section_upserted", "channel_section_id": "L0PROJECTS",
        "name": "Work", "emoji": "rocket", "channel_section_type": "standard",
        "next_channel_section_id": "L0CHANNELS", "last_update": 1700000300,
        "is_redacted": false, "future_field": [1]}),
    )
    .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::SectionUpserted {
            id: "L0PROJECTS".into(),
            name: Some("Work".into()),
            emoji: Some("rocket".into()),
            kind: Some(SectionKind::Standard),
            next_id: Some("L0CHANNELS".into()),
            last_update: Some(1_700_000_300),
        }
    );
    // Without an id the frame is dropped; missing fields read as unknown, an unknown type is kept.
    conn.send(json!({"type": "channel_section_upserted", "name": "x"}))
        .await;
    conn.send(
        json!({"type": "channel_section_upserted", "channel_section_id": "L0NEW",
        "channel_section_type": "agents", "next_channel_section_id": null}),
    )
    .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::SectionUpserted {
            id: "L0NEW".into(),
            name: None,
            emoji: None,
            kind: Some(SectionKind::Other("agents".into())),
            next_id: None,
            last_update: None,
        }
    );
}

#[tokio::test]
async fn section_channels_upserted_parses() {
    let (_server, mut gateway, mut conn) = connected().await;
    conn.send(json!({"type": "channel_sections_channels_upserted",
        "channel_section_id": "L0STARS", "channel_ids": ["C1", "D2"], "last_update": 1}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::SectionChannelsUpserted {
            section: "L0STARS".into(),
            channels: vec!["C1".into(), "D2".into()],
        }
    );
    conn.send(json!({"type": "channel_sections_channels_removed",
        "channel_section_id": "L0STARS", "channel_ids": ["C1"], "extra": true}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::SectionChannelsRemoved {
            section: "L0STARS".into(),
            channels: vec!["C1".into()],
        }
    );
    // Without a section id the frame is dropped; missing ids read as none.
    conn.send(json!({"type": "channel_sections_channels_removed", "channel_ids": ["C1"]}))
        .await;
    conn.send(json!({"type": "channel_sections_channels_upserted", "channel_section_id": "L1"}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::SectionChannelsUpserted {
            section: "L1".into(),
            channels: vec![],
        }
    );
}

#[tokio::test]
async fn section_deleted_parses() {
    let (_server, mut gateway, mut conn) = connected().await;
    conn.send(json!({"type": "channel_section_deleted", "last_update": 5}))
        .await;
    conn.send(
        json!({"type": "channel_section_deleted", "channel_section_id": "L0OLD",
        "last_update": 1700000400}),
    )
    .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::SectionDeleted { id: "L0OLD".into() }
    );
}

#[tokio::test]
async fn saved_added_parses() {
    let (_server, mut gateway, mut conn) = connected().await;
    // Fields at the top level, then inside `item`; a zero due date is none.
    conn.send(json!({"type": "saved_added", "item_id": "C1", "ts": "1.2", "date_due": 0}))
        .await;
    conn.send(
        json!({"type": "saved_updated", "item": {"item_id": "C1", "ts": "1.2",
        "date_due": 1800000000, "date_completed": 1700000000}}),
    )
    .await;
    conn.send(json!({"type": "saved_added"})).await;
    let saved = |channel: Option<&str>, due, done| SavedRef {
        channel: channel.map(Into::into),
        ts: channel.map(|_| "1.2".into()),
        date_due: due,
        date_completed: done,
    };
    assert_eq!(
        next_event(&mut gateway).await,
        Event::SavedAdded(saved(Some("C1"), None, None))
    );
    assert_eq!(
        next_event(&mut gateway).await,
        Event::SavedUpdated(saved(Some("C1"), Some(1800000000), Some(1700000000)))
    );
    // A bare event still arrives, so the client can refetch.
    assert_eq!(
        next_event(&mut gateway).await,
        Event::SavedAdded(saved(None, None, None))
    );
}

#[tokio::test]
async fn saved_deleted_parses() {
    let (_server, mut gateway, mut conn) = connected().await;
    conn.send(
        json!({"type": "saved_deleted", "item_id": "D1", "item_type": "message",
        "ts": "3.4"}),
    )
    .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::SavedDeleted(SavedRef {
            channel: Some("D1".into()),
            ts: Some("3.4".into()),
            date_due: None,
            date_completed: None,
        })
    );
}

#[tokio::test]
async fn thread_marked_parses() {
    let (_server, mut gateway, mut conn) = connected().await;
    conn.send(
        json!({"type": "thread_marked", "subscription": {"type": "thread",
        "channel": "C1", "thread_ts": "1.000100", "active": true,
        "last_read": "3.000300", "date_create": 1700000000}}),
    )
    .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::ThreadMarked {
            channel: "C1".into(),
            thread_ts: "1.000100".into(),
            last_read: Some("3.000300".into()),
        }
    );
    // Without a subscription or its thread the frame is dropped.
    conn.send(json!({"type": "thread_marked"})).await;
    conn.send(json!({"type": "thread_marked", "subscription": {"channel": "C1"}}))
        .await;
    conn.send(
        json!({"type": "thread_marked", "subscription": {"channel": "C2",
        "thread_ts": "2.000200"}}),
    )
    .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::ThreadMarked {
            channel: "C2".into(),
            thread_ts: "2.000200".into(),
            last_read: None,
        }
    );
}

#[tokio::test]
async fn gateway_parses_pin_bookmark_and_user_change_events() {
    let (_server, mut gateway, mut conn) = connected().await;
    // Pins: the channel is `channel_id`; the message ts is inside `item.message`.
    conn.send(
        json!({"type": "pin_added", "user": "U1", "channel_id": "C1",
        "item": {"type": "message", "channel": "C1", "created": 1700000000, "created_by": "U2",
                 "message": {"type": "message", "ts": "1700000000.000100", "text": "x"}},
        "event_ts": "1700000001.000100"}),
    )
    .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::PinAdded {
            channel: "C1".into(),
            ts: Some("1700000000.000100".into()),
            created_by: Some("U2".into()),
        }
    );
    conn.send(
        json!({"type": "pin_removed", "user": "U1", "channel_id": "C1", "has_pins": false,
        "item": {"type": "message", "message": {"ts": "1700000000.000100"}}}),
    )
    .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::PinRemoved {
            channel: "C1".into(),
            ts: Some("1700000000.000100".into()),
            has_pins: Some(false),
        }
    );
    // A pin on a file has no message ts; the channel alone still counts.
    conn.send(json!({"type": "pin_added", "channel_id": "C1", "item": {"type": "file"}}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::PinAdded {
            channel: "C1".into(),
            ts: None,
            created_by: None
        }
    );
    // Without a channel the frame is dropped.
    conn.send(json!({"type": "pin_added", "item": {"type": "message"}}))
        .await;

    // Bookmarks: the channel id wherever the event keeps it; core refetches.
    conn.send(json!({"type": "bookmark_added", "channel_id": "C1", "bookmark": {"id": "Bk1"}}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::BookmarkAdded {
            channel: "C1".into()
        }
    );
    conn.send(json!({"type": "bookmark_updated", "bookmark": {"id": "Bk1", "channel_id": "C2"}}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::BookmarkUpdated {
            channel: "C2".into()
        }
    );
    conn.send(json!({"type": "bookmark_removed", "channel": "C3", "bookmark_id": "Bk1"}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::BookmarkRemoved {
            channel: "C3".into()
        }
    );

    // Status and profile changes carry a user; a status-only payload has no handle.
    conn.send(json!({"type": "user_status_changed", "user": {"id": "U1",
        "profile": {"status_text": "Lunch", "status_emoji": ":taco:", "status_expiration": 0}}}))
        .await;
    let Event::UserStatusChanged(user) = next_event(&mut gateway).await else {
        panic!("user_status_changed")
    };
    assert_eq!(user.id, "U1");
    assert_eq!(user.name, "");
    assert_eq!(user.status_text.as_deref(), Some("Lunch"));
    assert_eq!(user.status_emoji.as_deref(), Some(":taco:"));
    assert_eq!(user.status_expiration, Some(0));
    conn.send(
        json!({"type": "user_profile_changed", "user": {"id": "U1", "name": "alice",
        "profile": {"title": "CTO"}}}),
    )
    .await;
    let Event::UserProfileChanged(user) = next_event(&mut gateway).await else {
        panic!("user_profile_changed")
    };
    assert_eq!(user.title.as_deref(), Some("CTO"));
    // No user id: dropped. The next frame proves nothing was queued before it.
    conn.send(json!({"type": "user_status_changed", "user": {"name": "x"}}))
        .await;
    conn.send(json!({"type": "user_change", "user": {"id": "U9", "name": "zed"}}))
        .await;
    assert!(matches!(next_event(&mut gateway).await, Event::UserChange(u) if u.id == "U9"));
}

#[tokio::test]
async fn file_shared_and_file_change_parsed() {
    let (_server, mut gateway, mut conn) = connected().await;
    conn.send(
        json!({"type": "file_shared", "channel_id": "C1", "file_id": "F1",
        "user_id": "U1", "file": {"id": "F1"}, "event_ts": "1700000000.000100"}),
    )
    .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::FileShared {
            file_id: "F1".into(),
            channel: Some("C1".into())
        }
    );
    // Only the nested id.
    conn.send(json!({"type": "file_change", "file": {"id": "F2"}}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::FileChange {
            file_id: "F2".into()
        }
    );
}

#[tokio::test]
async fn gateway_parses_dnd_rename_archive_member_events() {
    let (_server, mut gateway, mut conn) = connected().await;
    conn.send(json!({"type": "dnd_updated", "user": "U1", "dnd_status": {
        "dnd_enabled": true, "next_dnd_start_ts": 100, "next_dnd_end_ts": 200,
        "snooze_enabled": true, "snooze_endtime": 150}}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::DndUpdated(slack_api::DndInfo {
            dnd_enabled: true,
            next_start: Some(100),
            next_end: Some(200),
            snooze_enabled: true,
            snooze_end: Some(150),
            snooze_indefinite: false,
        })
    );
    for kind in ["channel_rename", "group_rename"] {
        conn.send(json!({"type": kind, "channel": {"id": "C1", "name": "new", "created": 1}}))
            .await;
        assert_eq!(
            next_event(&mut gateway).await,
            Event::ChannelRenamed {
                channel: "C1".into(),
                name: "new".into()
            }
        );
    }
    for (kind, archived) in [
        ("channel_archive", true),
        ("group_archive", true),
        ("channel_unarchive", false),
        ("group_unarchive", false),
    ] {
        conn.send(json!({"type": kind, "channel": "C1", "user": "U2"}))
            .await;
        assert_eq!(
            next_event(&mut gateway).await,
            Event::ChannelArchived {
                channel: "C1".into(),
                archived
            }
        );
    }
    conn.send(
        json!({"type": "member_joined_channel", "user": "U3", "channel": "C1",
        "channel_type": "C", "inviter": "U2"}),
    )
    .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::MemberJoined {
            channel: "C1".into(),
            user: "U3".into()
        }
    );
    conn.send(json!({"type": "member_left_channel", "user": "U3", "channel": "C1"}))
        .await;
    assert_eq!(
        next_event(&mut gateway).await,
        Event::MemberLeft {
            channel: "C1".into(),
            user: "U3".into()
        }
    );
}

#[tokio::test]
async fn gateway_parses_subteam_events() {
    let (_server, mut gateway, mut conn) = connected().await;
    for kind in [
        "subteam_created",
        "subteam_updated",
        "subteam_deleted",
        "subteam_members_changed",
        "subteam_self_added",
        "subteam_self_removed",
    ] {
        conn.send(json!({"type": kind, "subteam": {"id": "S1"}}))
            .await;
        assert_eq!(next_event(&mut gateway).await, Event::SubteamChanged);
    }
}

#[tokio::test]
async fn gateway_keeps_topic_subtype() {
    let (_server, mut gateway, mut conn) = connected().await;
    for (subtype, text) in [
        ("channel_topic", "set the channel topic: Ship it"),
        ("channel_purpose", "set the channel purpose: Why"),
        ("channel_name", "renamed the channel from \"a\" to \"b\""),
    ] {
        conn.send(
            json!({"type": "message", "subtype": subtype, "channel": "C1",
            "user": "U2", "text": text, "topic": "Ship it", "ts": "1700000000.000100"}),
        )
        .await;
        match next_event(&mut gateway).await {
            Event::Message { channel, message } => {
                assert_eq!(channel, "C1");
                assert_eq!(message.subtype.as_deref(), Some(subtype));
                assert_eq!(message.text, text);
            }
            other => panic!("{other:?}"),
        }
    }
    // An ephemeral keeps its flag.
    conn.send(
        json!({"type": "message", "channel": "C1", "user": "USLACKBOT",
        "text": "Only you", "is_ephemeral": true, "ts": "1700000001.000100"}),
    )
    .await;
    match next_event(&mut gateway).await {
        Event::Message { message, .. } => assert!(message.is_ephemeral),
        other => panic!("{other:?}"),
    }
}
