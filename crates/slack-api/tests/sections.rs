//! Sidebar sections and prefs against a local `wiremock` server. No network.

mod common;

use common::{client, field, form, json_field, ok_body, ok_json, requests, slack_error};
use serde_json::json;
use slack_api::{Error, SectionKind};
use wiremock::matchers::{body_string_contains, path};
use wiremock::{Mock, MockServer};

#[tokio::test]
async fn sections_list_follows_cursor() {
    let server = MockServer::start().await;
    Mock::given(path("/api/users.channelSections.list"))
        .and(body_string_contains("cursor=c2"))
        .respond_with(ok_json("sections_page2.json"))
        .with_priority(1)
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(path("/api/users.channelSections.list"))
        .respond_with(ok_json("sections_page1.json"))
        .expect(1)
        .mount(&server)
        .await;

    let c = client(&server);
    let first = c.channel_sections(None).await.unwrap();
    assert_eq!(first.next_cursor.as_deref(), Some("c2"));
    let second = c
        .channel_sections(first.next_cursor.as_deref())
        .await
        .unwrap();
    // An empty cursor is the end.
    assert_eq!(second.next_cursor, None);

    let ids: Vec<_> = first
        .sections
        .iter()
        .chain(&second.sections)
        .map(|s| s.id.as_str())
        .collect();
    assert_eq!(
        ids,
        ["L0STARS", "L0PROJECTS", "L0CHANNELS", "L0DMS", "L0AGENTS"]
    );
    let sent = requests(&server, "users.channelSections.list").await;
    let first_req = sent.iter().find(|r| field(r, "cursor").is_none());
    assert!(
        first_req.is_some(),
        "the first page is asked without a cursor"
    );
}

#[tokio::test]
async fn sections_list_parses_linked_list_fields() {
    let server = MockServer::start().await;
    Mock::given(path("/api/users.channelSections.list"))
        .and(body_string_contains("cursor=c2"))
        .respond_with(ok_json("sections_page2.json"))
        .mount(&server)
        .await;
    Mock::given(path("/api/users.channelSections.list"))
        .respond_with(ok_json("sections_page1.json"))
        .mount(&server)
        .await;

    let c = client(&server);
    let page = c.channel_sections(None).await.unwrap();
    // The entry without an id is dropped.
    assert_eq!(page.sections.len(), 3);
    let stars = &page.sections[0];
    assert_eq!(stars.kind, SectionKind::Stars);
    assert_eq!(stars.next_id.as_deref(), Some("L0PROJECTS"));
    assert_eq!(stars.channel_ids, ["C0GENERAL", "D0BOB"]);
    assert_eq!(stars.last_updated, Some(1_700_000_100));
    let projects = &page.sections[1];
    assert_eq!(projects.name, "Projects");
    assert_eq!(projects.kind, SectionKind::Standard);
    assert_eq!(projects.emoji, "rocket");
    assert_eq!(projects.channel_ids, ["C0ALPHA", "C0BETA"]);
    assert_eq!(page.sections[2].kind, SectionKind::Channels);
    assert!(page.sections[2].channel_ids.is_empty());

    let tail = c.channel_sections(Some("c2")).await.unwrap();
    assert_eq!(tail.sections[0].kind, SectionKind::DirectMessages);
    let agents = &tail.sections[1];
    // An unknown type is kept; a null emoji reads as none; a string time is read.
    assert_eq!(agents.kind, SectionKind::Other("agents".into()));
    assert_eq!(agents.kind.as_str(), "agents");
    assert_eq!(agents.emoji, "");
    assert_eq!(agents.next_id, None);
    assert_eq!(agents.last_updated, Some(1_700_000_070));
    assert!(agents.channel_ids.is_empty());
}

#[tokio::test]
async fn sections_list_restricted_is_slack_error() {
    let server = MockServer::start().await;
    Mock::given(path("/api/users.channelSections.list"))
        .respond_with(slack_error("team_is_restricted"))
        .mount(&server)
        .await;
    let err = client(&server).channel_sections(None).await.unwrap_err();
    assert!(matches!(err, Error::Slack { code } if code == "team_is_restricted"));
}

