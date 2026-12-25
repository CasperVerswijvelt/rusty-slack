//! `edge-pictures`: counts from the edge people search, and nothing else from it.

use super::*;
use slack_live::pictures::Letter;

const EDGE: &str = "/cache/E0GRID1234/users/search";

fn letter() -> Letter {
    Letter::parse("q").unwrap()
}

/// Everything in the replies that must not come out.
const PRIVATE: [&str; 13] = [
    "U0",
    "D0SELF",
    "T0TEAM",
    "E0GRID",
    "Zelda",
    "zelda",
    "avatars",
    "https",
    "0a1b2c",
    "secret_key",
    "127.0.0.1",
    TOKEN,
    COOKIE,
];

fn assert_clean(out: &str) {
    for leak in PRIVATE {
        assert!(!out.contains(leak), "{leak} in {out}");
    }
}

fn user(n: usize, profile: Value) -> Value {
    json!({"id": format!("U0PERSON{n}"), "name": "zelda", "real_name": "Zelda Invented",
        "secret_key": "x", "profile": profile})
}

fn full(n: usize) -> Value {
    let url = |px: u32| format!("https://avatars.slack-edge.com/U0PERSON{n}_{px}.png");
    user(
        n,
        json!({"real_name": "Zelda Invented", "avatar_hash": "0a1b2c",
        "image_48": url(48), "image_72": url(72), "image_192": url(192)}),
    )
}

/// The usual server plus `client.userBoot` on Grid and `users.info`, and its edge runner.
async fn edge_server(search: ResponseTemplate) -> MockServer {
    let s = server().await;
    let boot = json!({"ok": true, "self": {"id": ME, "name": "zelda"},
        "team": {"id": "T0TEAM1234", "name": "Zelda Inc", "enterprise_id": "E0GRID1234"},
        "channels": [{"id": "C0PUBLIC12", "name": "general"}],
        "ims": [{"id": "D0OTHER123", "user": "U0PERSON1"}, {"id": DM, "user": ME}]});
    Mock::given(path("/api/client.userBoot"))
        .respond_with(ok(boot))
        .mount(&s)
        .await;
    Mock::given(path("/api/users.info"))
        .respond_with(ok(json!({"ok": true, "user": full(0)})))
        .mount(&s)
        .await;
    Mock::given(path(EDGE)).respond_with(search).mount(&s).await;
    s
}

fn edge_runner(s: &MockServer, pacer: Pacer) -> Runner {
    let c = client(s).with_edge_base(Url::parse(&format!("{}/", s.uri())).unwrap());
    Runner::new(c, Redactor::new(b"test-salt"), pacer)
}

fn pacer() -> (tempfile::TempDir, Pacer) {
    let (tmp, dir) = pace_dir();
    (tmp, Pacer::new(dir).with_gap(Duration::ZERO))
}

async fn edge_requests(s: &MockServer) -> Vec<Request> {
    let all = s.received_requests().await.unwrap();
    all.into_iter()
        .filter(|r| r.url.path().starts_with("/cache/"))
        .collect()
}

