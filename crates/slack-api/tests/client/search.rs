use slack_api::{EmojiValue, Error, MediaError, SearchSort};
use wiremock::matchers::{body_string_contains, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use crate::support::*;

#[tokio::test]
async fn emoji_list_parses_urls_and_aliases() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/emoji.list"))
        .and(body_string_contains(format!("token={TOKEN}").as_str()))
        .respond_with(ok_json("emoji_list.json"))
        .expect(1)
        .mount(&server)
        .await;

    let list = client(&server).emoji_list().await.unwrap();
    assert_eq!(list.emoji.len(), 4);
    assert_eq!(
        list.emoji["party-blob"],
        EmojiValue::Url(
            "https://emoji.slack-edge.com/T0EXAMPLE/party-blob/0123abcd.gif".to_owned()
        )
    );
    assert!(matches!(&list.emoji["ship-it"], EmojiValue::Url(u) if u.ends_with(".png")));
    assert_eq!(
        list.emoji["blob-dance"],
        EmojiValue::Alias("party-blob".to_owned())
    );
    assert_eq!(list.emoji["yes"], EmojiValue::Alias("+1".to_owned()));
}

#[tokio::test]
async fn history_parses_files() {
    let server = MockServer::start().await;
    Mock::given(path("/api/conversations.history"))
        .respond_with(ok_json("history_files.json"))
        .mount(&server)
        .await;

    let page = client(&server)
        .conversation_history("C0DESIGN", 10, None)
        .await
        .unwrap();
    let files = page.messages[0].files.as_ref().unwrap();
    // Tombstones (with an id) and id-less entries are dropped. One past the plan's limit stays.
    let ids: Vec<&str> = files.iter().map(|f| f.id.as_str()).collect();
    assert_eq!(ids, ["F0IMAGE", "F0PDF", "F0OLD"]);

    let image = &files[0];
    let url = |u: &Option<String>| u.as_deref().unwrap().to_owned();
    assert_eq!(
        image.alt_txt.as_deref(),
        Some("The settings page with the sidebar open")
    );
    assert!(url(&image.url_private).ends_with("/mockup.png"));
    assert!(url(&image.url_private_download).ends_with("/download/mockup.png"));
    assert!(url(&image.thumb_480).ends_with("_480.png"));
    assert_eq!(
        (image.thumb_480_w, image.thumb_480_h),
        (Some(480), Some(360))
    );

    // Null and oddly typed fields read as none, a number sent as text as that number.
    let pdf = &files[1];
    assert_eq!(pdf.thumb_360, None);
    assert_eq!(
        (pdf.size, pdf.thumb_360_w, pdf.original_w),
        (Some(1_500_000), None, None)
    );

    // `files: null` and a missing key read as none (unknown); a list whose only
    // entry is a tombstone reads as an empty list (the last file was deleted).
    assert_eq!(page.messages[1].files, None);
    assert_eq!(page.messages[2].files, None);
    assert_eq!(page.messages[3].files, Some(vec![]));
    let deleted: Vec<bool> = page.messages.iter().map(|m| m.files_deleted).collect();
    assert_eq!(deleted, [true, false, false, true]);
}

#[tokio::test]
async fn users_info_parses_avatar() {
    let server = MockServer::start().await;
    Mock::given(path("/api/users.info"))
        .respond_with(ok_json("user_info.json"))
        .mount(&server)
        .await;
    Mock::given(path("/api/client.userBoot"))
        .respond_with(ok_json("user_boot_real.json"))
        .mount(&server)
        .await;

    let c = client(&server);
    let user = c.user_info("U0BOB").await.unwrap();
    // The 72 px image (36 px avatar at 2x) wins over the 48 px one.
    assert_eq!(
        user.avatar_url.as_deref(),
        Some("https://avatars.slack-edge.com/2023-01-01/0000_bob_72.png")
    );
    // The userBoot self user carries its avatar too.
    let boot = c.user_boot().await.unwrap();
    assert_eq!(
        boot.self_user.avatar_url.as_deref(),
        Some("https://avatars.example.invalid/72.png")
    );
}

