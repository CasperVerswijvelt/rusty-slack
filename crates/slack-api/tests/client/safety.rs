use slack_api::{Client, Error, Session};
use url::Url;
use wiremock::matchers::{any, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use crate::support::*;

#[tokio::test]
async fn redirect_is_not_followed() {
    let server = MockServer::start().await;
    Mock::given(path("/api/auth.test"))
        .respond_with(
            ResponseTemplate::new(302)
                .insert_header("Location", format!("{}/elsewhere", server.uri()).as_str()),
        )
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(path("/elsewhere"))
        .respond_with(ok_json("auth_test.json"))
        .expect(0)
        .mount(&server)
        .await;

    assert!(client(&server).auth_test().await.is_err());
}

#[tokio::test]
async fn plain_http_is_refused_except_on_loopback() {
    // 127.0.0.2 is not on the allow list. Refused before connecting (a builder
    // error, not a connect error), so nothing leaves the machine either way.
    let remote = Client::on(
        &slack_api::Network::direct(),
        Session::new(TOKEN, COOKIE),
        Url::parse("http://127.0.0.2:9/api/").unwrap(),
        UA,
    );
    match remote.auth_test().await.unwrap_err() {
        Error::Http(e) => assert!(e.is_builder(), "{e:?}"),
        other => panic!("{other:?}"),
    }

    let server = MockServer::start().await;
    Mock::given(any())
        .respond_with(ok_json("auth_test.json"))
        .expect(1)
        .mount(&server)
        .await;
    client(&server).auth_test().await.unwrap();
}

#[tokio::test]
async fn error_and_debug_output_never_contain_token_or_cookie() {
    let server = MockServer::start().await;
    Mock::given(path("/api/auth.test"))
        .respond_with(slack_error("invalid_auth"))
        .mount(&server)
        .await;
    Mock::given(path("/api/users.info"))
        .respond_with(slack_error("user_not_found"))
        .mount(&server)
        .await;
    Mock::given(path("/api/client.counts"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server)
        .await;
    Mock::given(path("/api/client.userBoot"))
        .respond_with(ResponseTemplate::new(200).set_body_raw("not json", "application/json"))
        .mount(&server)
        .await;
    Mock::given(path("/api/conversations.history"))
        .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "0"))
        .mount(&server)
        .await;
    for (method_path, response) in [
        ("/api/chat.postMessage", slack_error("channel_not_found")),
        ("/api/chat.update", slack_error("cant_update_message")),
        ("/api/chat.delete", ResponseTemplate::new(500)),
        ("/api/conversations.mark", slack_error("invalid_auth")),
        ("/api/reactions.add", slack_error("too_many_reactions")),
        (
            "/api/reactions.remove",
            ResponseTemplate::new(200).set_body_raw("not json", "application/json"),
        ),
        (
            "/api/conversations.replies",
            slack_error("thread_not_found"),
        ),
    ] {
        Mock::given(path(method_path))
            .respond_with(response)
            .mount(&server)
            .await;
    }

    let c = client(&server);
    assert_clean(
        "Session debug",
        &format!("{:?}", Session::new(TOKEN, COOKIE)),
    );
    assert_clean("Client debug", &format!("{c:?}"));

    let errors = [
        c.auth_test().await.unwrap_err(),
        c.user_info("U0NOPE").await.unwrap_err(),
        c.counts().await.unwrap_err(),
        c.user_boot().await.unwrap_err(),
        c.conversation_history("C0GENERAL", 1, None)
            .await
            .unwrap_err(),
        c.post_message("C0GENERAL", "hi", Some("1.0"), true)
            .await
            .unwrap_err(),
        c.update_message("C0GENERAL", "1.0", "hi")
            .await
            .unwrap_err(),
        c.delete_message("C0GENERAL", "1.0").await.unwrap_err(),
        c.mark("C0GENERAL", "1.0").await.unwrap_err(),
        c.add_reaction("C0GENERAL", "1.0", "tada")
            .await
            .unwrap_err(),
        c.remove_reaction("C0GENERAL", "1.0", "tada")
            .await
            .unwrap_err(),
        c.replies("C0GENERAL", "1.0", 1, None).await.unwrap_err(),
    ];
    assert!(matches!(errors[2], Error::Http(_)));
    assert!(matches!(errors[3], Error::Decode(_)));

    // A transport error (connection refused, nothing listens on port 1) carries the URL; the token is in the body.
    let gone = Client::new(
        Session::new(TOKEN, COOKIE),
        api_base("http://127.0.0.1:1"),
        UA,
    );
    let transport = gone.auth_test().await.unwrap_err();
    assert!(matches!(transport, Error::Http(_)), "{transport:?}");

    for e in errors.iter().chain([&transport]) {
        assert_clean("Error display", &e.to_string());
        assert_clean("Error debug", &format!("{e:?}"));
        let mut source = std::error::Error::source(e);
        while let Some(s) = source {
            assert_clean("Error source", &format!("{s} {s:?}"));
            source = s.source();
        }
    }
}

#[tokio::test]
async fn a_cookie_no_header_can_hold_is_a_session_that_ended() {
    let server = MockServer::start().await;
    let bad = "xoxd-SECRET\nCOOKIE";
    let c = Client::new(Session::new(TOKEN, bad), api_base(&server.uri()), UA)
        .with_edge_base(Url::parse(&format!("{}/", server.uri())).unwrap());
    for e in [
        c.auth_test().await.unwrap_err(),
        c.edge_users_search("T0EXAMPLE", "bo", 5, None)
            .await
            .unwrap_err(),
    ] {
        assert!(matches!(e, Error::InvalidAuth), "{e:?}");
        assert_clean("Error", &format!("{e} {e:?}"));
    }
    let media = c.get_media("https://files.slack.com/a.png", 10).await;
    assert!(media.is_err());
    assert!(!format!("{c:?} {media:?}").contains("SECRET"));
    assert!(server.received_requests().await.unwrap().is_empty());
}

// Phase 2: media, custom emoji, files and avatars.
