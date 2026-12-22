//! The web-only edge API transport: JSON body to the edge host, host checks, paging and
//! errors that never carry the token. Calls against a local `wiremock` server. No network.

mod common;

use common::{COOKIE, TOKEN, client, ok_json};
use serde_json::{Value, json};
use slack_api::{Client, EdgeFilter, Error, Session};
use url::Url;
use wiremock::matchers::{body_partial_json, path};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

fn edge_client(server: &MockServer) -> Client {
    client(server).with_edge_base(Url::parse(&format!("{}/", server.uri())).unwrap())
}

fn body_json(request: &Request) -> Value {
    serde_json::from_slice(&request.body).expect("JSON body")
}

async fn edge_requests(server: &MockServer) -> Vec<Request> {
    server
        .received_requests()
        .await
        .unwrap()
        .into_iter()
        .filter(|r| r.url.path().starts_with("/cache/"))
        .collect()
}

#[tokio::test]
async fn edge_search_posts_json_to_edge_host() {
    let server = MockServer::start().await;
    Mock::given(path("/cache/E0EXAMPLE/users/search"))
        .respond_with(ok_json("edge_users_search.json"))
        .mount(&server)
        .await;
    let c = edge_client(&server);
    let users = c
        .edge_users_search("E0EXAMPLE", "bo", 25, Some("C0GENERAL"))
        .await
        .unwrap();
    let ids: Vec<&str> = users.iter().map(|u| u.id.as_str()).collect();
    assert_eq!(ids, ["U0BOB", "U0BOBBY"]);
    assert_eq!(users[0].real_name.as_deref(), Some("Bob Example"));

    c.edge_users_search("E0EXAMPLE", "bo", 25, None)
        .await
        .unwrap();

    let sent = edge_requests(&server).await;
    let r = &sent[0];
    assert_eq!(r.method.as_str(), "POST");
    assert_eq!(r.url.query(), Some("_x_app_name=client"));
    let header = |name: &str| {
        r.headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_owned()
    };
    assert!(header("content-type").starts_with("text/plain"));
    assert_eq!(header("cookie"), format!("d={COOKIE}"));
    let body = body_json(r);
    assert_eq!(body["token"], TOKEN);
    assert_eq!(body["enterprise_token"], TOKEN);
    assert_eq!(body["query"], "bo");
    assert_eq!(body["count"], 25);
    assert_eq!(body["fuzz"], 1);
    assert_eq!(body["enable_workspace_ranking"], true);
    assert_eq!(body["include_profile_only_users"], true);
    assert_eq!(body["current_channel"], "C0GENERAL");
    assert!(body_json(&sent[1]).get("current_channel").is_none());

    // No form call went out, and a plain client targets Slack's edge host.
    assert!(
        server
            .received_requests()
            .await
            .unwrap()
            .iter()
            .all(|r| !r.url.path().starts_with("/api/"))
    );
    assert!(format!("{:?}", client(&server)).contains("https://edgeapi.slack.com/"));
}

#[tokio::test]
async fn edge_channel_users_pages_by_marker() {
    let server = MockServer::start().await;
    Mock::given(path("/cache/T0EXAMPLE/users/list"))
        .and(body_partial_json(json!({"marker": "mk-2"})))
        .respond_with(ok_json("edge_users_list_page2.json"))
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(path("/cache/T0EXAMPLE/users/list"))
        .respond_with(ok_json("edge_users_list_page1.json"))
        .with_priority(2)
        .mount(&server)
        .await;
    let c = edge_client(&server);
    let (first, marker) = c
        .edge_channel_users("T0EXAMPLE", "C0GENERAL", EdgeFilter::Everyone, None)
        .await
        .unwrap();
    assert_eq!(first.len(), 2);
    assert_eq!(marker.as_deref(), Some("mk-2"));
    let (second, marker) = c
        .edge_channel_users("T0EXAMPLE", "C0GENERAL", EdgeFilter::Apps, Some("mk-2"))
        .await
        .unwrap();
    assert_eq!(second.len(), 1);
    assert!(second[0].is_bot);
    assert_eq!(marker, None);

    let sent = edge_requests(&server).await;
    let everyone = body_json(&sent[0]);
    assert_eq!(everyone["channels"], json!(["C0GENERAL"]));
    assert_eq!(everyone["filter"], "everyone");
    assert_eq!(everyone["present_first"], true);
    assert_eq!(everyone["count"], 100);
    assert!(everyone.get("marker").is_none());
    let apps = body_json(&sent[1]);
    assert_eq!(apps["filter"], "apps");
    assert_eq!(apps["index"], "users_by_realname");
    assert_eq!(apps["marker"], "mk-2");
    assert!(apps.get("present_first").is_none());
}

