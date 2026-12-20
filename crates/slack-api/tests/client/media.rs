use slack_api::{Client, MediaError, Session};
use url::Url;
use wiremock::matchers::{any, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use crate::support::*;

#[tokio::test]
async fn get_media_sends_cookie_to_slack_hosts_only() {
    let server = MockServer::start().await;
    for (p, body) in [
        ("/files", b"slack-files".as_slice()),
        ("/edge", b"slack-edge"),
        ("/slackfiles", b"slack-files-com"),
        ("/gravatar", b"gravatar"),
        ("/loopback", b"loopback"),
    ] {
        Mock::given(method("GET"))
            .and(path(p))
            .respond_with(bytes(body))
            .expect(1)
            .mount(&server)
            .await;
    }

    let c = media_client(&server);
    let max = 1024;
    let got = c
        .get_media(&media_url(&server, "files.slack.com", "/files"), max)
        .await
        .unwrap();
    assert_eq!(got.bytes, b"slack-files");
    assert_eq!(got.content_type.as_deref(), Some("image/png"));
    c.get_media(&media_url(&server, "emoji.slack-edge.com", "/edge"), max)
        .await
        .unwrap();
    c.get_media(
        &media_url(&server, "a.b.slack-files.com", "/slackfiles"),
        max,
    )
    .await
    .unwrap();
    c.get_media(&media_url(&server, "secure.gravatar.com", "/gravatar"), max)
        .await
        .unwrap();
    // Loopback is allowed because the API base is loopback.
    c.get_media(&format!("{}/loopback", server.uri()), max)
        .await
        .unwrap();

    let expected_cookie = format!("d={COOKIE}");
    for request in server.received_requests().await.unwrap() {
        assert_eq!(request.method.as_str(), "GET");
        let p = request.url.path();
        let slack = matches!(p, "/files" | "/edge" | "/slackfiles");
        assert_eq!(
            cookie_of(&request).as_deref(),
            slack.then_some(expected_cookie.as_str()),
            "{p}"
        );
        assert!(request.headers.get("authorization").is_none(), "{p}");
        assert!(!request.url.as_str().contains(TOKEN), "{p}");
        assert!(request.body.is_empty(), "{p}");
    }
}

#[tokio::test]
async fn get_media_allows_the_image_proxy_without_cookie() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/imgs"))
        .respond_with(bytes(b"proxied"))
        .expect(1)
        .mount(&server)
        .await;
    let c = media_client(&server);
    let url = media_url(&server, "slack-imgs.com", "/imgs?c=1&o1=ro&url=x");
    assert_eq!(c.get_media(&url, 1024).await.unwrap().bytes, b"proxied");
    let requests = server.received_requests().await.unwrap();
    assert!(cookie_of(&requests[0]).is_none());
    for host in [
        "slack-imgs.com.example",
        "evil-slack-imgs.com",
        "a.slack-imgs.com",
    ] {
        match c.get_media(&media_url(&server, host, "/imgs"), 1024).await {
            Err(MediaError::NotAllowed) => {}
            other => panic!("{host}: {other:?}"),
        }
    }
    assert!(slack_api::is_media_host("slack-imgs.com"));
    assert!(slack_api::is_media_host("files.slack.com"));
    assert!(!slack_api::is_media_host("example.com"));
}

#[tokio::test]
async fn get_media_rejects_foreign_host() {
    let server = MockServer::start().await;
    Mock::given(any())
        .respond_with(bytes(b"nope"))
        .expect(0)
        .mount(&server)
        .await;
    let c = media_client(&server);
    let port = server.address().port();
    let rejected = [
        media_url(&server, "evil.example.com", "/x"),
        media_url(&server, "slack.com.evil.example", "/x"),
        media_url(&server, "evilslack.com", "/x"),
        media_url(&server, "slack-edge.com.example", "/x"),
        media_url(&server, "gravatar.com", "/x"),
        media_url(&server, "www.gravatar.com", "/x"),
        media_url(&server, "wp.com", "/x"),
        media_url(&server, "i3.wp.com", "/x"),
        media_url(&server, "i0.wp.com.example", "/x"),
        format!("http://user:pass@files.slack.com:{port}/x"),
        format!("ftp://files.slack.com:{port}/x"),
        format!("http://10.0.0.1:{port}/x"),
        format!("http://127.0.0.2:{port}/x"),
        "not a url".to_owned(),
        "file:///etc/passwd".to_owned(),
    ];
    for url in &rejected {
        match c.get_media(url, 1024).await {
            Err(MediaError::NotAllowed) => {}
            other => panic!("{url}: {other:?}"),
        }
    }

    // A client for a real (https) workspace refuses plain http and loopback
    // before connecting.
    let remote = Client::new(
        Session::new(TOKEN, COOKIE),
        Url::parse("https://example-team.slack.com/api/").unwrap(),
        UA,
    );
    for url in [
        "http://files.slack.com/x".to_owned(),
        format!("https://127.0.0.1:{port}/x"),
        format!("https://localhost:{port}/x"),
        format!("https://[::1]:{port}/x"),
    ] {
        match remote.get_media(&url, 1024).await {
            Err(MediaError::NotAllowed) => {}
            other => panic!("{url}: {other:?}"),
        }
    }
}

