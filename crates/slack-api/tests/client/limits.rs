//! Rate limits over HTTP: a burst, posts in order, media and uploads. The timing rules are
//! tested in `src/limits/tests.rs`.

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use futures_util::future::join_all;
use slack_api::{Client, Error, MediaError, UploadSlot};
use wiremock::matchers::path;
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

use crate::support::*;

fn limited(secs: &str) -> ResponseTemplate {
    ResponseTemplate::new(429).insert_header("Retry-After", secs)
}

fn patient(server: &MockServer) -> Client {
    client(server).with_max_retry_wait(Duration::from_secs(60))
}

async fn count(server: &MockServer, path: &str) -> usize {
    let all = server.received_requests().await.unwrap();
    all.iter().filter(|r| r.url.path() == path).count()
}

/// One limit, then twenty calls from clones: each goes out once.
#[tokio::test]
async fn a_burst_after_one_limit_sends_each_call_once() {
    let server = MockServer::start().await;
    Mock::given(path("/api/users.info"))
        .respond_with(limited("1"))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(path("/api/users.info"))
        .respond_with(slack_error("user_not_found"))
        .mount(&server)
        .await;
    let c = patient(&server);
    // Too long for this one: it leaves the pause to the others.
    let short = c.clone().with_max_retry_wait(Duration::from_millis(1));
    let first = short.user_info("U0").await;
    assert!(matches!(first, Err(Error::RateLimited { .. })));
    let calls = (0..20).map(|_| {
        let c = c.clone();
        async move { c.user_info("U1").await }
    });
    for r in join_all(calls).await {
        assert!(matches!(r, Err(Error::Slack { .. })), "{r:?}");
    }
    assert_eq!(count(&server, "/api/users.info").await, 21);
}

/// The first post is refused once: it goes again before the later ones, and each is taken once.
#[tokio::test]
async fn posts_keep_their_order_through_a_limit() {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    static TAKEN: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let server = MockServer::start().await;
    Mock::given(path("/api/chat.postMessage"))
        .respond_with(|r: &Request| {
            if CALLS.fetch_add(1, Ordering::SeqCst) == 0 {
                return limited("1");
            }
            let body = String::from_utf8(r.body.clone()).unwrap();
            let text = body.split('&').find_map(|p| p.strip_prefix("text="));
            TAKEN.lock().unwrap().push(text.unwrap().to_owned());
            let ok = r#"{"ok":true,"channel":"C1","ts":"1700000000.000100"}"#;
            ResponseTemplate::new(200).set_body_raw(ok, "application/json")
        })
        .mount(&server)
        .await;
    let c = patient(&server);
    let posts = ["one", "two", "three", "four"].map(|t| c.post_message("C1", t, None, false));
    for r in join_all(posts).await {
        r.unwrap();
    }
    assert_eq!(*TAKEN.lock().unwrap(), ["one", "two", "three", "four"]);
}

#[tokio::test]
async fn limited_media_waits_and_loads() {
    let server = MockServer::start().await;
    Mock::given(path("/a.png"))
        .respond_with(limited("1"))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(path("/a.png"))
        .respond_with(bytes(b"picture"))
        .mount(&server)
        .await;
    let url = format!("{}/a.png", server.uri());
    // Within 100 ms there is no waiting: the caller hears how long.
    match client(&server).get_media(&url, 100).await {
        Err(MediaError::RateLimited { retry_after }) => {
            assert_eq!(retry_after, Duration::from_secs(1));
        }
        other => panic!("{other:?}"),
    }
    let got = patient(&server).get_media(&url, 100).await.unwrap();
    assert_eq!(got.bytes, b"picture");
}

/// The bytes of a file go once: the next upload during the pause fails unsent.
#[tokio::test]
async fn a_limited_upload_is_not_sent_again() {
    let server = MockServer::start().await;
    Mock::given(path("/upload"))
        .respond_with(limited("30"))
        .mount(&server)
        .await;
    let c = patient(&server);
    let slot = UploadSlot {
        upload_url: format!("{}/upload", server.uri()),
        file_id: "F1".into(),
    };
    for _ in 0..2 {
        let e = c.upload_bytes(&slot, &b"abc"[..], 3, |_| {}).await;
        assert!(matches!(e, Err(Error::RateLimited { .. })), "{e:?}");
    }
    assert_eq!(count(&server, "/upload").await, 1);
}