#[tokio::test]
async fn create_section_sends_name_and_empty_emoji() {
    let server = MockServer::start().await;
    Mock::given(path("/api/users.channelSections.create"))
        .respond_with(ok_body(r#"{"ok":true,"channel_section_id":"L0NEW"}"#))
        .expect(1)
        .mount(&server)
        .await;

    let id = client(&server)
        .create_section("Side projects")
        .await
        .unwrap();
    assert_eq!(id, "L0NEW");
    let sent = requests(&server, "users.channelSections.create").await;
    assert_eq!(
        form(&sent[0]),
        [
            ("name".to_owned(), "Side projects".to_owned()),
            ("emoji".to_owned(), String::new())
        ]
    );
}

#[tokio::test]
async fn rename_section_uses_set_with_name_and_emoji() {
    let server = MockServer::start().await;
    Mock::given(path("/api/users.channelSections.set"))
        .respond_with(ok_json("ok.json"))
        .expect(1)
        .mount(&server)
        .await;

    client(&server)
        .rename_section("L0PROJECTS", "Work", "rocket")
        .await
        .unwrap();
    let sent = requests(&server, "users.channelSections.set").await;
    assert_eq!(
        form(&sent[0]),
        [
            ("channel_section_id".to_owned(), "L0PROJECTS".to_owned()),
            ("name".to_owned(), "Work".to_owned()),
            ("emoji".to_owned(), "rocket".to_owned())
        ]
    );
}

#[tokio::test]
async fn delete_section_sends_id() {
    let server = MockServer::start().await;
    Mock::given(path("/api/users.channelSections.delete"))
        .and(body_string_contains("channel_section_id=L0PROJECTS"))
        .respond_with(ok_json("ok.json"))
        .expect(1)
        .mount(&server)
        .await;

    client(&server).delete_section("L0PROJECTS").await.unwrap();
}

#[tokio::test]
async fn bulk_update_sends_insert_and_remove_json() {
    let server = MockServer::start().await;
    Mock::given(path("/api/users.channelSections.channels.bulkUpdate"))
        .respond_with(ok_json("ok.json"))
        .expect(1)
        .mount(&server)
        .await;

    client(&server)
        .move_channels(
            &[(
                "L0PROJECTS".into(),
                vec!["C0GENERAL".into(), "C0BETA".into()],
            )],
            &[("L0CHANNELS".into(), vec!["C0GENERAL".into()])],
        )
        .await
        .unwrap();
    let sent = requests(&server, "users.channelSections.channels.bulkUpdate").await;
    assert_eq!(
        json_field(&sent[0], "insert"),
        json!([{"channel_section_id": "L0PROJECTS", "channel_ids": ["C0GENERAL", "C0BETA"]}])
    );
    assert_eq!(
        json_field(&sent[0], "remove"),
        json!([{"channel_section_id": "L0CHANNELS", "channel_ids": ["C0GENERAL"]}])
    );
}

#[tokio::test]
async fn bulk_update_omits_empty_remove() {
    let server = MockServer::start().await;
    Mock::given(path("/api/users.channelSections.channels.bulkUpdate"))
        .respond_with(ok_json("ok.json"))
        .expect(2)
        .mount(&server)
        .await;

    let c = client(&server);
    c.move_channels(&[("L0STARS".into(), vec!["C0ALPHA".into()])], &[])
        .await
        .unwrap();
    c.move_channels(&[], &[("L0STARS".into(), vec!["C0ALPHA".into()])])
        .await
        .unwrap();
    let sent = requests(&server, "users.channelSections.channels.bulkUpdate").await;
    assert!(field(&sent[0], "insert").is_some());
    assert_eq!(field(&sent[0], "remove"), None);
    assert_eq!(field(&sent[1], "insert"), None);
    assert_eq!(
        json_field(&sent[1], "remove"),
        json!([{"channel_section_id": "L0STARS", "channel_ids": ["C0ALPHA"]}])
    );
}

#[tokio::test]
async fn prefs_set_sends_name_value() {
    let server = MockServer::start().await;
    Mock::given(path("/api/users.prefs.set"))
        .respond_with(ok_json("ok.json"))
        .expect(1)
        .mount(&server)
        .await;

    client(&server)
        .prefs_set("channel_sort", "recent")
        .await
        .unwrap();
    let sent = requests(&server, "users.prefs.set").await;
    assert_eq!(
        form(&sent[0]),
        [
            ("name".to_owned(), "channel_sort".to_owned()),
            ("value".to_owned(), "recent".to_owned())
        ]
    );
}
