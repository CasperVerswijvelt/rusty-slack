//! Realtime events over the web client's gateway (`wss-primary.slack.com`),
//! the socket Slack's own web and desktop clients use with a session token.
//! Undocumented: event shapes come from the RTM docs and wee-slack.
//!
//! The token travels in the URL query and the `d` cookie in a header. The URL
//! and request never reach `Debug`, `Display` or an error: transport errors are
//! reduced to "auth failed" or "retry" before anything else sees them.

mod events;
mod wake;

use std::collections::hash_map::RandomState;
use std::fmt;
use std::hash::{BuildHasher, Hasher};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use futures_util::{SinkExt, StreamExt};
use secrecy::{ExposeSecret, SecretString};
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::{Instant, MissedTickBehavior};
use tokio_tungstenite::tungstenite::Message as Frame;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::header::{COOKIE, ORIGIN, USER_AGENT};
use tokio_tungstenite::tungstenite::http::{HeaderValue, Uri};
use url::Url;

use crate::client::{Session, is_loopback};
use crate::decode;
use crate::error::ends_session;
use crate::limits::MAX_PAUSE;
use crate::network::{Network, Socket, SocketError};
use wake::{Quiet, SLEPT, Wake};

#[cfg(test)]
pub(crate) use events::parse as parse_event;
pub use events::{EmojiChange, Event, Presence};
pub use wake::Wall;

const ORIGIN_VALUE: &str = "https://app.slack.com";
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(20);

/// Where and how the gateway connects. Holds no secrets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GatewayConfig {
    /// `wss://wss-primary.slack.com/`. `ws://` only to loopback (tests).
    pub base: Url,
    pub team_id: String,
    pub ping_every: Duration,
    pub backoff_initial: Duration,
    pub backoff_max: Duration,
    /// A connection up this long resets the backoff.
    pub backoff_reset_after: Duration,
    /// How often it looks whether the computer slept.
    pub wake_check: Duration,
    /// After a wake it connects within this time: several workspaces do not all at once.
    pub wake_spread: Duration,
}

impl GatewayConfig {
    /// Production defaults: ping every 10 s, backoff 1 s doubling to 60 s,
    /// reset after 30 s connected; a wake is noticed within 2 s.
    pub fn new(team_id: &str) -> Self {
        Self {
            base: Url::parse("wss://wss-primary.slack.com/").expect("valid gateway URL"),
            team_id: team_id.to_owned(),
            ping_every: Duration::from_secs(10),
            backoff_initial: Duration::from_secs(1),
            backoff_max: Duration::from_secs(60),
            backoff_reset_after: Duration::from_secs(30),
            wake_check: Duration::from_secs(2),
            wake_spread: Duration::from_secs(2),
        }
    }
}

/// What the gateway reports, in order.
// Each event is moved once through a channel; boxing would only add an allocation.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GatewayEvent {
    /// The server said `hello`. Refetch anything that may have been missed.
    Connected,
    /// The connection is gone or could not be made; the next attempt starts
    /// after `retry_in`.
    Disconnected {
        retry_in: Duration,
    },
    /// The computer slept: what was connected is not trusted any more. Always followed by
    /// `Disconnected`.
    Woke,
    /// Just before `Connected`, when nothing was heard for 30 s or more: how long, sleep
    /// included.
    Away {
        quiet: Duration,
    },
    /// The session was refused. The gateway has stopped; sign in again.
    AuthFailed,
    Event(Event),
}

/// A frame the client sends over the gateway. Each is written with the
/// connection's incrementing `id`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutFrame {
    /// Replaces the set of users whose `presence_change` events arrive.
    PresenceSub { ids: Vec<String> },
    /// Asks once for the presence of these users.
    PresenceQuery { ids: Vec<String> },
    /// The signed-in user is typing. `thread_ts` only when set.
    Typing {
        channel: String,
        thread_ts: Option<String>,
    },
}

impl OutFrame {
    fn to_json(&self, id: u64) -> Value {
        match self {
            Self::PresenceSub { ids } => json!({"type": "presence_sub", "ids": ids, "id": id}),
            Self::PresenceQuery { ids } => json!({"type": "presence_query", "ids": ids, "id": id}),
            Self::Typing { channel, thread_ts } => {
                let mut frame = json!({"type": "typing", "channel": channel, "id": id});
                if let Some(ts) = thread_ts {
                    frame["thread_ts"] = json!(ts);
                }
                frame
            }
        }
    }
}

/// Queues frames for the gateway's current connection. Frames queued while
/// disconnected are dropped when the next connection starts.
#[derive(Debug, Clone)]
pub struct GatewaySender {
    tx: mpsc::UnboundedSender<OutFrame>,
    alive: Arc<AtomicBool>,
}

