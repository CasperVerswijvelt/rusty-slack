//! Shared helpers for the suite.

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use slack_api::{Event, Gateway, GatewayConfig, GatewayEvent, Session, connect};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message as Frame;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::http::{HeaderMap, StatusCode};
use url::Url;

pub(crate) const TOKEN: &str = "xoxc-1234-SECRET/TOKEN+x";

pub(crate) const COOKIE: &str = "xoxd-SECRET%2FCOOKIE";

pub(crate) const AGENT: &str = "TestAgent/1.0";

/// Upper bound for anything the test waits on. Never reached when the code is right.
pub(crate) const WAIT: Duration = Duration::from_secs(5);

pub(crate) const LONG: Duration = Duration::from_secs(60);

/// The `Retry-After` of a 429 handshake.
pub(crate) const ASKED: Duration = Duration::from_secs(300);

pub(crate) struct Server {
    pub(crate) addr: SocketAddr,
    pub(crate) conns: mpsc::UnboundedReceiver<Conn>,
    pub(crate) accepted: Arc<AtomicUsize>,
}

pub(crate) struct Conn {
    pub(crate) ws: WebSocketStream<TcpStream>,
    pub(crate) uri: String,
    pub(crate) headers: HeaderMap,
}

impl Server {
    /// `reject(n)` answers the n-th handshake (from 0) with that HTTP status instead; a 429
    /// asks for a wait of [`ASKED`].
    pub(crate) async fn start(
        reject: impl Fn(usize) -> Option<u16> + Send + Sync + 'static,
    ) -> Self {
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
                                if code == 429 {
                                    let asked = ASKED.as_secs().into();
                                    err.headers_mut().insert("retry-after", asked);
                                }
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

    pub(crate) async fn accept_all() -> Self {
        Self::start(|_| None).await
    }

    pub(crate) async fn conn(&mut self) -> Conn {
        tokio::time::timeout(WAIT, self.conns.recv())
            .await
            .expect("a connection in time")
            .expect("server running")
    }

    pub(crate) fn config(&self) -> GatewayConfig {
        let mut config = GatewayConfig::new("T123");
        config.base = Url::parse(&format!("ws://{}/", self.addr)).unwrap();
        config.ping_every = LONG;
        config.backoff_initial = Duration::from_millis(10);
        config.backoff_max = Duration::from_millis(80);
        config.backoff_reset_after = LONG;
        config
    }

    pub(crate) fn gateway(&self, config: GatewayConfig) -> Gateway {
        connect(Session::new(TOKEN, COOKIE), config, AGENT)
    }
}

impl Conn {
    pub(crate) async fn send(&mut self, value: Value) {
        self.ws.send(Frame::text(value.to_string())).await.unwrap();
    }

    pub(crate) async fn hello(&mut self) {
        self.send(json!({"type": "hello"})).await;
    }

    /// The next text frame as JSON, `None` once the client is gone.
    pub(crate) async fn recv(&mut self) -> Option<Value> {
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

pub(crate) async fn next(gateway: &mut Gateway) -> Option<GatewayEvent> {
    tokio::time::timeout(WAIT, gateway.next())
        .await
        .expect("an event in time")
}

pub(crate) async fn next_event(gateway: &mut Gateway) -> Event {
    match next(gateway).await {
        Some(GatewayEvent::Event(event)) => event,
        other => panic!("expected an event, got {other:?}"),
    }
}

pub(crate) async fn retry_in(gateway: &mut Gateway) -> Duration {
    match next(gateway).await {
        Some(GatewayEvent::Disconnected { retry_in }) => retry_in,
        other => panic!("expected Disconnected, got {other:?}"),
    }
}

pub(crate) fn assert_jittered(delay: Duration, base_ms: u64) {
    let low = Duration::from_millis(base_ms * 8 / 10);
    let high = Duration::from_millis(base_ms * 12 / 10);
    assert!(
        (low..=high).contains(&delay),
        "{delay:?} not within 20% of {base_ms} ms"
    );
}

/// A gateway with one connection that said hello.
pub(crate) async fn connected() -> (Server, Gateway, Conn) {
    let mut server = Server::accept_all().await;
    let mut gateway = server.gateway(server.config());
    let mut conn = server.conn().await;
    conn.hello().await;
    assert_eq!(next(&mut gateway).await, Some(GatewayEvent::Connected));
    (server, gateway, conn)
}
