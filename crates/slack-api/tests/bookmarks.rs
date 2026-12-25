//! Bookmarks: the documented calls against a local `wiremock` server. No network.

mod common;

use common::{client, field, ok_body, ok_json, requests, slack_error};
use slack_api::BookmarkChange;
use wiremock::matchers::path;
use wiremock::{Mock, MockServer, ResponseTemplate};

async fn mount(server: &MockServer, api_method: &str, response: ResponseTemplate) {
    Mock::given(path(format!("/api/{api_method}")))
        .respond_with(response)
        .mount(server)
        .await;
}

#[tokio::test]
async fn bookmarks_list_sends_both_channel_names() {
    let server = MockServer::start().await;
    mount(&server, "bookmarks.list", ok_json("bookmarks_list.json")).await;
    let list = client(&server).bookmarks_list("C0GENERAL").await.unwrap();
    let sent = requests(&server, "bookmarks.list").await;
    assert_eq!(field(&sent[0], "channel").as_deref(), Some("C0GENERAL"));
    assert_eq!(field(&sent[0], "channel_id").as_deref(), Some("C0GENERAL"));
    assert_eq!(field(&sent[0], "include_folders").as_deref(), Some("true"));
    // Entries without an id are skipped; the rest is in rank order.
    let ids: Vec<_> = list.iter().map(|b| b.id.as_str()).collect();
    assert_eq!(ids, ["Bk0FIRST", "Bk0LATER", "Bk0FOLDER"]);
    assert_eq!(list[0].title, "Board");
    assert_eq!(list[0].link.as_deref(), Some("https://example.com/board"));
    assert_eq!(
        list[0].icon_url.as_deref(),
        Some("https://example.com/icon.png")
    );
    assert_eq!(list[0].emoji, None);
    assert_eq!(list[0].kind, "link");
    assert_eq!(list[1].emoji.as_deref(), Some(":book:"));
    assert_eq!(list[2].link, None);
    assert_eq!(list[2].kind, "local_folder");
}

#[tokio::test]
async fn bookmarks_add_sends_link() {
    let server = MockServer::start().await;
    mount(
        &server,
        "bookmarks.add",
        ok_body(
            r#"{"ok":true,"bookmark":{"id":"Bk0NEW","title":"Spec","link":"https://example.com/spec","type":"link","rank":"z"}}"#,
        ),
    )
    .await;
    let added = client(&server)
        .bookmarks_add(
            "C0GENERAL",
            "Spec",
            "https://example.com/spec",
            Some(":memo:"),
            None,
        )
        .await
        .unwrap();
    assert_eq!(added.unwrap().id, "Bk0NEW");
    let sent = requests(&server, "bookmarks.add").await;
    for (k, v) in [
        ("channel", "C0GENERAL"),
        ("channel_id", "C0GENERAL"),
        ("title", "Spec"),
        ("type", "link"),
        ("link", "https://example.com/spec"),
        ("emoji", ":memo:"),
    ] {
        assert_eq!(field(&sent[0], k).as_deref(), Some(v), "{k}");
    }
    assert_eq!(field(&sent[0], "parent_id"), None);
}

#[tokio::test]
async fn bookmarks_add_puts_a_link_in_a_folder() {
    let server = MockServer::start().await;
    mount(
        &server,
        "bookmarks.add",
        ok_body(
            r#"{"ok":true,"bookmark":{"id":"Bk0NEW","title":"Spec","link":"https://example.com/spec","type":"link","rank":"z","parent_id":"Bk0FOLDER"}}"#,
        ),
    )
    .await;
    let added = client(&server)
        .bookmarks_add(
            "C0GENERAL",
            "Spec",
            "https://example.com/spec",
            None,
            Some("Bk0FOLDER"),
        )
        .await
        .unwrap();
    assert_eq!(added.unwrap().parent_id.as_deref(), Some("Bk0FOLDER"));
    let sent = requests(&server, "bookmarks.add").await;
    assert_eq!(field(&sent[0], "parent_id").as_deref(), Some("Bk0FOLDER"));
    assert_eq!(field(&sent[0], "emoji"), None);
}