#[tokio::test]
async fn history_range_sends_bounds_and_inclusive() {
    let server = MockServer::start().await;
    Mock::given(path("/api/conversations.history"))
        .respond_with(ok_json("history.json"))
        .expect(3)
        .mount(&server)
        .await;
    let c = client(&server);

    let page = c
        .history_range(
            "C1",
            Some("1700000100.000100"),
            Some("1700000400.000400"),
            true,
            51,
        )
        .await
        .unwrap();
    assert_eq!(page.messages.len(), 4);
    assert!(page.has_more);
    c.history_range("C1", Some("1700000100.000100"), None, false, 25)
        .await
        .unwrap();
    c.history_range("C1", None, None, false, 25).await.unwrap();

    let requests = server.received_requests().await.unwrap();
    let forms: Vec<Vec<(String, String)>> = requests
        .iter()
        .map(|r| {
            url::form_urlencoded::parse(&r.body)
                .into_owned()
                .filter(|(k, _)| k != "token")
                .collect()
        })
        .collect();
    let pairs = |list: &[(&str, &str)]| -> Vec<(String, String)> {
        list.iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    };
    assert_eq!(
        forms[0],
        pairs(&[
            ("channel", "C1"),
            ("oldest", "1700000100.000100"),
            ("latest", "1700000400.000400"),
            ("inclusive", "true"),
            ("limit", "51"),
        ])
    );
    assert_eq!(
        forms[1],
        pairs(&[
            ("channel", "C1"),
            ("oldest", "1700000100.000100"),
            ("inclusive", "false"),
            ("limit", "25"),
        ])
    );
    assert_eq!(
        forms[2],
        pairs(&[("channel", "C1"), ("inclusive", "false"), ("limit", "25")])
    );
}

#[tokio::test]
async fn search_messages_parses_matches_and_paging() {
    let server = MockServer::start().await;
    Mock::given(path("/api/search.messages"))
        .respond_with(ok_json("search_messages.json"))
        .expect(1)
        .mount(&server)
        .await;

    let page = client(&server)
        .search_messages("lunch", 2, 20, SearchSort::Relevant)
        .await
        .unwrap();
    assert_eq!((page.total, page.page, page.pages), (41, 2, 3));
    // Matches without a channel id or a ts are dropped.
    assert_eq!(page.matches.len(), 4);

    let first = &page.matches[0];
    assert_eq!(first.ts, "1700000400.000400");
    assert_eq!(first.channel_id, "C1");
    assert_eq!(first.channel_name.as_deref(), Some("general"));
    assert!(!first.is_im && !first.is_mpim);
    assert_eq!(first.user.as_deref(), Some("U1"));
    assert_eq!(first.username.as_deref(), Some("user1"));
    // Highlight markers stay in the text.
    assert_eq!(first.text, "\u{e000}Lunch\u{e001} at *noon*?");

    let dm = &page.matches[2];
    assert_eq!(dm.channel_id, "D1");
    assert!(dm.is_im && !dm.is_mpim);

    let bot = &page.matches[3];
    assert_eq!(bot.channel_id, "G1");
    assert!(bot.is_mpim && !bot.is_im);
    assert_eq!(bot.user, None);
    assert_eq!(bot.username.as_deref(), Some("deploybot"));
    assert_eq!(bot.thread_ts, None);
}