impl GatewaySender {
    /// False once the gateway is gone (dropped, shut down or stopped on an auth failure).
    pub fn send(&self, frame: OutFrame) -> bool {
        self.alive.load(Ordering::Acquire) && self.tx.send(frame).is_ok()
    }

    /// A sender with no connection behind it: frames go to the returned receiver only (demo
    /// and tests). Sends fail once the receiver is dropped.
    pub fn recording() -> (GatewaySender, mpsc::UnboundedReceiver<OutFrame>) {
        let (tx, rx) = mpsc::unbounded_channel();
        let sender = GatewaySender {
            tx,
            alive: Arc::new(AtomicBool::new(true)),
        };
        (sender, rx)
    }
}

/// A running gateway. Dropping it stops the connection.
pub struct Gateway {
    events: mpsc::UnboundedReceiver<GatewayEvent>,
    task: JoinHandle<()>,
    sender: GatewaySender,
}

impl fmt::Debug for Gateway {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Gateway").finish_non_exhaustive()
    }
}

impl Gateway {
    /// The next event; `None` once the gateway has stopped (after `AuthFailed`).
    pub async fn next(&mut self) -> Option<GatewayEvent> {
        self.events.recv().await
    }

    /// Stops the connection and any pending reconnect. Dropping does the same.
    pub fn shutdown(self) {}

    /// A handle that writes frames to the live connection.
    pub fn sender(&self) -> GatewaySender {
        self.sender.clone()
    }
}

impl Drop for Gateway {
    fn drop(&mut self) {
        // The task drops its receiver only once the abort is processed.
        self.sender.alive.store(false, Ordering::Release);
        self.task.abort();
    }
}

/// Starts the gateway on the current tokio runtime. It connects, reconnects
/// with backoff and stops only on an auth failure or when dropped.
///
/// # Panics
/// If `config.base` is not `wss://` (or `ws://` to 127.0.0.1, `[::1]` or
/// localhost), or the user agent is not a valid header value.
/// Outside a tokio runtime.
pub fn connect(session: Session, config: GatewayConfig, user_agent: &str) -> Gateway {
    let network = Network::for_host(is_loopback(&config.base));
    connect_on(network, session, config, user_agent)
}

/// [`connect`] over `network`.
pub fn connect_on(
    network: Network,
    session: Session,
    config: GatewayConfig,
    user_agent: &str,
) -> Gateway {
    connect_with_clock(
        network,
        session,
        config,
        user_agent,
        Arc::new(SystemTime::now),
    )
}

/// [`connect_on`] with the wall clock `wall`.
#[doc(hidden)]
pub fn connect_with_clock(
    network: Network,
    session: Session,
    config: GatewayConfig,
    user_agent: &str,
    wall: Wall,
) -> Gateway {
    let loopback = is_loopback(&config.base);
    let secure = config.base.scheme() == "wss";
    assert!(
        secure || (config.base.scheme() == "ws" && loopback),
        "gateway base must be wss:// (ws:// only to loopback)"
    );
    let target = Target::new(network, &session, &config, user_agent);
    let (tx, events) = mpsc::unbounded_channel();
    let (out_tx, out_rx) = mpsc::unbounded_channel();
    let task = tokio::spawn(run(target, config, tx, out_rx, wall));
    let sender = GatewaySender {
        tx: out_tx,
        alive: Arc::new(AtomicBool::new(true)),
    };
    Gateway {
        events,
        task,
        sender,
    }
}

/// The secrets-bearing request parts. Deliberately not `Debug`.
struct Target {
    uri: Uri,
    cookie: HeaderValue,
    user_agent: HeaderValue,
    network: Network,
}

impl Target {
    /// `None` when a header cannot hold the cookie.
    fn new(
        network: Network,
        session: &Session,
        config: &GatewayConfig,
        user_agent: &str,
    ) -> Option<Self> {
        let uri = gateway_url(&config.base, &session.token, &config.team_id)
            .expose_secret()
            .parse()
            .expect("gateway URL is a valid URI");
        Some(Self {
            uri,
            cookie: session.cookie_header()?,
            user_agent: HeaderValue::from_str(user_agent).expect("user agent is a valid header"),
            network,
        })
    }

