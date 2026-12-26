//! File upload: `files.getUploadURLExternal`, the raw POST to the upload URL and
//! `files.completeUploadExternal`, against a local `wiremock` server. No network.

mod common;

use std::sync::{Arc, Mutex};

use common::{client, field, json_field, ok_body, requests};
use slack_api::{Error, FilesShare, UploadSlot};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const UPLOAD_PATH: &str = "/upload/v1/ABC123";
const SIGNATURE: &str = "sigSECRETvalue";

async fn mount(server: &MockServer, api_method: &str, response: ResponseTemplate) {
    Mock::given(path(format!("/api/{api_method}")))
        .respond_with(response)
        .mount(server)
        .await;
}

async fn mount_upload(server: &MockServer, response: ResponseTemplate) {
    Mock::given(method("POST"))
        .and(path(UPLOAD_PATH))
        .respond_with(response)
        .mount(server)
        .await;
}

/// A slot pointing at the mock server, with a signature in the query as Slack's has.
fn slot(server: &MockServer) -> UploadSlot {
    UploadSlot {
        upload_url: format!("{}{UPLOAD_PATH}?sig={SIGNATURE}", server.uri()),
        file_id: "F0UPLOAD1".into(),
    }
}

fn payload(len: usize) -> Vec<u8> {
    (0..len).map(|i| (i % 251) as u8).collect()
}

async fn upload_requests(server: &MockServer) -> Vec<wiremock::Request> {
    server
        .received_requests()
        .await
        .unwrap()
        .into_iter()
        .filter(|r| r.url.path() == UPLOAD_PATH)
        .collect()
}

#[tokio::test]
async fn get_upload_url_sends_filename_and_length() {
    let server = MockServer::start().await;
    mount(
        &server,
        "files.getUploadURLExternal",
        ok_body(
            r#"{"ok":true,"upload_url":"https://files.slack.com/upload/v1/ABC123","file_id":"F0UPLOAD1"}"#,
        ),
    )
    .await;

    let slot = client(&server)
        .get_upload_url("report final.pdf", 12345, None)
        .await
        .unwrap();
    assert_eq!(slot.upload_url, "https://files.slack.com/upload/v1/ABC123");
    assert_eq!(slot.file_id, "F0UPLOAD1");

    let sent = requests(&server, "files.getUploadURLExternal").await;
    assert_eq!(sent.len(), 1);
    assert_eq!(
        field(&sent[0], "filename").as_deref(),
        Some("report final.pdf")
    );
    assert_eq!(field(&sent[0], "length").as_deref(), Some("12345"));
    assert_eq!(field(&sent[0], "alt_txt"), None);
}

#[tokio::test]
async fn get_upload_url_sends_the_description() {
    let server = MockServer::start().await;
    let slot = r#"{"ok":true,"upload_url":"https://files.slack.com/upload/v1/ABC123","file_id":"F0UPLOAD1"}"#;
    mount(&server, "files.getUploadURLExternal", ok_body(slot)).await;
    let alt = "Caf\u{e9} & bar, 50% \u{1f30a}";
    let c = client(&server);
    c.get_upload_url("a.png", 3, Some(alt)).await.unwrap();
    let sent = requests(&server, "files.getUploadURLExternal").await;
    assert_eq!(field(&sent[0], "alt_txt").as_deref(), Some(alt));
}

#[tokio::test]
async fn snippet_upload_url_sends_its_type_only_when_given() {
    let server = MockServer::start().await;
    let slot = r#"{"ok":true,"upload_url":"https://files.slack.com/upload/v1/ABC123","file_id":"F0UPLOAD1"}"#;
    mount(&server, "files.getUploadURLExternal", ok_body(slot)).await;
    let c = client(&server);
    for kind in [Some("python"), None] {
        let slot = c.get_snippet_upload_url("a.py", 12, kind).await.unwrap();
        assert_eq!(slot.file_id, "F0UPLOAD1");
    }
    let sent = requests(&server, "files.getUploadURLExternal").await;
    for (r, kind) in sent.iter().zip([Some("python"), None]) {
        assert_eq!(field(r, "filename").as_deref(), Some("a.py"));
        assert_eq!(field(r, "length").as_deref(), Some("12"));
        assert_eq!(field(r, "snippet_type").as_deref(), kind);
    }
}