#[tokio::test]
async fn picture_fields_are_counted_and_nothing_else_is_printed() {
    let gone = {
        let mut u = user(
            3,
            json!({"image_48": "", "image_72": null, "avatar_hash": "0a1b2c"}),
        );
        u["deleted"] = json!(true);
        u
    };
    let bot = {
        let mut u = user(4, Value::Null);
        u["is_bot"] = json!(true);
        u
    };
    let n = |users, profile, i48, i72, i192, hash, no_avatar, no_avatar_hash, deleted, bots| {
        json!({"users": users, "with_profile": profile, "with_image_48": i48,
            "with_image_72": i72, "with_image_192": i192, "with_avatar_hash": hash,
            "refused_image_48": 0, "refused_image_72": 0, "refused_image_192": 0,
            "no_avatar": no_avatar, "no_avatar_with_hash": no_avatar_hash,
            "deleted": deleted, "bots": bots})
    };
    for (results, expected) in [
        (json!([full(1), full(2)]), n(2, 2, 2, 2, 2, 2, 0, 0, 0, 0)),
        (
            json!([
                full(1),
                user(2, json!({"image_72": "https://avatars.slack-edge.com/2"})),
                gone,
                bot
            ]),
            n(4, 3, 1, 2, 1, 2, 1, 0, 1, 1),
        ),
        (
            json!([
                user(1, json!({"real_name": "Zelda Invented"})),
                user(2, json!({}))
            ]),
            n(2, 2, 0, 0, 0, 0, 2, 0, 0, 0),
        ),
        // No avatar as the app reads it: `image_48` is enough, and an entry it cannot read is
        // never stored.
        (
            json!([
                user(1, json!({"image_48": "https://avatars.slack-edge.com/1", "avatar_hash": "0a1b2c"})),
                user(2, json!({"image_48": "", "image_72": "", "avatar_hash": "0a1b2c"})),
                user(3, json!({"image_192": "https://avatars.slack-edge.com/3", "avatar_hash": ""})),
                {"id": 7, "profile": {"avatar_hash": "0a1b2c"}}
            ]),
            n(4, 4, 1, 0, 1, 3, 2, 1, 0, 0),
        ),
        (json!([]), n(0, 0, 0, 0, 0, 0, 0, 0, 0, 0)),
    ] {
        let s = edge_server(ok(json!({"ok": true, "results": results}))).await;
        let (_tmp, p) = pacer();
        let out = edge_runner(&s, p.clone())
            .edge_pictures(&letter())
            .await
            .unwrap();
        assert_eq!(
            out,
            json!({"ok": true, "edge_users_search": expected,
                "users_info_me": n(1, 1, 1, 1, 1, 1, 0, 0, 0, 0)})
        );
        assert_clean(&out.to_string());
        // auth.test, client.userBoot, the search and users.info: all paced and budgeted.
        assert_eq!(p.count_today(), 4);
        assert_eq!(s.received_requests().await.unwrap().len(), 4);
    }
}

/// `users.info` gets the same two counts, so a hash without a URL shows there too.
#[tokio::test]
async fn the_signed_in_user_without_an_avatar_is_counted() {
    let s = edge_server(ok(json!({"ok": true, "results": [full(1)]}))).await;
    Mock::given(path("/api/users.info"))
        .respond_with(ok(
            json!({"ok": true, "user": user(0, json!({"avatar_hash": "0a1b2c"}))}),
        ))
        .with_priority(1)
        .mount(&s)
        .await;
    let (_tmp, paced) = pacer();
    let out = edge_runner(&s, paced)
        .edge_pictures(&letter())
        .await
        .unwrap();
    for (part, count) in [("edge_users_search", 0), ("users_info_me", 1)] {
        assert_eq!(out[part]["no_avatar"], count, "{part}");
        assert_eq!(out[part]["no_avatar_with_hash"], count, "{part}");
    }
    assert_clean(&out.to_string());
}

/// The app's own media rule decides, per size; the host never prints.
#[tokio::test]
async fn urls_the_app_would_not_load_are_counted_per_size() {
    let results = json!([
        full(1),
        user(
            2,
            json!({"image_48": "https://zelda.example/a.png",
            "image_72": "https://zelda.example/b.png", "image_192": "https://secure.gravatar.com/c"})
        ),
        user(
            3,
            json!({"image_72": "http://avatars.slack-edge.com/d.png", "image_192": ""})
        ),
        user(4, json!({"image_72": "zelda, not a url"})),
    ]);
    let s = edge_server(ok(json!({"ok": true, "results": results}))).await;
    let (_tmp, paced) = pacer();
    let out = edge_runner(&s, paced)
        .edge_pictures(&letter())
        .await
        .unwrap();
    let search = &out["edge_users_search"];
    assert_eq!(search["with_image_72"], 4);
    assert_eq!(search["refused_image_48"], 1);
    // Plain http passes here: the mock API base is loopback. A real client refuses it.
    assert_eq!(search["refused_image_72"], 2);
    assert_eq!(search["refused_image_192"], 0);
    assert_eq!(out["users_info_me"]["refused_image_72"], 0);
    assert_clean(&out.to_string());
    // Nothing was downloaded.
    assert_eq!(s.received_requests().await.unwrap().len(), 4);
}