    async fn connect(&self) -> Result<Socket, Failure> {
        let mut request = self
            .uri
            .clone()
            .into_client_request()
            .map_err(|_| Failure::Retry)?;
        let headers = request.headers_mut();
        headers.insert(COOKIE, self.cookie.clone());
        headers.insert(USER_AGENT, self.user_agent.clone());
        headers.insert(ORIGIN, HeaderValue::from_static(ORIGIN_VALUE));
        // Covers the proxy's steps too.
        match tokio::time::timeout(HANDSHAKE_TIMEOUT, self.network.open_socket(request)).await {
            Ok(Ok(socket)) => Ok(socket),
            Ok(Err(err)) => Err(Failure::from(err)),
            Err(_) => Err(Failure::Retry),
        }
    }
}

/// The only place the token goes into a URL.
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

/// A failed connection reduced to what the loop needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Failure {
    Auth,
    Limited(Duration),
    Retry,
}

impl From<SocketError> for Failure {
    fn from(err: SocketError) -> Self {
        match err {
            SocketError::Auth => Self::Auth,
            SocketError::Limited { retry_after } => Self::Limited(retry_after.min(MAX_PAUSE)),
            SocketError::Proxy(_) | SocketError::Failed => Self::Retry,
        }
    }
}

/// How a live connection ended.
enum End {
    /// The receiver is gone.
    Stop,
    Auth,
    /// `immediate` for `goodbye` or a server close.
    Reconnect {
        immediate: bool,
    },
}

/// What the loop does next.
enum Next {
    Stop,
    Auth,
    /// Connect again after this wait.
    Retry(Duration),
    /// The same, and not sooner, whatever happens: Slack asked for the wait.
    Limited(Duration),
    /// The computer slept.
    Woke,
}

async fn run(
    target: Option<Target>,
    config: GatewayConfig,
    tx: mpsc::UnboundedSender<GatewayEvent>,
    mut out: mpsc::UnboundedReceiver<OutFrame>,
    wall: Wall,
) {
    let Some(target) = target else {
        let _ = tx.send(GatewayEvent::AuthFailed);
        return;
    };
    let quiet = Arc::new(Quiet::default());
    let mut wake = Wake::new(wall, config.wake_check, quiet.clone());
    let mut waits = Waits {
        backoff: Backoff::new(config.backoff_initial, config.backoff_max),
        immediate_used: false,
        limited: None,
    };
    loop {
        let mut next = tokio::select! {
            next = attempt(&target, &config, &tx, &mut out, &mut waits, &quiet) => next,
            _ = wake.woke() => Next::Woke,
        };
        loop {
            let retry_in = match next {
                Next::Stop => return,
                Next::Auth => {
                    let _ = tx.send(GatewayEvent::AuthFailed);
                    return;
                }
                Next::Retry(wait) => wait,
                Next::Limited(asked) => {
                    waits.limited = Some(wake.wall() + asked);
                    waits.backoff.next().max(asked)
                }
                Next::Woke => {
                    waits.reset();
                    if tx.send(GatewayEvent::Woke).is_err() {
                        return;
                    }
                    let until = waits.limited;
                    let left = until.and_then(|until| until.duration_since(wake.wall()).ok());
                    // A clock set back does not make the wait longer than Slack may ask.
                    let left = left.unwrap_or_default().min(MAX_PAUSE);
                    config.wake_spread.mul_f64(unit()).max(left)
                }
            };
            if tx.send(GatewayEvent::Disconnected { retry_in }).is_err() {
                return;
            }
            tokio::select! {
                _ = tokio::time::sleep(retry_in) => break,
                _ = wake.woke() => next = Next::Woke,
            }
        }
    }
}

struct Waits {
    backoff: Backoff,
    /// Only the first reconnect after a goodbye or close skips the wait, until a connection is
    /// stable again.
    immediate_used: bool,
    /// Until when Slack takes no connection, on the wall clock: it runs on in sleep.
    limited: Option<SystemTime>,
}

impl Waits {
    fn reset(&mut self) {
        self.backoff.reset();
        self.immediate_used = false;
    }
}

/// Connects and stays until the connection ends.
async fn attempt(
    target: &Target,
    config: &GatewayConfig,
    tx: &mpsc::UnboundedSender<GatewayEvent>,
    out: &mut mpsc::UnboundedReceiver<OutFrame>,
    waits: &mut Waits,
    quiet: &Quiet,
) -> Next {
    let socket = match target.connect().await {
        Ok(socket) => socket,
        Err(Failure::Auth) => return Next::Auth,
        Err(Failure::Limited(asked)) => return Next::Limited(asked),
        Err(Failure::Retry) => return Next::Retry(waits.backoff.next()),
    };
    waits.limited = None;
    let started = Instant::now();
    let end = live(socket, config, tx, out, quiet).await;
    if started.elapsed() >= config.backoff_reset_after {
        waits.reset();
    }
    match end {
        End::Stop => Next::Stop,
        End::Auth => Next::Auth,
        End::Reconnect { immediate: true } if !waits.immediate_used => {
            waits.immediate_used = true;
            Next::Retry(Duration::ZERO)
        }
        End::Reconnect { .. } => Next::Retry(waits.backoff.next()),
    }
}

