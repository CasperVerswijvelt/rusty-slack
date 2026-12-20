//! GitHub releases client against a local `wiremock` server. No network.

use slack_api::{Error, Release, Releases};
use url::Url;
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const LATEST: &str = "/repos/CasperVerswijvelt/rusty-slack/releases/latest";

fn releases(server: &MockServer) -> Releases {
    Releases::new(Url::parse(&server.uri()).unwrap())
}

#[tokio::test]
async fn latest_release_parses_tag_and_url() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path(LATEST))
        .and(header("accept", "application/vnd.github+json"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"tag_name":"v0.2.0","html_url":"https://github.com/x/y/releases/tag/v0.2.0","draft":false,"extra":1}"#,
            "application/json",
        ))
        .mount(&server)
        .await;
    let r = releases(&server).latest().await.unwrap();
    assert_eq!(
        r,
        Some(Release {
            tag: "v0.2.0".into(),
            html_url: "https://github.com/x/y/releases/tag/v0.2.0".into()
        })
    );
    let req = &server.received_requests().await.unwrap()[0];
    assert!(req.headers.get("user-agent").is_some());
    assert!(req.headers.get("cookie").is_none());
}

#[tokio::test]
async fn latest_release_404_is_none() {
    let server = MockServer::start().await;
    Mock::given(path(LATEST))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;
    assert_eq!(releases(&server).latest().await.unwrap(), None);
}

#[tokio::test]
async fn latest_release_bad_json_is_error() {
    let server = MockServer::start().await;
    Mock::given(path(LATEST))
        .respond_with(ResponseTemplate::new(200).set_body_raw("<html>", "text/html"))
        .mount(&server)
        .await;
    assert!(matches!(
        releases(&server).latest().await,
        Err(Error::Decode(_))
    ));
}