/// The request is the app's: same path, headers and body, page size included.
#[tokio::test]
async fn the_search_is_the_apps_own_request() {
    let s = edge_server(ok(json!({"ok": true, "results": []}))).await;
    let (_tmp, paced) = pacer();
    edge_runner(&s, paced)
        .edge_pictures(&letter())
        .await
        .unwrap();
    client(&s)
        .with_edge_base(Url::parse(&format!("{}/", s.uri())).unwrap())
        .edge_users_search("E0GRID1234", "q", 25, Some(DM))
        .await
        .unwrap();
    let sent = edge_requests(&s).await;
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0].url, sent[1].url);
    assert_eq!(sent[0].headers, sent[1].headers);
    assert_eq!(sent[0].body, sent[1].body);
}

#[tokio::test]
async fn failures_print_a_code_only() {
    let private = json!({"ok": false, "error": "not_allowed", "results": [full(1)],
        "detail": "Zelda Invented", "echo": TOKEN});
    for (reply, code) in [
        (ok(private.clone()), "not_allowed"),
        (
            ResponseTemplate::new(500).set_body_json(&private),
            "http_status_500",
        ),
        (
            ResponseTemplate::new(403).set_body_json(&private),
            "http_status_403",
        ),
        (
            ResponseTemplate::new(200).set_body_string(format!("Zelda {TOKEN}")),
            "reply_not_json",
        ),
        (
            ok(json!({"ok": true, "results": {"zelda": full(1)}})),
            "reply_not_json",
        ),
    ] {
        let s = edge_server(reply).await;
        let (_tmp, paced) = pacer();
        let f = edge_runner(&s, paced)
            .edge_pictures(&letter())
            .await
            .unwrap_err();
        assert_eq!(f.to_json(), json!({"ok": false, "error": code}));
        assert_clean(&format!("{f:?}"));
        assert_eq!(edge_requests(&s).await.len(), 1);
    }
}

/// A redirect is an error by its status, even with a body that reads as an answer.
#[tokio::test]
async fn a_redirect_is_not_followed() {
    let other = MockServer::start().await;
    Mock::given(path("/elsewhere"))
        .respond_with(ok(json!({"ok": true, "results": [full(1)]})))
        .mount(&other)
        .await;
    for status in [302, 307, 308] {
        let reply = ResponseTemplate::new(status)
            .insert_header("Location", format!("{}/elsewhere", other.uri()))
            .set_body_json(json!({"ok": true, "results": [full(1)]}));
        let s = edge_server(reply).await;
        let (_tmp, paced) = pacer();
        let r = edge_runner(&s, paced).edge_pictures(&letter()).await;
        assert_eq!(api_error(r), format!("http_status_{status}"));
        assert_eq!(edge_requests(&s).await.len(), 1);
    }
    assert!(other.received_requests().await.unwrap().is_empty());
}

/// A client goes to Slack's edge host unless the test seam says otherwise, and refuses any other
/// host before a request.
#[tokio::test]
async fn another_edge_host_is_refused() {
    let s = edge_server(ok(json!({"ok": true, "results": []}))).await;
    assert!(format!("{:?}", client(&s)).contains(r#"edge_base: "https://edgeapi.slack.com/""#));
    for base in [
        "http://edgeapi.slack.com/",
        "https://edgeapi.slack.com.evil.example/",
    ] {
        let c = client(&s).with_edge_base(Url::parse(base).unwrap());
        let (_tmp, paced) = pacer();
        let mut r = Runner::new(c, Redactor::new(b"test-salt"), paced);
        assert_eq!(api_error(r.edge_pictures(&letter()).await), "unsupported");
    }
    assert!(edge_requests(&s).await.is_empty());
}