/// Reads one connection until it ends: pings, `hello`, events, queued frames.
async fn live(
    socket: Socket,
    config: &GatewayConfig,
    tx: &mpsc::UnboundedSender<GatewayEvent>,
    out: &mut mpsc::UnboundedReceiver<OutFrame>,
    quiet: &Quiet,
) -> End {
    let (mut sink, mut stream) = socket.split();
    let mut ticker =
        tokio::time::interval_at(Instant::now() + config.ping_every, config.ping_every);
    ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
    // One id counter per connection, for pings and queued frames.
    let mut next_id: u64 = 0;
    let mut unanswered = 0u32;
    let mut hello = false;
    loop {
        tokio::select! {
            _ = ticker.tick() => {
                // Two intervals without a pong: the connection is dead.
                if unanswered >= 2 {
                    return End::Reconnect { immediate: false };
                }
                next_id += 1;
                unanswered += 1;
                let ping = json!({"type": "ping", "id": next_id}).to_string();
                if sink.send(Frame::text(ping)).await.is_err() {
                    return End::Reconnect { immediate: false };
                }
            }
            // Nothing goes out before hello.
            Some(frame) = out.recv(), if hello => {
                next_id += 1;
                let text = frame.to_json(next_id).to_string();
                if sink.send(Frame::text(text)).await.is_err() {
                    return End::Reconnect { immediate: false };
                }
            }
            frame = stream.next() => {
                // Before hello nothing is caught up yet: the silence goes on.
                if hello && matches!(frame, Some(Ok(_))) {
                    quiet.heard();
                }
                let text = match frame {
                    Some(Ok(Frame::Text(text))) => text,
                    Some(Ok(Frame::Close(_))) | None => return End::Reconnect { immediate: true },
                    Some(Err(_)) => return End::Reconnect { immediate: false },
                    Some(Ok(_)) => continue,
                };
                let Ok(value) = serde_json::from_str::<Value>(&text) else {
                    decode::at("a socket frame", || decode::lost("", "JSON", None));
                    continue;
                };
                let event = match value.get("type").and_then(Value::as_str) {
                    Some("hello") if !hello => {
                        // Frames queued before hello are stale; the caller resends on `Connected`.
                        while out.try_recv().is_ok() {}
                        hello = true;
                        let quiet = quiet.heard();
                        if quiet >= SLEPT && tx.send(GatewayEvent::Away { quiet }).is_err() {
                            return End::Stop;
                        }
                        GatewayEvent::Connected
                    }
                    Some("hello") => continue,
                    Some("pong") => {
                        unanswered = 0;
                        continue;
                    }
                    Some("goodbye") => {
                        let _ = sink.close().await;
                        return End::Reconnect { immediate: true };
                    }
                    // An error before hello means this connection is refused.
                    Some("error") if !hello => {
                        return if is_auth_error(&value) {
                            End::Auth
                        } else {
                            End::Reconnect { immediate: false }
                        };
                    }
                    _ => match events::parse(&value) {
                        Some(event) => GatewayEvent::Event(event),
                        None => continue,
                    },
                };
                if tx.send(event).is_err() {
                    return End::Stop;
                }
            }
        }
    }
}

/// `{"type":"error","error":{"code":..,"msg":"invalid_auth"}}`, or the code as a string.
fn is_auth_error(value: &Value) -> bool {
    let error = &value["error"];
    [error, &error["msg"], &error["code"]]
        .into_iter()
        .filter_map(Value::as_str)
        .any(ends_session)
}

/// Doubling backoff with plus or minus 20% jitter.
struct Backoff {
    initial: Duration,
    max: Duration,
    next: Duration,
}

impl Backoff {
    fn new(initial: Duration, max: Duration) -> Self {
        Self {
            initial,
            max,
            next: initial,
        }
    }

    fn next(&mut self) -> Duration {
        let base = self.next;
        self.next = base.saturating_mul(2).min(self.max);
        // 0.8 to 1.2 times the base.
        base.mul_f64(0.8 + 0.4 * unit())
    }

    fn reset(&mut self) {
        self.next = self.initial;
    }
}

/// A random number from 0 up to 1.
fn unit() -> f64 {
    (random() >> 11) as f64 / (1u64 << 53) as f64
}

/// A random u64 from the std hasher's per-process random keys.
fn random() -> u64 {
    let mut hasher = RandomState::new().build_hasher();
    hasher.write_u64(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as u64),
    );
    hasher.finish()
}
