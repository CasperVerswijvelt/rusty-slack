//! Saved for later, channel browsing, join, leave, create, open and `files.list` against a
//! local `wiremock` server. No network.

mod common;

use common::{client, field, form, ok_body, ok_json, requests, slack_error};
use slack_api::{
    ChannelListing, Error, FileShare, FileTypes, FilesQuery, SavedFilter, SavedUpdate,
};
use wiremock::matchers::path;
use wiremock::{Mock, MockServer, ResponseTemplate};

async fn mount(server: &MockServer, method: &str, response: ResponseTemplate) {
    Mock::given(path(format!("/api/{method}")))
        .respond_with(response)
        .mount(server)
        .await;
}

#[tokio::test]
async fn saved_list_parses_and_pages() {
    let server = MockServer::start().await;
    mount(&server, "saved.list", ok_json("saved_page1.json")).await;
    let c = client(&server);

    let page = c.saved_list(SavedFilter::Saved, None).await.unwrap();
    // The item without an id is dropped.
    assert_eq!(page.items.len(), 2);
    assert_eq!(page.next_cursor.as_deref(), Some("sv2"));
    let first = &page.items[0];
    assert_eq!(first.channel, "C0GENERAL");
    assert_eq!(first.ts, "1700000100.000100");
    assert_eq!(first.item_type, "message");
    assert_eq!(first.date_created, Some(1700001000));
    assert_eq!(first.date_due, None);
    assert_eq!(first.date_completed, None);
    assert!(!first.is_archived);
    assert_eq!(first.state.as_deref(), Some("saved"));
    let second = &page.items[1];
    assert_eq!(second.date_due, Some(1800000000));
    assert_eq!(second.date_completed, Some(1700002000));
    assert!(second.is_archived);

    let sent = requests(&server, "saved.list").await;
    assert_eq!(field(&sent[0], "filter").as_deref(), Some("saved"));
    assert_eq!(field(&sent[0], "limit").as_deref(), Some("50"));
    assert_eq!(
        field(&sent[0], "include_tombstones").as_deref(),
        Some("true")
    );
    assert_eq!(field(&sent[0], "cursor"), None);

    server.reset().await;
    mount(&server, "saved.list", ok_json("saved_page2.json")).await;
    let last = c.saved_list(SavedFilter::Saved, Some("sv2")).await.unwrap();
    assert_eq!(last.items.len(), 1);
    assert_eq!(last.next_cursor, None);
    let sent = requests(&server, "saved.list").await;
    assert_eq!(field(&sent[0], "cursor").as_deref(), Some("sv2"));

    for (filter, value) in [
        (SavedFilter::Completed, "completed"),
        (SavedFilter::Archived, "archived"),
    ] {
        c.saved_list(filter, None).await.unwrap();
        let sent = requests(&server, "saved.list").await;
        let last = sent.last().unwrap();
        assert_eq!(field(last, "filter").as_deref(), Some(value));
    }
}