#[tokio::test]
async fn snippet_refusals_are_told_apart() {
    for code in ["unknown_snippet_type", "snippet_too_large"] {
        let server = MockServer::start().await;
        let body = format!(r#"{{"ok":false,"error":"{code}"}}"#);
        mount(&server, "files.getUploadURLExternal", ok_body(&body)).await;
        let c = client(&server);
        let r = c.get_snippet_upload_url("a.py", 12, Some("python"));
        let e = r.await.unwrap_err();
        assert_eq!(e.code(), Some(code));
        assert!(!e.may_have_run());
    }
}

#[tokio::test]
async fn upload_posts_raw_bytes_without_token_or_cookie() {
    let server = MockServer::start().await;
    mount_upload(
        &server,
        ResponseTemplate::new(200).set_body_string("OK - 3000"),
    )
    .await;
    let body = payload(3000);

    client(&server)
        .upload_bytes(
            &slot(&server),
            std::io::Cursor::new(body.clone()),
            body.len() as u64,
            |_| {},
        )
        .await
        .unwrap();

    let sent = upload_requests(&server).await;
    assert_eq!(sent.len(), 1);
    let r = &sent[0];
    assert_eq!(r.body, body);
    assert_eq!(
        r.url.query(),
        Some(format!("sig={SIGNATURE}").as_str()),
        "URL used as returned"
    );
    assert!(r.headers.get("cookie").is_none(), "no cookie");
    assert!(r.headers.get("authorization").is_none(), "no bearer token");
    assert_eq!(
        r.headers.get("content-type").unwrap(),
        "application/octet-stream"
    );
    assert_eq!(r.headers.get("content-length").unwrap(), "3000");
    assert!(r.headers.get("transfer-encoding").is_none(), "not chunked");
    let as_text = String::from_utf8_lossy(&r.body);
    assert!(!as_text.contains("xoxc"), "no token in the body");
    assert!(!r.url.as_str().contains("token"), "no token in the URL");
}

#[tokio::test]
async fn upload_reports_progress_up_to_length() {
    let server = MockServer::start().await;
    mount_upload(&server, ResponseTemplate::new(200).set_body_string("OK")).await;
    let len = 300_000;
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = seen.clone();

    client(&server)
        .upload_bytes(
            &slot(&server),
            std::io::Cursor::new(payload(len)),
            len as u64,
            move |n| sink.lock().unwrap().push(n),
        )
        .await
        .unwrap();

    let seen = seen.lock().unwrap().clone();
    assert!(seen.len() > 1, "several progress steps: {seen:?}");
    assert!(seen.windows(2).all(|w| w[0] < w[1]), "increasing: {seen:?}");
    assert_eq!(seen.last().copied(), Some(len as u64));
    assert_eq!(upload_requests(&server).await[0].body.len(), len);
}

#[tokio::test]
async fn upload_refuses_a_non_slack_host() {
    let server = MockServer::start().await;
    mount_upload(&server, ResponseTemplate::new(200)).await;
    let c = client(&server);

    for url in [
        "https://evil.example.com/upload/v1/ABC123",
        "https://files.slack.com.evil.example/upload/v1/ABC123",
        "https://slack.com/upload/v1/ABC123",
        "http://files.slack.com/upload/v1/ABC123",
        "https://user:pw@files.slack.com/upload/v1/ABC123",
        "ftp://files.slack.com/upload",
        "not a url",
    ] {
        let slot = UploadSlot {
            upload_url: url.into(),
            file_id: "F0UPLOAD1".into(),
        };
        let r = c
            .upload_bytes(&slot, std::io::Cursor::new(vec![1, 2, 3]), 3, |_| {})
            .await;
        assert!(matches!(r, Err(Error::Unsupported)), "{url}: {r:?}");
    }
    assert!(upload_requests(&server).await.is_empty());
}

#[tokio::test]
async fn upload_error_does_not_leak_url_query() {
    let server = MockServer::start().await;
    mount_upload(&server, ResponseTemplate::new(500).set_body_string("nope")).await;
    let c = client(&server);

    let err = c
        .upload_bytes(
            &slot(&server),
            std::io::Cursor::new(vec![7; 10]),
            10,
            |_| {},
        )
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Status(500)), "{err:?}");
    for text in [err.to_string(), format!("{err:?}")] {
        assert!(!text.contains(SIGNATURE), "{text}");
    }

    // A transport failure: nothing listens on port 1.
    let dead = UploadSlot {
        upload_url: format!("http://127.0.0.1:1{UPLOAD_PATH}?sig={SIGNATURE}"),
        file_id: "F0UPLOAD1".into(),
    };
    let err = c
        .upload_bytes(&dead, std::io::Cursor::new(vec![7; 10]), 10, |_| {})
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Http(_)), "{err:?}");
    for text in [err.to_string(), format!("{err:?}")] {
        assert!(!text.contains(SIGNATURE), "{text}");
        assert!(!text.contains("sig="), "{text}");
    }

    // A reader shorter than the announced length fails, without the URL either.
    let err = c
        .upload_bytes(&slot(&server), std::io::Cursor::new(vec![7; 4]), 10, |_| {})
        .await
        .unwrap_err();
    for text in [err.to_string(), format!("{err:?}")] {
        assert!(!text.contains(SIGNATURE), "{text}");
    }
}