#[tokio::test]
async fn search_messages_paging_falls_back_and_tolerates_gaps() {
    let server = MockServer::start().await;
    Mock::given(path("/api/search.messages"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"ok":true,"messages":{"pagination":{"total_count":3,"page":1,"page_count":1},
            "matches":[{"channel":{"id":"C1"},"ts":"1.000100","text":null,"permalink":"not a url"}]}}"#,
            "application/json",
        ))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(path("/api/search.messages"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(r#"{"ok":true}"#, "application/json"))
        .mount(&server)
        .await;
    let c = client(&server);

    let page = c
        .search_messages("x", 1, 20, SearchSort::Relevant)
        .await
        .unwrap();
    assert_eq!((page.total, page.page, page.pages), (3, 1, 1));
    assert_eq!(page.matches.len(), 1);
    assert_eq!(page.matches[0].text, "");
    assert_eq!(page.matches[0].thread_ts, None);
    assert_eq!(page.matches[0].channel_name, None);

    let empty = c
        .search_messages("x", 1, 20, SearchSort::Relevant)
        .await
        .unwrap();
    assert_eq!((empty.total, empty.pages), (0, 0));
    assert!(empty.matches.is_empty());
}

#[tokio::test]
async fn search_messages_thread_ts_from_permalink() {
    let server = MockServer::start().await;
    Mock::given(path("/api/search.messages"))
        .respond_with(ok_json("search_messages.json"))
        .mount(&server)
        .await;

    let page = client(&server)
        .search_messages("lunch", 2, 20, SearchSort::Relevant)
        .await
        .unwrap();
    assert_eq!(page.matches[0].thread_ts, None);
    assert_eq!(
        page.matches[1].thread_ts.as_deref(),
        Some("1700000300.000300")
    );
}

#[tokio::test]
async fn search_messages_sends_query_and_highlight() {
    let server = MockServer::start().await;
    Mock::given(path("/api/search.messages"))
        .respond_with(ok_json("search_messages.json"))
        .expect(1)
        .mount(&server)
        .await;

    client(&server)
        .search_messages(
            "in:#general \"next week\" from:@U1",
            2,
            20,
            SearchSort::Relevant,
        )
        .await
        .unwrap();
    let requests = server.received_requests().await.unwrap();
    let form: Vec<(String, String)> = url::form_urlencoded::parse(&requests[0].body)
        .into_owned()
        .collect();
    let get = |key: &str| form.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str());
    assert_eq!(get("query"), Some("in:#general \"next week\" from:@U1"));
    assert_eq!(get("page"), Some("2"));
    assert_eq!(get("count"), Some("20"));
    assert_eq!(get("sort"), Some("score"));
    assert_eq!(get("sort_dir"), Some("desc"));
    assert_eq!(get("highlight"), Some("true"));
    assert_eq!(get("token"), Some(TOKEN));
    // The token stays out of the URL.
    assert!(!requests[0].url.as_str().contains(TOKEN));
}

#[tokio::test]
async fn user_boot_reads_muted_channels_both_forms() {
    let server = MockServer::start().await;
    Mock::given(path("/api/client.userBoot"))
        .respond_with(ok_json("user_boot_prefs.json"))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    // Prefs under `self`, a broken notifications string, a non-string list.
    Mock::given(path("/api/client.userBoot"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"ok":true,"self":{"id":"U1","prefs":{"muted_channels":"C7"}},
            "team":{"id":"T1","name":"Team One"},"channels":[],
            "prefs":{"all_notifications_prefs":"{not json","muted_channels":42}}"#,
            "application/json",
        ))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    let c = client(&server);

    let boot = c.user_boot().await.unwrap();
    assert_eq!(boot.muted_ids(), ["C1", "C2", "C3", "C4"]);
    assert_eq!(boot.muted["muted_channels"], ["C1", "C2", "C3"]);
    assert_eq!(boot.muted["all_notifications_prefs"], ["C3", "C4"]);
    let boot = c.user_boot().await.unwrap();
    assert_eq!(boot.muted_ids(), ["C7"]);
    assert_eq!(boot.muted.keys().collect::<Vec<_>>(), ["muted_channels"]);
}

#[tokio::test]
async fn user_boot_reads_team_icon() {
    let server = MockServer::start().await;
    Mock::given(path("/api/client.userBoot"))
        .respond_with(ok_json("user_boot_prefs.json"))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(path("/api/client.userBoot"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"ok":true,"self":{"id":"U1"},
            "team":{"id":"T1","name":"Team One","icon":{"image_68":"https://a.example/68.png","image_132":""}},
            "channels":[]}"#,
            "application/json",
        ))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(path("/api/client.userBoot"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"ok":true,"self":{"id":"U1"},"team":{"id":"T1","name":"Team One","icon":[]},"channels":[]}"#,
            "application/json",
        ))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    // The recorded real shape: a default icon with only `image_34`.
    Mock::given(path("/api/client.userBoot"))
        .respond_with(ok_json("user_boot_real.json"))
        .mount(&server)
        .await;
    let c = client(&server);

    let icon = |boot: slack_api::UserBoot| boot.team.icon;
    assert_eq!(
        icon(c.user_boot().await.unwrap()).as_deref(),
        Some("https://avatars.example.slack-edge.com/T1_132.png")
    );
    assert_eq!(
        icon(c.user_boot().await.unwrap()).as_deref(),
        Some("https://a.example/68.png")
    );
    assert_eq!(icon(c.user_boot().await.unwrap()), None);
    assert_eq!(icon(c.user_boot().await.unwrap()), None);
}