#[tokio::test]
async fn get_media_follows_redirect_within_allowlist_only() {
    let server = MockServer::start().await;
    let edge = media_url(&server, "files-edge.slack-edge.com", "/hop2");
    let gravatar = media_url(&server, "secure.gravatar.com", "/avatar");
    let evil = media_url(&server, "evil.example.com", "/steal");
    Mock::given(path("/hop1"))
        .respond_with(redirect_to(&edge))
        .mount(&server)
        .await;
    Mock::given(path("/hop2"))
        .respond_with(redirect_to("/final"))
        .mount(&server)
        .await;
    Mock::given(path("/final"))
        .respond_with(bytes(b"final"))
        .mount(&server)
        .await;
    Mock::given(path("/to-gravatar"))
        .respond_with(redirect_to(&gravatar))
        .mount(&server)
        .await;
    // Slack's default avatar: gravatar answers with a 302 to its wp.com proxy.
    Mock::given(path("/avatar"))
        .respond_with(redirect_to(&media_url(&server, "i0.wp.com", "/wp")))
        .mount(&server)
        .await;
    Mock::given(path("/wp"))
        .respond_with(bytes(b"avatar"))
        .mount(&server)
        .await;
    Mock::given(path("/to-evil"))
        .respond_with(redirect_to(&evil))
        .mount(&server)
        .await;
    Mock::given(path("/steal"))
        .respond_with(bytes(b"stolen"))
        .expect(0)
        .mount(&server)
        .await;
    // r0 -> r1 -> r2 -> r3 -> final: four redirects, one too many.
    for n in 0..3 {
        Mock::given(path(format!("/r{n}").as_str()))
            .respond_with(redirect_to(&format!("/r{}", n + 1)))
            .mount(&server)
            .await;
    }
    Mock::given(path("/r3"))
        .respond_with(redirect_to("/final"))
        .mount(&server)
        .await;

    let c = media_client(&server);
    let files = |p: &str| media_url(&server, "files.slack.com", p);

    // Two redirects (absolute, then relative) within Slack hosts.
    let get = |p: &'static str| {
        let url = files(p);
        let c = c.clone();
        async move { c.get_media(&url, 1024).await.map(|m| m.bytes) }
    };
    assert_eq!(get("/hop1").await.unwrap(), b"final");
    // Three redirects is the most followed.
    assert_eq!(get("/r1").await.unwrap(), b"final");
    match get("/r0").await {
        Err(MediaError::TooManyRedirects) => {}
        other => panic!("{other:?}"),
    }
    // Into gravatar and on to wp.com: followed, without the cookie.
    assert_eq!(get("/to-gravatar").await.unwrap(), b"avatar");
    // Out of the allowlist: refused before any request.
    match get("/to-evil").await {
        Err(MediaError::NotAllowed) => {}
        other => panic!("{other:?}"),
    }

    let expected_cookie = format!("d={COOKIE}");
    for request in server.received_requests().await.unwrap() {
        let cookie = cookie_of(&request);
        match request.url.path() {
            "/avatar" | "/wp" => assert_eq!(cookie, None, "{}", request.url.path()),
            p => assert_eq!(cookie.as_deref(), Some(expected_cookie.as_str()), "{p}"),
        }
    }
}

