//! Saved for later, channel browsing, join, leave, create, open and `files.list` against a
//! local `wiremock` server. No network.

mod common;

use common::{client, field, form, ok_body, ok_json, requests, slack_error};
use slack_api::{ChannelListing, Error, SavedFilter, SavedUpdate};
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

    let page = client(&server).files_list(1, 2).await.unwrap();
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

    let sent = requests(&server, "files.list").await;
    assert_eq!(field(&sent[0], "page").as_deref(), Some("1"));
    assert_eq!(field(&sent[0], "count").as_deref(), Some("2"));
}