#[tokio::test]
async fn complete_upload_sends_files_json_channel_thread_and_comment() {
    let server = MockServer::start().await;
    mount(
        &server,
        "files.completeUploadExternal",
        ok_body(
            r#"{"ok":true,"files":[{"id":"F0A","title":"a.png"},{"id":"F0B","title":"b.pdf"}]}"#,
        ),
    )
    .await;
    let c = client(&server);

    let done = c
        .complete_upload(
            &[
                ("F0A".into(), "a.png".into()),
                ("F0B".into(), "b.pdf".into()),
            ],
            Some("C0GENERAL"),
            Some("1700000100.000100"),
            Some("two files *here*"),
        )
        .await
        .unwrap();
    assert_eq!(done.files.len(), 2);
    assert_eq!(done.files[0].id, "F0A");
    assert_eq!(done.message_ts, None);

    c.complete_upload(
        &[("F0C".into(), "c.txt".into())],
        Some("C0GENERAL"),
        None,
        None,
    )
    .await
    .unwrap();

    let sent = requests(&server, "files.completeUploadExternal").await;
    assert_eq!(sent.len(), 2);
    assert_eq!(
        json_field(&sent[0], "files"),
        serde_json::json!([{"id":"F0A","title":"a.png"},{"id":"F0B","title":"b.pdf"}])
    );
    assert_eq!(field(&sent[0], "channel_id").as_deref(), Some("C0GENERAL"));
    assert_eq!(
        field(&sent[0], "thread_ts").as_deref(),
        Some("1700000100.000100")
    );
    assert_eq!(
        field(&sent[0], "initial_comment").as_deref(),
        Some("two files *here*")
    );
    assert_eq!(field(&sent[1], "thread_ts"), None);
    assert_eq!(field(&sent[1], "initial_comment"), None);
    assert_eq!(field(&sent[1], "channel_id").as_deref(), Some("C0GENERAL"));
}

#[tokio::test]
async fn complete_upload_reads_message_ts_from_shares() {
    let server = MockServer::start().await;
    // A real answer's shape (fake ids): full file objects, the share under the channel. The
    // second file is malformed and is dropped without failing the call.
    mount(
        &server,
        "files.completeUploadExternal",
        ok_body(
            r#"{"ok":true,"files":[
                {"id":"F0A","name":"a.png","title":"a.png","mimetype":"image/png","size":1234,
                 "shares":{"public":{"C0OTHER":[{"ts":"1700000000.000001"}],
                                     "C0GENERAL":[{"ts":"1700000200.000200","thread_ts":"1700000100.000100"}]}}},
                {"id":7}
            ]}"#,
        ),
    )
    .await;

    let done = client(&server)
        .complete_upload(
            &[("F0A".into(), "a.png".into())],
            Some("C0GENERAL"),
            None,
            None,
        )
        .await
        .unwrap();
    assert_eq!(done.files.len(), 1);
    assert_eq!(done.files[0].size, Some(1234));
    assert_eq!(done.message_ts.as_deref(), Some("1700000200.000200"));

    // Private channels share under `private`.
    server.reset().await;
    mount(
        &server,
        "files.completeUploadExternal",
        ok_body(
            r#"{"ok":true,"files":[{"id":"F0A","shares":{"private":{"G0PRIV":[{"ts":"1700000300.000300"}]}}}]}"#,
        ),
    )
    .await;
    let done = client(&server)
        .complete_upload(
            &[("F0A".into(), "a.png".into())],
            Some("G0PRIV"),
            None,
            None,
        )
        .await
        .unwrap();
    assert_eq!(done.message_ts.as_deref(), Some("1700000300.000300"));
}

