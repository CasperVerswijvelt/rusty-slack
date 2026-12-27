use std::time::{Duration, Instant};

use slack_api::Error;
use wiremock::matchers::{body_string_contains, header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use crate::support::*;

#[tokio::test]
async fn sends_token_in_form_body_and_d_cookie() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/auth.test"))
        .and(header("content-type", "application/x-www-form-urlencoded"))
        .and(header("cookie", format!("d={COOKIE}").as_str()))
        .and(header("user-agent", UA))
        .and(body_string_contains(format!("token={TOKEN}").as_str()))
        .respond_with(ok_json("auth_test.json"))
        .expect(1)
        .mount(&server)
        .await;

    let auth = client(&server).auth_test().await.unwrap();
    assert_eq!(auth.user_id, "U0ALICE");
    assert_eq!(auth.team_id, "T0EXAMPLE");
    assert_eq!(auth.team, "Example Team");
    assert_eq!(auth.url.as_str(), "https://example-team.slack.com/");

    // The token is never in the URL.
    let requests = server.received_requests().await.unwrap();
    assert!(!requests[0].url.as_str().contains(TOKEN));
}

#[tokio::test]
async fn invalid_auth_maps_to_invalid_auth() {
    let server = MockServer::start().await;
    Mock::given(path("/api/auth.test"))
        .respond_with(slack_error("invalid_auth"))
        .mount(&server)
        .await;
    Mock::given(path("/api/client.counts"))
        .respond_with(slack_error("not_authed"))
        .mount(&server)
        .await;
    Mock::given(path("/api/users.info"))
        .respond_with(slack_error("user_not_found"))
        .mount(&server)
        .await;

    let c = client(&server);
    assert!(matches!(c.auth_test().await, Err(Error::InvalidAuth)));
    assert!(matches!(c.counts().await, Err(Error::InvalidAuth)));
    match c.user_info("U0NOPE").await {
        Err(Error::Slack { code }) => assert_eq!(code, "user_not_found"),
        other => panic!("expected Slack error, got {other:?}"),
    }
}

#[tokio::test]
async fn rate_limited_retries_after_retry_after() {
    let server = MockServer::start().await;
    Mock::given(path("/api/auth.test"))
        .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "1"))
        .up_to_n_times(1)
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(path("/api/auth.test"))
        .respond_with(ok_json("auth_test.json"))
        .expect(1)
        .mount(&server)
        .await;

    let started = Instant::now();
    let auth = client(&server)
        .with_max_retry_wait(Duration::from_secs(2))
        .auth_test()
        .await
        .unwrap();
    assert_eq!(auth.user_id, "U0ALICE");
    // The full Retry-After, within the cap.
    let elapsed = started.elapsed();
    assert!(elapsed >= Duration::from_secs(1), "{elapsed:?}");
}

/// A `Retry-After` beyond the cap fails at once: never a retry before Slack's wait is over.
#[tokio::test]
async fn rate_limited_beyond_the_cap_fails_without_a_retry() {
    let server = MockServer::start().await;
    Mock::given(path("/api/auth.test"))
        .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "30"))
        .expect(1)
        .mount(&server)
        .await;

    let started = Instant::now();
    match client(&server).auth_test().await {
        Err(Error::RateLimited { retry_after }) => assert_eq!(retry_after, Duration::from_secs(30)),
        other => panic!("expected RateLimited, got {other:?}"),
    }
    assert!(started.elapsed() < Duration::from_secs(15), "waited");
}

#[tokio::test]
async fn rate_limited_without_a_usable_wait_asks_for_a_second() {
    let server = MockServer::start().await;
    Mock::given(path("/api/auth.test"))
        .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "0"))
        .expect(1)
        .mount(&server)
        .await;

    match client(&server).auth_test().await {
        Err(Error::RateLimited { retry_after }) => assert_eq!(retry_after, Duration::from_secs(1)),
        other => panic!("expected RateLimited, got {other:?}"),
    }
}

#[tokio::test]
async fn ratelimited_body_error_is_rate_limited() {
    let server = MockServer::start().await;
    Mock::given(path("/api/auth.test"))
        .respond_with(slack_error("ratelimited").insert_header("Retry-After", "0"))
        .expect(1)
        .mount(&server)
        .await;

    assert!(matches!(
        client(&server).auth_test().await,
        Err(Error::RateLimited { .. })
    ));
}