#[tokio::test]
async fn edge_refuses_other_hosts() {
    let server = MockServer::start().await;
    Mock::given(path("/cache/T0EXAMPLE/users/search"))
        .respond_with(ok_json("edge_users_search.json"))
        .mount(&server)
        .await;
    let loopback = client(&server);
    for base in [
        "http://example.com/",
        "https://edgeapi.slack.com.evil.example/",
        "https://user@edgeapi.slack.com/",
    ] {
        let c = loopback.clone().with_edge_base(Url::parse(base).unwrap());
        let err = c
            .edge_users_search("T0EXAMPLE", "bo", 25, None)
            .await
            .unwrap_err();
        assert!(matches!(err, Error::Unsupported), "{base}: {err:?}");
    }

    // A client for a real team never sends the token to a loopback edge base.
    let real = Client::new(
        Session::new(TOKEN, COOKIE),
        Url::parse("https://example-team.slack.com/api/").unwrap(),
        "rusty-slack-test/1.0",
    )
    .with_edge_base(Url::parse(&format!("{}/", server.uri())).unwrap());
    let err = real
        .edge_users_search("T0EXAMPLE", "bo", 25, None)
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Unsupported), "{err:?}");

    // A scope id that is not a plain id cannot reach another path.
    let err = edge_client(&server)
        .edge_users_search("../T0EXAMPLE", "bo", 25, None)
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Unsupported), "{err:?}");

    assert!(server.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn edge_error_never_contains_token() {
    let server = MockServer::start().await;
    // Answers that echo the request body (which carries the token) in every way.
    let echo = |status: u16, prefix: &'static str| {
        move |r: &Request| {
            let mut body = prefix.as_bytes().to_vec();
            body.extend_from_slice(&r.body);
            ResponseTemplate::new(status).set_body_raw(body, "application/json")
        }
    };
    Mock::given(path("/cache/T0SERVER/users/search"))
        .respond_with(echo(500, ""))
        .mount(&server)
        .await;
    Mock::given(path("/cache/T0GARBAGE/users/search"))
        .respond_with(echo(200, "not json "))
        .mount(&server)
        .await;
    Mock::given(path("/cache/T0SHAPE/users/search"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            format!(
                r#"{{"ok":true,"results":[{{"id":7,"name":"{TOKEN}"}}],"next_marker":["{TOKEN}"]}}"#
            ),
            "application/json",
        ))
        .mount(&server)
        .await;
    Mock::given(path("/cache/T0SHAPE/users/list"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            format!(r#"{{"ok":true,"results":"{TOKEN}"}}"#),
            "application/json",
        ))
        .mount(&server)
        .await;
    Mock::given(path("/cache/T0AUTH/users/search"))
        .respond_with(common::slack_error("invalid_auth"))
        .mount(&server)
        .await;
    Mock::given(path("/cache/T0CODE/users/search"))
        .respond_with(common::slack_error("not_allowed"))
        .mount(&server)
        .await;
    Mock::given(path("/cache/T0LIMIT/users/search"))
        .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "0"))
        .mount(&server)
        .await;

    let c = edge_client(&server);
    let mut errors = Vec::new();
    for scope in ["T0SERVER", "T0GARBAGE", "T0AUTH", "T0CODE", "T0LIMIT"] {
        errors.push(
            c.edge_users_search(scope, "bo", 25, Some("C0GENERAL"))
                .await
                .unwrap_err(),
        );
    }
    errors.push(
        c.edge_channel_users("T0SHAPE", "C0GENERAL", EdgeFilter::Everyone, None)
            .await
            .unwrap_err(),
    );
    assert!(matches!(errors[0], Error::Http(_)), "{:?}", errors[0]);
    assert!(matches!(errors[1], Error::Decode(_)), "{:?}", errors[1]);
    assert!(matches!(errors[2], Error::InvalidAuth));
    assert!(matches!(errors[3], Error::Slack { ref code } if code == "not_allowed"));
    assert!(matches!(errors[4], Error::RateLimited { .. }));
    assert!(matches!(errors[5], Error::Decode(_)), "{:?}", errors[5]);
    // An unreadable user is skipped and an odd marker reads as none: no error to leak.
    let users = c
        .edge_users_search("T0SHAPE", "bo", 25, None)
        .await
        .unwrap();
    assert!(users.is_empty());

    // A transport error (connection refused).
    let closed_port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let gone = client(&server)
        .with_edge_base(Url::parse(&format!("http://127.0.0.1:{closed_port}/")).unwrap());
    errors.push(
        gone.edge_users_search("T0EXAMPLE", "bo", 25, None)
            .await
            .unwrap_err(),
    );
    assert!(matches!(errors[6], Error::Http(_)));

    assert_clean("Client debug", &format!("{c:?}"));
    for e in &errors {
        assert_clean("Error display", &e.to_string());
        assert_clean("Error debug", &format!("{e:?}"));
        let mut source = std::error::Error::source(e);
        while let Some(s) = source {
            assert_clean("Error source", &format!("{s} {s:?}"));
            source = s.source();
        }
    }
}