#[tokio::test]
async fn upload_fails_when_the_reader_has_more_than_the_length() {
    let server = MockServer::start().await;
    mount_upload(&server, ResponseTemplate::new(200).set_body_string("OK")).await;
    let r = client(&server)
        .upload_bytes(
            &slot(&server),
            std::io::Cursor::new(payload(1010)),
            1000,
            |_| {},
        )
        .await;
    assert!(r.is_err(), "{r:?}");
}

#[tokio::test]
async fn complete_upload_without_channel() {
    let server = MockServer::start().await;
    mount(
        &server,
        "files.completeUploadExternal",
        ok_body(
            r#"{"ok":true,"files":[{"id":"F0A","title":"a.png","shares":{"public":{"C0X":[{"ts":"1.1"}]}}}]}"#,
        ),
    )
    .await;
    let done = client(&server)
        .complete_upload(&[("F0A".into(), "a.png".into())], None, None, None)
        .await
        .unwrap();
    assert_eq!(done.files.len(), 1);
    assert_eq!(done.message_ts, None);
    let sent = requests(&server, "files.completeUploadExternal").await;
    assert_eq!(field(&sent[0], "channel_id"), None);
    assert_eq!(field(&sent[0], "channels"), None);
    assert_eq!(field(&sent[0], "thread_ts"), None);
}

#[tokio::test]
async fn files_share_sends_ids_channel_thread_and_broadcast() {
    let server = MockServer::start().await;
    mount(
        &server,
        "files.share",
        ok_body(r#"{"ok":true,"file_msg_ts":"1700000400.000400"}"#),
    )
    .await;
    let c = client(&server);
    let ts = c
        .files_share(FilesShare {
            files: vec!["F0A".into(), "F0B".into()],
            channel: "C0GENERAL".into(),
            thread_ts: Some("1700000100.000100".into()),
            broadcast: true,
            comment: "two *files*".into(),
            client_msg_id: "6f1e2d3c-0000-4000-8000-000000000001".into(),
        })
        .await
        .unwrap();
    assert_eq!(ts, "1700000400.000400");

    let sent = requests(&server, "files.share").await;
    let f = |k| field(&sent[0], k);
    assert_eq!(f("files").as_deref(), Some("F0A,F0B"));
    assert_eq!(f("channel").as_deref(), Some("C0GENERAL"));
    assert_eq!(f("thread_ts").as_deref(), Some("1700000100.000100"));
    assert_eq!(f("broadcast").as_deref(), Some("true"));
    assert_eq!(f("comment").as_deref(), Some("two *files*"));
    assert_eq!(f("blocks").as_deref(), Some("[]"));
    assert_eq!(f("resharing_aware").as_deref(), Some("true"));
    assert_eq!(
        f("client_msg_id").as_deref(),
        Some("6f1e2d3c-0000-4000-8000-000000000001")
    );

    // Lenient: `ts` when there is no `file_msg_ts`, empty when neither.
    server.reset().await;
    mount(&server, "files.share", ok_body(r#"{"ok":true,"ts":"1.2"}"#)).await;
    let args = FilesShare {
        files: vec!["F0A".into()],
        channel: "C0GENERAL".into(),
        ..Default::default()
    };
    assert_eq!(c.files_share(args.clone()).await.unwrap(), "1.2");
    server.reset().await;
    mount(&server, "files.share", ok_body(r#"{"ok":true}"#)).await;
    assert_eq!(c.files_share(args).await.unwrap(), "");
    let sent = requests(&server, "files.share").await;
    assert_eq!(field(&sent[0], "broadcast").as_deref(), Some("false"));
    assert_eq!(field(&sent[0], "thread_ts"), None);
}

#[tokio::test]
async fn files_delete_sends_the_id() {
    let server = MockServer::start().await;
    mount(&server, "files.delete", ok_body(r#"{"ok":true}"#)).await;
    client(&server).files_delete("F0A").await.unwrap();
    let sent = requests(&server, "files.delete").await;
    assert_eq!(field(&sent[0], "file").as_deref(), Some("F0A"));
}