#[tokio::test]
async fn download_media_streams_to_file() {
    let server = MockServer::start().await;
    let body = vec![7u8; 300_000];
    Mock::given(method("GET"))
        .and(path("/file"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(body.clone(), "application/pdf"))
        .mount(&server)
        .await;
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let dest = dir.join("out.part");
    let ct = media_client(&server)
        .download_media(
            &media_url(&server, "files.slack.com", "/file"),
            1 << 20,
            false,
            &dest,
        )
        .await
        .unwrap();
    assert_eq!(ct.as_deref(), Some("application/pdf"));
    assert_eq!(std::fs::read(&dest).unwrap(), body);
}

#[tokio::test]
async fn download_media_rejects_login_page() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/login"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_raw(b"<html>sign in</html>".to_vec(), "text/html; charset=utf-8"),
        )
        .mount(&server)
        .await;
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let dest = dir.join("out.part");
    let c = media_client(&server);
    let url = media_url(&server, "files.slack.com", "/login");
    match c.download_media(&url, 1 << 20, false, &dest).await {
        Err(MediaError::Html) => {}
        other => panic!("{other:?}"),
    }
    assert!(!dest.exists(), "no body written");
    // A file that is a page itself is kept.
    c.download_media(&url, 1 << 20, true, &dest).await.unwrap();
    assert_eq!(std::fs::read(&dest).unwrap(), b"<html>sign in</html>");
}

#[tokio::test]
async fn download_media_over_cap_fails() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/big"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(vec![1u8; 5000], "application/zip"))
        .mount(&server)
        .await;
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let dest = dir.join("out.part");
    match media_client(&server)
        .download_media(
            &media_url(&server, "files.slack.com", "/big"),
            1000,
            false,
            &dest,
        )
        .await
    {
        Err(MediaError::TooLarge { max_bytes: 1000 }) => {}
        other => panic!("{other:?}"),
    }
    assert!(!dest.exists(), "part file removed");
}

#[tokio::test]
async fn download_media_over_cap_without_content_length_fails() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    // Chunked reply: no Content-Length, so only the running total can stop it.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let (mut sock, _) = listener.accept().await.unwrap();
        let mut buf = [0u8; 2048];
        let _ = sock.read(&mut buf).await;
        let head = "HTTP/1.1 200 OK\r\nContent-Type: application/zip\r\nTransfer-Encoding: chunked\r\n\r\n";
        let _ = sock.write_all(head.as_bytes()).await;
        for _ in 0..5 {
            let chunk = format!("400\r\n{}\r\n", "x".repeat(1024));
            if sock.write_all(chunk.as_bytes()).await.is_err() {
                return;
            }
        }
        let _ = sock.write_all(b"0\r\n\r\n").await;
    });
    let server = MockServer::start().await;
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let dest = dir.join("out.part");
    let url = format!("http://files.slack.com:{}/big", addr.port());
    match media_client_to(&server, addr)
        .download_media(&url, 2500, false, &dest)
        .await
    {
        Err(MediaError::TooLarge { max_bytes: 2500 }) => {}
        other => panic!("{other:?}"),
    }
    assert!(
        !dest.exists(),
        "part file removed after the total passed the cap"
    );
}