/// Serves one chunked response (no content-length) of `total` bytes.
async fn chunked_server(total: usize) -> std::net::SocketAddr {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut buf = [0u8; 4096];
        let _ = socket.read(&mut buf).await;
        let head =
            "HTTP/1.1 200 OK\r\ncontent-type: image/png\r\ntransfer-encoding: chunked\r\n\r\n";
        if socket.write_all(head.as_bytes()).await.is_err() {
            return;
        }
        let chunk = vec![b'x'; 1000];
        let mut sent = 0;
        while sent < total {
            let n = chunk.len().min(total - sent);
            let frame = format!("{n:x}\r\n");
            if socket.write_all(frame.as_bytes()).await.is_err()
                || socket.write_all(&chunk[..n]).await.is_err()
                || socket.write_all(b"\r\n").await.is_err()
            {
                return;
            }
            sent += n;
        }
        let _ = socket.write_all(b"0\r\n\r\n").await;
    });
    addr
}

#[tokio::test]
async fn get_media_caps_size() {
    let server = MockServer::start().await;
    Mock::given(path("/big"))
        .respond_with(bytes(&[7u8; 2048]))
        .mount(&server)
        .await;
    let c = media_client(&server);
    let big = media_url(&server, "files.slack.com", "/big");

    // Refused by content-length.
    match c.get_media(&big, 2047).await {
        Err(MediaError::TooLarge { max_bytes: 2047 }) => {}
        other => panic!("{other:?}"),
    }
    // Exactly the cap is fine.
    assert_eq!(c.get_media(&big, 2048).await.unwrap().bytes.len(), 2048);

    // Without a content-length the body is capped while streaming.
    let addr = chunked_server(50_000).await;
    let streamed = media_client_to(&server, addr);
    let url = format!("http://files.slack.com:{}/stream", addr.port());
    match streamed.get_media(&url, 10_000).await {
        Err(MediaError::TooLarge { max_bytes: 10_000 }) => {}
        other => panic!("{other:?}"),
    }
    let addr = chunked_server(3_000).await;
    let streamed = media_client_to(&server, addr);
    let url = format!("http://files.slack.com:{}/stream", addr.port());
    let media = streamed.get_media(&url, 3_000).await.unwrap();
    assert_eq!(media.bytes.len(), 3_000);
}

#[tokio::test]
async fn get_media_error_hides_query_and_cookie() {
    const QUERY: &str = "secret-query-value";
    let server = MockServer::start().await;
    Mock::given(path("/missing"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;
    Mock::given(path("/big"))
        .respond_with(bytes(&[0u8; 100]))
        .mount(&server)
        .await;
    Mock::given(path("/loop"))
        .respond_with(redirect_to(&format!("/loop?t={QUERY}")))
        .mount(&server)
        .await;
    Mock::given(path("/no-location"))
        .respond_with(ResponseTemplate::new(302))
        .mount(&server)
        .await;
    let c = media_client(&server);
    let files = |p: &str| media_url(&server, "files.slack.com", &format!("{p}?t={QUERY}"));

    let closed_port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let closed: std::net::SocketAddr = format!("127.0.0.1:{closed_port}").parse().unwrap();
    let gone = media_client_to(&server, closed);

    let mut errors = vec![
        c.get_media(&files("/missing"), 1024).await.unwrap_err(),
        c.get_media(&files("/big"), 10).await.unwrap_err(),
        c.get_media(&files("/loop"), 1024).await.unwrap_err(),
        c.get_media(&files("/no-location"), 1024).await.unwrap_err(),
        c.get_media(
            &media_url(&server, "evil.example.com", &format!("/x?t={QUERY}")),
            1024,
        )
        .await
        .unwrap_err(),
    ];
    let transport = gone
        .get_media(
            &format!("http://files.slack.com:{closed_port}/x?t={QUERY}"),
            1024,
        )
        .await
        .unwrap_err();
    assert!(matches!(transport, MediaError::Http(_)), "{transport:?}");
    errors.push(transport);
    assert!(
        matches!(errors[0], MediaError::Status(404)),
        "{:?}",
        errors[0]
    );

    for e in &errors {
        let mut texts = vec![e.to_string(), format!("{e:?}")];
        let mut source = std::error::Error::source(e);
        while let Some(s) = source {
            texts.push(format!("{s} {s:?}"));
            source = s.source();
        }
        for text in texts {
            assert_clean("media error", &text);
            assert!(!text.contains(QUERY), "media error leaks the query: {text}");
            assert!(
                !text.contains("slack.com"),
                "media error leaks the URL: {text}"
            );
        }
    }
}
