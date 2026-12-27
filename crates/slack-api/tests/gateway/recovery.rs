//! Sleep and wake, a rate limited handshake, and a cookie no header can hold.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use slack_api::{Gateway, GatewayConfig, GatewayEvent, Network, Session, connect_with_clock};

use crate::support::*;

/// A wall clock that runs ahead of the timers by the seconds slept, and how often it was read.
#[derive(Clone, Default)]
struct Slept(Arc<AtomicU64>, Arc<AtomicU64>);

impl Slept {
    fn sleep(&self, secs: u64) {
        self.0.fetch_add(secs, Ordering::SeqCst);
    }

    /// Sets the clock back and waits until the gateway has seen it.
    async fn set_back(&self, secs: u64) {
        self.0.fetch_sub(secs, Ordering::SeqCst);
        let read = self.1.load(Ordering::SeqCst);
        while self.1.load(Ordering::SeqCst) < read + 2 {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    }

    fn gateway(&self, mut config: GatewayConfig) -> Gateway {
        config.wake_check = Duration::from_millis(10);
        config.wake_spread = Duration::from_millis(40);
        let Slept(slept, reads) = self.clone();
        let wall = move || {
            reads.fetch_add(1, Ordering::SeqCst);
            SystemTime::now() + Duration::from_secs(slept.load(Ordering::SeqCst))
        };
        let session = Session::new(TOKEN, COOKIE);
        connect_with_clock(Network::direct(), session, config, AGENT, Arc::new(wall))
    }
}

async fn woke(gateway: &mut Gateway) {
    assert_eq!(next(gateway).await, Some(GatewayEvent::Woke));
}

/// Connected again after a silence of at least `secs`.
async fn back_after(gateway: &mut Gateway, secs: u64) {
    match next(gateway).await {
        Some(GatewayEvent::Away { quiet }) => {
            assert!(quiet >= Duration::from_secs(secs), "{quiet:?}")
        }
        other => panic!("expected Away, got {other:?}"),
    }
    assert_eq!(next(gateway).await, Some(GatewayEvent::Connected));
}

/// Pings and waits outlast the test: only the wake can bring the connection back.
fn patient(server: &Server) -> GatewayConfig {
    let mut config = server.config();
    config.backoff_initial = LONG;
    config.backoff_max = LONG;
    config
}

#[tokio::test]
async fn a_wake_replaces_the_connection_at_once() {
    let mut server = Server::accept_all().await;
    let clock = Slept::default();
    let mut gateway = clock.gateway(patient(&server));
    let mut conn = server.conn().await;
    conn.hello().await;
    assert_eq!(next(&mut gateway).await, Some(GatewayEvent::Connected));

    clock.sleep(3_600);
    woke(&mut gateway).await;
    assert!(retry_in(&mut gateway).await <= Duration::from_millis(40));
    server.conn().await.hello().await;
    back_after(&mut gateway, 3_600).await;
}

#[tokio::test]
async fn a_wake_cuts_a_running_backoff_short() {
    let mut server = Server::start(|n| (n == 0).then_some(500)).await;
    let clock = Slept::default();
    let mut gateway = clock.gateway(patient(&server));
    assert!(retry_in(&mut gateway).await >= LONG / 2);

    clock.sleep(60);
    woke(&mut gateway).await;
    assert!(retry_in(&mut gateway).await <= Duration::from_millis(40));
    server.conn().await.hello().await;
    back_after(&mut gateway, 60).await;
}

#[tokio::test]
async fn a_rate_limited_handshake_waits_as_asked_also_over_a_wake() {
    let mut server = Server::start(|n| (n == 0).then_some(429)).await;
    let clock = Slept::default();
    let mut gateway = clock.gateway(server.config());
    assert_eq!(retry_in(&mut gateway).await, ASKED);

    // Awake again before Slack takes a connection.
    clock.sleep(100);
    woke(&mut gateway).await;
    let left = retry_in(&mut gateway).await;
    assert!(left <= ASKED - Duration::from_secs(100), "{left:?}");
    assert!(left >= ASKED - Duration::from_secs(110), "{left:?}");
    assert_eq!(server.accepted.load(Ordering::SeqCst), 1);

    // The rest of the wait went by in a second sleep.
    clock.sleep(400);
    woke(&mut gateway).await;
    assert!(retry_in(&mut gateway).await <= Duration::from_millis(40));
    server.conn().await.hello().await;
    back_after(&mut gateway, 500).await;
}

/// Slack took a connection: its wait is over, also when the clock is set back into it.
#[tokio::test]
async fn a_connection_ends_the_handshake_wait() {
    let mut server = Server::start(|n| (n == 0).then_some(429)).await;
    let clock = Slept::default();
    let mut gateway = clock.gateway(server.config());
    assert_eq!(retry_in(&mut gateway).await, ASKED);
    clock.sleep(500);
    woke(&mut gateway).await;
    assert!(retry_in(&mut gateway).await <= Duration::from_millis(40));
    let mut conn = server.conn().await;
    conn.hello().await;
    back_after(&mut gateway, 500).await;

    clock.set_back(500).await;
    clock.sleep(100);
    woke(&mut gateway).await;
    assert!(retry_in(&mut gateway).await <= Duration::from_millis(40));
}

#[tokio::test]
async fn a_cookie_no_header_can_hold_is_a_session_that_ended() {
    let server = Server::accept_all().await;
    let session = Session::new(TOKEN, "xoxd-SECRET\nCOOKIE");
    let mut gateway = slack_api::connect(session, server.config(), AGENT);
    assert_eq!(next(&mut gateway).await, Some(GatewayEvent::AuthFailed));
    assert_eq!(next(&mut gateway).await, None);
    assert_eq!(server.accepted.load(Ordering::SeqCst), 0);
}