#[tokio::test]
async fn search_files_parses_items_and_sends_params() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/search.modules"))
        .respond_with(ok_json("search_modules_files.json"))
        .expect(1)
        .mount(&server)
        .await;

    let page = client(&server)
        .search_files("report from:<@U1>", 1, 20)
        .await
        .unwrap();
    assert_eq!((page.total, page.page, page.has_more), (Some(22), 1, true));
    assert_eq!(page.files.len(), 2);
    let pdf = &page.files[0];
    assert_eq!(pdf.file.id, "F0FAKE0001");
    assert_eq!(pdf.file.title.as_deref(), Some("Quarterly report"));
    assert_eq!(pdf.file.filetype.as_deref(), Some("pdf"));
    assert_eq!(pdf.file.size, Some(12345));
    assert!(pdf.file.url_private_download.is_some());
    assert_eq!(pdf.user.as_deref(), Some("U0FAKE0001"));
    assert_eq!(pdf.created, Some(1_700_000_000));
    // A search result does not say where the file was shared.
    assert!(pdf.channels.is_empty() && pdf.groups.is_empty() && pdf.ims.is_empty());

    let requests = server.received_requests().await.unwrap();
    let mut form: Vec<(String, String)> = url::form_urlencoded::parse(&requests[0].body)
        .into_owned()
        .collect();
    form.sort();
    let sent: Vec<(&str, &str)> = form.iter().map(|(k, v)| (&**k, &**v)).collect();
    assert_eq!(
        sent,
        [
            ("count", "20"),
            ("module", "files"),
            ("page", "1"),
            ("query", "report from:<@U1>"),
            ("token", TOKEN),
        ]
    );
    assert!(!requests[0].url.as_str().contains(TOKEN));
}

#[tokio::test]
async fn search_files_ends_at_the_last_page() {
    // `n` items (the first without an id, which is dropped) and the rest of the reply.
    let body = |n: usize, rest: &str| {
        let items: Vec<String> = (0..n)
            .map(|i| match i {
                0 => r#"{"name":"no id"}"#.to_owned(),
                i => format!(r#"{{"id":"F{i}"}}"#),
            })
            .collect();
        format!(r#"{{"ok":true,"items":[{}]{rest}}}"#, items.join(","))
    };
    let paged = r#","pagination":{"page_count":3,"total_count":45}"#;
    // (page asked for, reply, total, more)
    let cases = [
        (2, body(20, paged), Some(45), true),
        // Slack's page count wins over the number of items.
        (2, body(7, paged), Some(45), true),
        (3, body(20, paged), Some(45), false),
        // Without usable pagination a page short of 20 items is the last; dropped items count.
        (2, body(20, ""), None, true),
        (2, body(19, ""), None, false),
        (1, body(20, r#","pagination":{"other":3}"#), None, true),
        (1, body(20, r#","pagination":null"#), None, true),
        // An empty page never promises more.
        (1, body(0, paged), Some(45), false),
        (1, r#"{"ok":true}"#.to_owned(), None, false),
    ];
    for (n, (page, reply, total, more)) in cases.into_iter().enumerate() {
        let server = MockServer::start().await;
        Mock::given(path("/api/search.modules"))
            .respond_with(ResponseTemplate::new(200).set_body_raw(reply, "application/json"))
            .mount(&server)
            .await;
        let got = client(&server).search_files("x", page, 20).await.unwrap();
        assert_eq!(
            (got.page, got.total, got.has_more),
            (page, total, more),
            "case {n}"
        );
        assert!(got.files.iter().all(|f| !f.file.id.is_empty()), "case {n}");
    }
}

#[tokio::test]
async fn search_files_empty_and_error_answers() {
    let server = MockServer::start().await;
    Mock::given(path("/api/search.modules"))
        .respond_with(ok_json("search_modules_files_empty.json"))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(path("/api/search.modules"))
        .respond_with(slack_error("invalid_arguments"))
        .mount(&server)
        .await;
    let c = client(&server);

    let empty = c.search_files("nothing-matches", 1, 20).await.unwrap();
    assert!(empty.files.is_empty());
    assert_eq!((empty.total, empty.has_more), (Some(0), false));

    let err = c.search_files("", 1, 20).await.unwrap_err();
    assert!(matches!(&err, Error::Slack { code, .. } if code == "invalid_arguments"));
    assert_clean("error", &format!("{err} {err:?}"));
}