/// Slack refuses a folder that has a link.
#[tokio::test]
async fn bookmarks_add_folder_sends_no_link() {
    let server = MockServer::start().await;
    mount(
        &server,
        "bookmarks.add",
        ok_body(
            r#"{"ok":true,"bookmark":{"id":"Bk0DIR","title":"Specs","link":null,"type":"local_folder","rank":"z"}}"#,
        ),
    )
    .await;
    let added = client(&server)
        .bookmarks_add_folder("C0GENERAL", "Specs", Some(":file_folder:"))
        .await
        .unwrap();
    assert_eq!(added.unwrap().kind, "local_folder");
    let sent = requests(&server, "bookmarks.add").await;
    for (k, v) in [
        ("channel", "C0GENERAL"),
        ("channel_id", "C0GENERAL"),
        ("title", "Specs"),
        ("type", "local_folder"),
        ("emoji", ":file_folder:"),
    ] {
        assert_eq!(field(&sent[0], k).as_deref(), Some(v), "{k}");
    }
    assert_eq!(field(&sent[0], "link"), None);
}

/// A field left out stays as it is on Slack; an empty emoji clears it.
#[tokio::test]
async fn bookmarks_edit_sends_only_what_changes() {
    let server = MockServer::start().await;
    mount(
        &server,
        "bookmarks.edit",
        ok_body(
            r#"{"ok":true,"bookmark":{"id":"Bk0LATER","title":"Guide","link":"https://example.com/guide","type":"link","rank":"b"}}"#,
        ),
    )
    .await;
    let c = client(&server);
    let link = BookmarkChange {
        title: "Guide".into(),
        link: Some("https://example.com/guide".into()),
        emoji: Some(String::new()),
    };
    let edited = c
        .bookmarks_edit("C0GENERAL", "Bk0LATER", &link)
        .await
        .unwrap();
    assert_eq!(edited.unwrap().title, "Guide");
    let folder = BookmarkChange {
        title: "Specs".into(),
        ..Default::default()
    };
    c.bookmarks_edit("C0GENERAL", "Bk0FOLDER", &folder)
        .await
        .unwrap();
    let sent = requests(&server, "bookmarks.edit").await;
    for (k, v) in [
        ("channel", "C0GENERAL"),
        ("channel_id", "C0GENERAL"),
        ("bookmark", "Bk0LATER"),
        ("bookmark_id", "Bk0LATER"),
        ("title", "Guide"),
        ("link", "https://example.com/guide"),
        ("emoji", ""),
    ] {
        assert_eq!(field(&sent[0], k).as_deref(), Some(v), "{k}");
    }
    assert_eq!(field(&sent[1], "title").as_deref(), Some("Specs"));
    assert_eq!(field(&sent[1], "link"), None);
    assert_eq!(field(&sent[1], "emoji"), None);
}

#[tokio::test]
async fn bookmarks_remove_sends_both_names_and_takes_gone_as_done() {
    let server = MockServer::start().await;
    mount(&server, "bookmarks.remove", slack_error("not_found")).await;
    client(&server)
        .bookmarks_remove("C0GENERAL", "Bk0LATER")
        .await
        .unwrap();
    let sent = requests(&server, "bookmarks.remove").await;
    for (k, v) in [
        ("channel", "C0GENERAL"),
        ("channel_id", "C0GENERAL"),
        ("bookmark", "Bk0LATER"),
        ("bookmark_id", "Bk0LATER"),
    ] {
        assert_eq!(field(&sent[0], k).as_deref(), Some(v), "{k}");
    }

    let server = MockServer::start().await;
    mount(&server, "bookmarks.remove", slack_error("folder_not_empty")).await;
    let refused = client(&server)
        .bookmarks_remove("C0GENERAL", "Bk0FOLDER")
        .await;
    assert!(
        matches!(&refused, Err(slack_api::Error::Slack { code }) if code == "folder_not_empty"),
        "{refused:?}"
    );
}
