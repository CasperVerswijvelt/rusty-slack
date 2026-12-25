//! Transport failures, uploads and the gateway recorder.

use super::*;

#[tokio::test]
async fn transport_failures_carry_no_url_or_secret() {
    // A closed local port: the request fails in transport.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    drop(listener);
    let base = Url::parse(&format!("http://{addr}/api/?secret=QUERYSECRET")).unwrap();
    let c = Client::new(Session::new(TOKEN, COOKIE), base, "test/1.0");
    let e = c.raw("team.info", &[]).await.unwrap_err();
    let out = api_failure(e).to_json().to_string();
    assert!(out.contains("http_error"), "{out}");
    for leak in [
        "127.0.0.1",
        &addr.port().to_string(),
        "QUERYSECRET",
        "team.info",
        TOKEN,
        COOKIE,
    ] {
        assert!(!out.contains(leak), "{leak} in {out}");
    }
}

#[tokio::test]
async fn upload_posts_to_the_self_dm_with_a_prefixed_comment() {
    let s = server().await;
    // The upload calls share the runner's retry: one rate limit is waited out.
    Mock::given(path("/api/files.getUploadURLExternal"))
        .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "1"))
        .up_to_n_times(1)
        .mount(&s)
        .await;
    Mock::given(path("/api/files.getUploadURLExternal"))
        .respond_with(ok(json!({"ok": true, "file_id": "F0FILE1234",
            "upload_url": format!("{}/upload/v1/abc", s.uri())})))
        .mount(&s)
        .await;
    Mock::given(method("POST"))
        .and(path("/upload/v1/abc"))
        .respond_with(ResponseTemplate::new(200))
        .mount(&s)
        .await;
    Mock::given(path("/api/files.completeUploadExternal"))
        .respond_with(ok(json!({"ok": true, "files": [{"id": "F0FILE1234"}]})))
        .mount(&s)
        .await;
    let (_tmp, mut r) = runner(&s);
    r.step(&step(
        Mode::SelfDm,
        "files.upload",
        json!({"content": "hi", "initial_comment": "a file", "filename": "a.txt"}),
    ))
    .await
    .unwrap();
    let slots = calls(&s, "files.getUploadURLExternal").await;
    assert_eq!(slots.len(), 2);
    let slot = &slots[1];
    assert_eq!(
        field(slot, "filename").as_deref(),
        Some("rusty-slack-test-a.txt")
    );
    let done = &calls(&s, "files.completeUploadExternal").await[0];
    assert_eq!(field(done, "channel_id").as_deref(), Some(DM));
    assert_eq!(
        field(done, "initial_comment").as_deref(),
        Some("[rusty-slack test] a file")
    );
}

/// The gateway keeps the pace lock through its handshake and releases it once connected, not
/// at the end of the recording.
#[tokio::test]
async fn gateway_holds_the_lock_through_the_handshake() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let handshake_delay = Duration::from_millis(300);
    let server = tokio::spawn(async move {
        let (tcp, _) = listener.accept().await.unwrap();
        tokio::time::sleep(handshake_delay).await;
        let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
        while let Some(Ok(_)) = ws.next().await {}
    });
    let (_tmp, dir) = pace_dir();
    let a = Pacer::new(&dir).with_gap(Duration::ZERO);
    let b = Pacer::new(&dir).with_gap(Duration::ZERO);
    let rec = Recording {
        base: Url::parse(&format!("ws://{addr}/")).unwrap(),
        team_id: "T0TEAM1234".into(),
        duration: Duration::from_millis(1500),
        ping_every: Duration::from_secs(10),
        only_channel: None,
        user_agent: "test/1.0".into(),
    };
    let start = Instant::now();
    let admitted = a.admit(later()).await.unwrap();
    let recording = tokio::spawn(async move {
        let out = record(
            &Session::new(TOKEN, COOKIE),
            &rec,
            &Redactor::new(b"s"),
            Some(admitted),
        )
        .await;
        (out, start.elapsed())
    });
    let _guard = b.admit(later()).await.unwrap();
    let b_admitted = start.elapsed();
    let (out, ended) = recording.await.unwrap();
    server.await.unwrap();
    assert_eq!(out["ok"], true);
    assert!(
        b_admitted >= handshake_delay,
        "admitted at {b_admitted:?}, during the handshake"
    );
    assert!(
        b_admitted < ended,
        "admitted at {b_admitted:?}, after the recording"
    );
}

/// The gateway recorder sends only pings, keeps self-DM events with `--self-only` and redacts.
#[tokio::test]
async fn gateway_sends_only_pings_and_redacts_events() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (tcp, _) = listener.accept().await.unwrap();
        let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
        for e in [
            json!({"type": "hello"}),
            json!({"type": "message", "channel": "C0OTHER123", "text": "other secret", "ts": "1700000001.000100"}),
            json!({"type": "message", "channel": DM, "text": "[rusty-slack test] live", "ts": "1700000002.000100"}),
            json!({"type": "reaction_added", "item": {"channel": DM, "ts": "1700000002.000100"}, "reaction": "wave"}),
        ] {
            ws.send(Frame::text(e.to_string())).await.unwrap();
        }
        let mut received = Vec::new();
        while let Some(Ok(frame)) = ws.next().await {
            if let Frame::Text(t) = frame {
                received.push(serde_json::from_str::<Value>(&t).unwrap());
            }
        }
        received
    });
    let rec = Recording {
        base: Url::parse(&format!("ws://{addr}/")).unwrap(),
        team_id: "T0TEAM1234".into(),
        duration: Duration::from_millis(400),
        ping_every: Duration::from_millis(100),
        only_channel: Some(DM.into()),
        user_agent: "test/1.0".into(),
    };
    let out = record(
        &Session::new(TOKEN, COOKIE),
        &rec,
        &Redactor::new(b"s"),
        None,
    )
    .await;
    let sent = server.await.unwrap();
    assert!(!sent.is_empty());
    assert!(sent.iter().all(|f| f["type"] == "ping"), "{sent:?}");
    assert_eq!(out["ok"], true);
    assert_eq!(out["counts"], json!({"message": 1, "reaction_added": 1}));
    assert_eq!(out["skipped_other_channels"], 2);
    assert_eq!(out["events"][0]["text"], "[rusty-slack test] live");
    let text = out.to_string();
    for leak in ["other secret", DM, "wave", TOKEN] {
        assert!(!text.contains(leak), "{leak} in {text}");
    }
}