#[tokio::test]
async fn saved_list_skips_files_and_reminders_without_a_ts() {
    let server = MockServer::start().await;
    let others = r#"{"item_id": "F1", "item_type": "file"}, {"item_type": "reminder"}"#;
    let page = |items: String| ok_body(&format!(r#"{{"ok": true, "saved_items": [{items}]}}"#));
    mount(&server, "saved.list", page(others.to_owned())).await;
    let c = client(&server);

    let only_others = c.saved_list(SavedFilter::Saved, None).await.unwrap();
    assert!(only_others.items.is_empty());

    server.reset().await;
    let message = r#"{"item_id": "C1", "item_type": "message", "ts": "1.000000"}"#;
    mount(&server, "saved.list", page(format!("{others}, {message}"))).await;
    let mixed = c.saved_list(SavedFilter::Saved, None).await.unwrap();
    assert_eq!(mixed.items.len(), 1);

    // A message that cannot be read still fails a page with nothing else.
    server.reset().await;
    let broken = r#"{"item_id": "C1", "item_type": "message"}"#;
    mount(&server, "saved.list", page(broken.to_owned())).await;
    assert!(c.saved_list(SavedFilter::Saved, None).await.is_err());
}

#[tokio::test]
async fn saved_add_sends_item_fields_and_due() {
    let server = MockServer::start().await;
    mount(&server, "saved.add", ok_json("saved_item.json")).await;
    let c = client(&server);

    let item = c
        .saved_add("C0GENERAL", "1700000100.000100", Some(1800000000))
        .await
        .unwrap();
    assert_eq!(item.channel, "C0GENERAL");
    assert_eq!(item.date_due, Some(1800000000));
    c.saved_add("C0GENERAL", "1700000100.000100", None)
        .await
        .unwrap();

    let sent = requests(&server, "saved.add").await;
    assert_eq!(field(&sent[0], "item_type").as_deref(), Some("message"));
    assert_eq!(field(&sent[0], "item_id").as_deref(), Some("C0GENERAL"));
    assert_eq!(field(&sent[0], "ts").as_deref(), Some("1700000100.000100"));
    assert_eq!(field(&sent[0], "date_due").as_deref(), Some("1800000000"));
    assert_eq!(field(&sent[1], "date_due"), None);
}

#[tokio::test]
async fn saved_update_complete_sends_mark() {
    let server = MockServer::start().await;
    mount(&server, "saved.update", ok_json("saved_item.json")).await;
    let c = client(&server);

    c.saved_update("C0GENERAL", "1.2", SavedUpdate::Complete)
        .await
        .unwrap();
    c.saved_update("C0GENERAL", "1.2", SavedUpdate::Uncomplete)
        .await
        .unwrap();

    let sent = requests(&server, "saved.update").await;
    assert_eq!(field(&sent[0], "mark").as_deref(), Some("completed"));
    assert_eq!(field(&sent[0], "item_id").as_deref(), Some("C0GENERAL"));
    assert_eq!(field(&sent[0], "item_type").as_deref(), Some("message"));
    assert_eq!(field(&sent[0], "ts").as_deref(), Some("1.2"));
    assert_eq!(field(&sent[0], "date_due"), None);
    assert_eq!(field(&sent[1], "mark").as_deref(), Some("uncompleted"));
}

#[tokio::test]
async fn saved_update_due_none_sends_zero() {
    let server = MockServer::start().await;
    mount(&server, "saved.update", ok_json("saved_item.json")).await;
    let c = client(&server);

    c.saved_update("C0GENERAL", "1.2", SavedUpdate::Due(None))
        .await
        .unwrap();
    c.saved_update("C0GENERAL", "1.2", SavedUpdate::Due(Some(1800000000)))
        .await
        .unwrap();

    let sent = requests(&server, "saved.update").await;
    assert_eq!(field(&sent[0], "date_due").as_deref(), Some("0"));
    assert_eq!(field(&sent[0], "mark"), None);
    assert_eq!(field(&sent[1], "date_due").as_deref(), Some("1800000000"));
}

#[tokio::test]
async fn saved_delete_sends_item() {
    let server = MockServer::start().await;
    mount(&server, "saved.delete", ok_body(r#"{"ok":true}"#)).await;

    client(&server)
        .saved_delete("C0GENERAL", "1.2")
        .await
        .unwrap();

    let sent = requests(&server, "saved.delete").await;
    assert_eq!(
        form(&sent[0]),
        [
            ("item_type".to_owned(), "message".to_owned()),
            ("item_id".to_owned(), "C0GENERAL".to_owned()),
            ("ts".to_owned(), "1.2".to_owned()),
        ]
    );
}

#[tokio::test]
async fn conversations_list_pages_with_cursor() {
    let server = MockServer::start().await;
    mount(
        &server,
        "conversations.list",
        ok_json("conversations_page1.json"),
    )
    .await;
    let c = client(&server);

    let page = c
        .conversations_list(None, 200, ChannelListing::default())
        .await
        .unwrap();
    // The channel without an id is dropped.
    assert_eq!(page.channels.len(), 2);
    assert_eq!(page.next_cursor.as_deref(), Some("dGVhbQ=="));
    let general = &page.channels[0];
    assert_eq!(general.id, "C0GENERAL");
    assert_eq!(general.name, "general");
    assert!(!general.is_private && !general.is_archived && general.is_member);
    assert_eq!(general.num_members, Some(42));
    assert_eq!(general.topic.as_deref(), Some("Welcome"));
    assert_eq!(general.purpose.as_deref(), Some("Everything"));
    assert_eq!(general.created, Some(1600000000));
    let alpha = &page.channels[1];
    assert!(!alpha.is_member);
    assert_eq!(alpha.topic, None);

    server.reset().await;
    mount(
        &server,
        "conversations.list",
        ok_json("conversations_page2.json"),
    )
    .await;
    let last = c
        .conversations_list(Some("dGVhbQ=="), 200, ChannelListing::default())
        .await
        .unwrap();
    assert_eq!(last.channels[0].id, "C0BETA");
    assert_eq!(last.next_cursor, None);
    let sent = requests(&server, "conversations.list").await;
    assert_eq!(field(&sent[0], "cursor").as_deref(), Some("dGVhbQ=="));
}

#[tokio::test]
async fn conversations_list_sends_public_and_exclude_archived() {
    let server = MockServer::start().await;
    mount(
        &server,
        "conversations.list",
        ok_json("conversations_page2.json"),
    )
    .await;

    let c = client(&server);
    c.conversations_list(None, 123, ChannelListing::default())
        .await
        .unwrap();
    let wider = ChannelListing {
        private: true,
        archived: true,
    };
    c.conversations_list(None, 123, wider).await.unwrap();

    let sent = requests(&server, "conversations.list").await;
    assert_eq!(field(&sent[0], "types").as_deref(), Some("public_channel"));
    assert_eq!(field(&sent[0], "exclude_archived").as_deref(), Some("true"));
    assert_eq!(field(&sent[0], "limit").as_deref(), Some("123"));
    assert_eq!(field(&sent[0], "cursor"), None);
    assert_eq!(
        field(&sent[1], "types").as_deref(),
        Some("public_channel,private_channel")
    );
    assert_eq!(
        field(&sent[1], "exclude_archived").as_deref(),
        Some("false")
    );
}

#[tokio::test]
async fn join_returns_channel() {
    let server = MockServer::start().await;
    mount(&server, "conversations.join", ok_json("channel_info.json")).await;

    let info = client(&server).join("C0NEW").await.unwrap();
    assert_eq!(info.id, "C0NEW");
    assert_eq!(info.name, "new-channel");
    let sent = requests(&server, "conversations.join").await;
    assert_eq!(field(&sent[0], "channel").as_deref(), Some("C0NEW"));
}

#[tokio::test]
async fn leave_not_in_channel_is_ok() {
    let server = MockServer::start().await;
    mount(
        &server,
        "conversations.leave",
        slack_error("not_in_channel"),
    )
    .await;
    let c = client(&server);
    c.leave("C0GENERAL").await.unwrap();

    server.reset().await;
    mount(
        &server,
        "conversations.leave",
        slack_error("cant_leave_general"),
    )
    .await;
    let err = c.leave("C0GENERAL").await.unwrap_err();
    assert!(matches!(err, Error::Slack { code } if code == "cant_leave_general"));

    server.reset().await;
    mount(&server, "conversations.leave", ok_body(r#"{"ok":true}"#)).await;
    c.leave("C0GENERAL").await.unwrap();
    let sent = requests(&server, "conversations.leave").await;
    assert_eq!(field(&sent[0], "channel").as_deref(), Some("C0GENERAL"));
}

#[tokio::test]
async fn conversations_close_sends_channel_and_takes_already_closed() {
    let server = MockServer::start().await;
    // As documented for a conversation that was closed before.
    let already = r#"{"ok":true,"no_op":true,"already_closed":true}"#;
    mount(&server, "conversations.close", ok_body(already)).await;
    let c = client(&server);
    c.conversations_close("D0BOB").await.unwrap();
    let sent = requests(&server, "conversations.close").await;
    assert_eq!(field(&sent[0], "channel").as_deref(), Some("D0BOB"));

    server.reset().await;
    mount(
        &server,
        "conversations.close",
        slack_error("already_closed"),
    )
    .await;
    c.conversations_close("D0BOB").await.unwrap();

    server.reset().await;
    mount(
        &server,
        "conversations.close",
        slack_error("channel_not_found"),
    )
    .await;
    let err = c.conversations_close("D0BOB").await.unwrap_err();
    assert!(matches!(err, Error::Slack { code } if code == "channel_not_found"));
}

#[tokio::test]
async fn create_channel_sends_name_and_private() {
    let server = MockServer::start().await;
    mount(
        &server,
        "conversations.create",
        ok_json("channel_info.json"),
    )
    .await;
    let c = client(&server);

    let info = c.create_channel("new-channel", true).await.unwrap();
    assert_eq!(info.id, "C0NEW");
    assert!(info.is_private);
    c.create_channel("new-channel", false).await.unwrap();

    let sent = requests(&server, "conversations.create").await;
    assert_eq!(field(&sent[0], "name").as_deref(), Some("new-channel"));
    assert_eq!(field(&sent[0], "is_private").as_deref(), Some("true"));
    assert_eq!(field(&sent[1], "is_private").as_deref(), Some("false"));
}

#[tokio::test]
async fn create_channel_name_taken_is_error() {
    let server = MockServer::start().await;
    mount(&server, "conversations.create", slack_error("name_taken")).await;

    let err = client(&server)
        .create_channel("general", false)
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Slack { code } if code == "name_taken"));
}

#[tokio::test]
async fn open_conversation_joins_users_csv() {
    let server = MockServer::start().await;
    mount(
        &server,
        "conversations.open",
        ok_json("conversations_open.json"),
    )
    .await;

    let id = client(&server)
        .open_conversation(&["U0ALICE".to_owned(), "U0BOB".to_owned()])
        .await
        .unwrap();
    assert_eq!(id, "G0GROUP");
    let sent = requests(&server, "conversations.open").await;
    assert_eq!(field(&sent[0], "users").as_deref(), Some("U0ALICE,U0BOB"));
    assert_eq!(field(&sent[0], "return_im").as_deref(), Some("true"));

    client(&server)
        .resume_conversation("G0GROUP")
        .await
        .unwrap();
    let sent = requests(&server, "conversations.open").await;
    assert_eq!(field(&sent[1], "channel").as_deref(), Some("G0GROUP"));
    assert_eq!(field(&sent[1], "users"), None);
}

#[tokio::test]
async fn files_list_parses() {
    let server = MockServer::start().await;
    mount(&server, "files.list", ok_json("files_list.json")).await;

    let query = FilesQuery {
        page: 1,
        count: 2,
        ..FilesQuery::default()
    };
    let page = client(&server).files_list(&query).await.unwrap();
    // The file without an id is dropped.
    assert_eq!(page.files.len(), 2);
    assert_eq!((page.page, page.pages, page.total), (1, 4, 7));
    let one = &page.files[0];
    assert_eq!(one.file.id, "F0ONE");
    assert_eq!(one.file.name.as_deref(), Some("plan.pdf"));
    assert_eq!(one.file.size, Some(12345));
    assert_eq!(one.user.as_deref(), Some("U0ALICE"));
    assert_eq!(one.created, Some(1700000500));
    assert_eq!(one.channels, ["C0GENERAL"]);
    assert_eq!(one.groups, ["G0PRIV"]);
    assert_eq!(one.ims, ["D0BOB"]);
    assert!(one.file.url_private_download.is_some());
    let two = &page.files[1];
    assert!(two.file.url_private_download.is_none());
    assert!(two.channels.is_empty());

    let share = |channel: &str, ts: &str, thread_ts: Option<&str>| FileShare {
        channel: channel.into(),
        ts: ts.into(),
        thread_ts: thread_ts.map(Into::into),
    };
    assert_eq!(
        one.shares,
        [
            share("C0GENERAL", "1700000500.000100", None),
            share("G0PRIV", "1700000700.000200", Some("1700000600.000100")),
        ]
    );
    assert_eq!(one.file.mode.as_deref(), Some("hosted"));
    assert!(!one.file.is_external);
    assert!(two.shares.is_empty() && two.file.mode.is_none() && two.file.is_external);

    let sent = requests(&server, "files.list").await;
    assert_eq!(
        form(&sent[0]),
        [("page".into(), "1".into()), ("count".into(), "2".into())]
    );
}

#[tokio::test]
async fn files_list_sends_only_the_params_set() {
    let server = MockServer::start().await;
    mount(&server, "files.list", ok_json("files_list.json")).await;
    let c = client(&server);

    c.files_list(&FilesQuery::default()).await.unwrap();
    let all = FilesQuery {
        channel: Some("C1".into()),
        user: Some("U1".into()),
        types: Some(FileTypes::Snippets),
        page: 3,
        count: 50,
    };
    c.files_list(&all).await.unwrap();

    let sent = requests(&server, "files.list").await;
    assert!(form(&sent[0]).is_empty());
    for (key, value) in [
        ("channel", "C1"),
        ("user", "U1"),
        ("types", "snippets"),
        ("page", "3"),
        ("count", "50"),
    ] {
        assert_eq!(field(&sent[1], key).as_deref(), Some(value), "{key}");
    }
    let ids = [
        FileTypes::Images,
        FileTypes::Pdfs,
        FileTypes::Snippets,
        FileTypes::Zips,
        FileTypes::Spaces,
        FileTypes::Gdocs,
    ]
    .map(FileTypes::id);
    assert_eq!(
        ids,
        ["images", "pdfs", "snippets", "zips", "spaces", "gdocs"]
    );
}

#[tokio::test]
async fn files_info_parses() {
    let server = MockServer::start().await;
    let body = r#"{"ok":true,"file":{"id":"F0ONE","name":"run.py","mode":"snippet",
        "user":"U1","created":1700000000,"channels":["C1"],
        "shares":{"public":{"C1":[{"ts":"1700000001.000100"}]}}}}"#;
    mount(&server, "files.info", ok_body(body)).await;

    let file = client(&server).files_info("F0ONE").await.unwrap();
    assert_eq!(file.file.id, "F0ONE");
    assert_eq!(file.file.mode.as_deref(), Some("snippet"));
    assert_eq!(file.channels, ["C1"]);
    assert_eq!(file.shares[0].ts, "1700000001.000100");
    let sent = requests(&server, "files.info").await;
    assert_eq!(field(&sent[0], "file").as_deref(), Some("F0ONE"));
}

#[tokio::test]
async fn files_search_reads_where_a_file_was_shared() {
    let server = MockServer::start().await;
    let body = r#"{"ok":true,"files":{"matches":[{"id":"F1","channels":["C1"],
        "groups":["G1"],"ims":["D1"],"mode":"external","is_external":true,
        "shares":{"private":{"G1":[{"ts":"2.0","thread_ts":"1.0"}]}}}],
        "paging":{"pages":1,"total":1}}}"#;
    mount(&server, "search.files", ok_body(body)).await;

    let page = client(&server)
        .search_files_sorted("x", 1, 20, slack_api::SearchSort::Newest)
        .await
        .unwrap();
    let f = &page.files[0];
    assert_eq!(
        (&f.channels[..], &f.groups[..]),
        (&["C1".to_string()][..], &["G1".to_string()][..])
    );
    assert_eq!(f.ims, ["D1"]);
    assert!(f.file.is_external);
    assert_eq!(f.shares[0].channel, "G1");
    assert_eq!(f.shares[0].thread_ts.as_deref(), Some("1.0"));
}