fn assert_clean(what: &str, text: &str) {
    assert!(!text.contains(TOKEN), "{what} leaks the token: {text}");
    assert!(!text.contains(COOKIE), "{what} leaks the cookie: {text}");
}

/// As the web API: a `Retry-After` beyond the cap fails with one request, no early retry.
#[tokio::test]
async fn edge_rate_limit_beyond_the_cap_is_not_retried() {
    let server = MockServer::start().await;
    Mock::given(path("/cache/T0LIMIT/users/search"))
        .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "30"))
        .expect(1)
        .mount(&server)
        .await;
    let err = edge_client(&server)
        .edge_users_search("T0LIMIT", "bo", 25, None)
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::RateLimited { retry_after } if retry_after == std::time::Duration::from_secs(30)),
        "{err:?}"
    );
}

#[tokio::test]
async fn search_people_reads_one_page() {
    let server = MockServer::start().await;
    Mock::given(path("/cache/E0EXAMPLE/users/search"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({"ok": true, "results": [
                {"id": "U1", "name": "bo"},
                {"id": "U2", "name": "bobot", "is_bot": true},
                {"id": "U3", "name": "bogone", "deleted": true},
            ]})),
        )
        .mount(&server)
        .await;
    let c = edge_client(&server);

    let page = c.search_people("E0EXAMPLE", "bo", 1, 20).await.unwrap();
    // As the composer's people search: bots stay, deleted people go.
    let ids: Vec<&str> = page.people.iter().map(|u| u.id.as_str()).collect();
    assert_eq!(ids, ["U1", "U2"]);
    assert_eq!((page.total, page.page, page.has_more), (Some(2), 1, false));

    // No second page, and no request for one.
    let next = c.search_people("E0EXAMPLE", "bo", 2, 20).await.unwrap();
    assert!(next.people.is_empty() && !next.has_more);
    assert_eq!(next.page, 2);

    let sent = edge_requests(&server).await;
    assert_eq!(sent.len(), 1);
    let body = body_json(&sent[0]);
    assert_eq!((&body["query"], &body["count"]), (&json!("bo"), &json!(20)));
}

#[tokio::test]
async fn search_people_reports_an_error_answer() {
    let server = MockServer::start().await;
    Mock::given(path("/cache/E0EXAMPLE/users/search"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"ok": false, "error": "invalid_arguments"})),
        )
        .mount(&server)
        .await;
    let err = edge_client(&server)
        .search_people("E0EXAMPLE", "bo", 1, 20)
        .await
        .unwrap_err();
    assert!(matches!(&err, Error::Slack { code, .. } if code == "invalid_arguments"));
}

/// A user that cannot be read still counts towards a full page.
#[tokio::test]
async fn search_people_total_is_unknown_for_a_full_page_with_an_unreadable_user() {
    let server = MockServer::start().await;
    Mock::given(path("/cache/E0EXAMPLE/users/search"))
        .respond_with(ResponseTemplate::new(200).set_body_json(
            json!({"ok": true, "results": [{"id": "U1", "name": "bo"}, {"name": "no id"}]}),
        ))
        .mount(&server)
        .await;
    let c = edge_client(&server);
    let full = c.search_people("E0EXAMPLE", "bo", 1, 2).await.unwrap();
    assert_eq!((full.people.len(), full.total), (1, None));
    let short = c.search_people("E0EXAMPLE", "bo", 1, 3).await.unwrap();
    assert_eq!(short.total, Some(1));
}

/// The body carries the token, so a redirect is not followed. It is an error by its status, even
/// with a body that reads as an answer.
#[tokio::test]
async fn edge_redirect_is_an_error() {
    let other = MockServer::start().await;
    Mock::given(path("/elsewhere"))
        .respond_with(ok_json("edge_users_search.json"))
        .mount(&other)
        .await;
    for status in [301, 302, 303, 307, 308] {
        let server = MockServer::start().await;
        Mock::given(path("/cache/T0EXAMPLE/users/search"))
            .respond_with(
                ResponseTemplate::new(status)
                    .insert_header("Location", format!("{}/elsewhere", other.uri()))
                    .set_body_json(json!({"ok": true, "results": [{"id": "U0BOB"}]})),
            )
            .expect(1)
            .mount(&server)
            .await;
        let err = edge_client(&server)
            .edge_users_search("T0EXAMPLE", "bo", 25, None)
            .await
            .unwrap_err();
        assert!(
            matches!(err, Error::Status(s) if s == status),
            "{status}: {err:?}"
        );
    }
    assert!(other.received_requests().await.unwrap().is_empty());
}
