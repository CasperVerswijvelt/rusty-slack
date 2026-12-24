//! Phase 8 conversation management calls against a local `wiremock` server. Fake ids, no
//! network.

mod common;

use common::{client, field, json_field, ok_body, requests, slack_error};
use serde_json::json;
use slack_api::{Error, OwnPresence, Presence};
use wiremock::matchers::path;
use wiremock::{Mock, MockServer, ResponseTemplate};

async fn mount(server: &MockServer, api_method: &str, response: ResponseTemplate) {
    Mock::given(path(format!("/api/{api_method}")))
        .respond_with(response)
        .mount(server)
        .await;
}

#[tokio::test]
async fn info_parses_creator_topic_and_purpose() {
    let server = MockServer::start().await;
    mount(
        &server,
        "conversations.info",
        ok_body(
            &json!({"ok": true, "channel": {
                "id": "C0TEAM", "name": "team", "is_channel": true, "is_private": true,
                "is_general": false, "is_archived": false, "is_member": true, "is_starred": true,
                "creator": "U0ANN", "created": 1700000000, "num_members": 12,
                "topic": {"value": "Ship it", "creator": "U0BOB", "last_set": 1700000100},
                "purpose": {"value": "", "creator": "", "last_set": 0}
            }})
            .to_string(),
        ),
    )
    .await;
    let info = client(&server).conversation_info("C0TEAM").await.unwrap();
    assert_eq!(info.id, "C0TEAM");
    assert_eq!(info.name, "team");
    assert!(info.is_private && info.is_starred);
    assert_eq!(info.is_member, Some(true));
    assert!(!info.is_general && !info.is_archived && !info.is_im && !info.is_org_mandatory);
    assert_eq!(info.creator.as_deref(), Some("U0ANN"));
    assert_eq!(info.created, Some(1_700_000_000));
    assert_eq!(info.topic.value, "Ship it");
    assert_eq!(info.topic.creator.as_deref(), Some("U0BOB"));
    assert_eq!(info.topic.last_set, Some(1_700_000_100));
    assert_eq!(info.purpose.value, "");
    assert_eq!(info.purpose.creator, None);
    assert_eq!(info.purpose.last_set, None);
    assert_eq!(info.num_members, Some(12));
    let sent = &requests(&server, "conversations.info").await[0];
    assert_eq!(field(sent, "channel").as_deref(), Some("C0TEAM"));
    assert_eq!(field(sent, "include_num_members").as_deref(), Some("true"));
}

#[tokio::test]
async fn info_of_a_dm_says_nothing_of_membership() {
    let server = MockServer::start().await;
    let body = include_str!("fixtures/channel_info_dm.json");
    mount(&server, "conversations.info", ok_body(body)).await;
    let info = client(&server).conversation_info("D0ROBIN").await.unwrap();
    assert!(info.is_im);
    assert_eq!(info.user.as_deref(), Some("U0ROBIN"));
    assert_eq!(info.is_member, None);
}

#[tokio::test]
async fn members_pages() {
    let server = MockServer::start().await;
    mount(
        &server,
        "conversations.members",
        ok_body(
            &json!({"ok": true, "members": ["U0ANN", "U0BOB"],
                    "response_metadata": {"next_cursor": "c2"}})
            .to_string(),
        ),
    )
    .await;
    let (members, next) = client(&server)
        .conversation_members("C0TEAM", None)
        .await
        .unwrap();
    assert_eq!(members, ["U0ANN", "U0BOB"]);
    assert_eq!(next.as_deref(), Some("c2"));
    server.reset().await;
    mount(
        &server,
        "conversations.members",
        ok_body(
            &json!({"ok": true, "members": ["U0CAT"],
                    "response_metadata": {"next_cursor": ""}})
            .to_string(),
        ),
    )
    .await;
    let (members, next) = client(&server)
        .conversation_members("C0TEAM", Some("c2"))
        .await
        .unwrap();
    assert_eq!(members, ["U0CAT"]);
    assert_eq!(next, None);
    let sent = &requests(&server, "conversations.members").await[0];
    assert_eq!(field(sent, "cursor").as_deref(), Some("c2"));
    assert_eq!(field(sent, "limit").as_deref(), Some("200"));
}

#[tokio::test]
async fn members_enterprise_restriction_keeps_its_code() {
    let server = MockServer::start().await;
    mount(
        &server,
        "conversations.members",
        slack_error("enterprise_is_restricted"),
    )
    .await;
    let err = client(&server)
        .conversation_members("C0TEAM", None)
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Slack { code } if code == "enterprise_is_restricted"));
}

#[tokio::test]
async fn invite_sends_csv_users() {
    let server = MockServer::start().await;
    mount(&server, "conversations.invite", ok_body(r#"{"ok":true}"#)).await;
    client(&server)
        .conversation_invite("C0TEAM", &["U0ANN".into(), "U0BOB".into()])
        .await
        .unwrap();
    let sent = &requests(&server, "conversations.invite").await[0];
    assert_eq!(field(sent, "channel").as_deref(), Some("C0TEAM"));
    assert_eq!(field(sent, "users").as_deref(), Some("U0ANN,U0BOB"));
}

#[tokio::test]
async fn kick_sends_user() {
    let server = MockServer::start().await;
    mount(&server, "conversations.kick", ok_body(r#"{"ok":true}"#)).await;
    client(&server)
        .conversation_kick("C0TEAM", "U0BOB")
        .await
        .unwrap();
    let sent = &requests(&server, "conversations.kick").await[0];
    assert_eq!(field(sent, "channel").as_deref(), Some("C0TEAM"));
    assert_eq!(field(sent, "user").as_deref(), Some("U0BOB"));
}

#[tokio::test]
async fn rename_returns_normalised_name() {
    let server = MockServer::start().await;
    mount(
        &server,
        "conversations.rename",
        ok_body(r#"{"ok":true,"channel":{"id":"C0TEAM","name":"new-name"}}"#),
    )
    .await;
    let name = client(&server)
        .conversation_rename("C0TEAM", "New Name")
        .await
        .unwrap();
    assert_eq!(name, "new-name");
    let sent = &requests(&server, "conversations.rename").await[0];
    assert_eq!(field(sent, "name").as_deref(), Some("New Name"));
    server.reset().await;
    mount(&server, "conversations.rename", slack_error("name_taken")).await;
    let err = client(&server)
        .conversation_rename("C0TEAM", "x")
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Slack { code } if code == "name_taken"));
}

#[tokio::test]
async fn set_topic_and_purpose_send_text() {
    let server = MockServer::start().await;
    mount(&server, "conversations.setTopic", ok_body(r#"{"ok":true}"#)).await;
    mount(
        &server,
        "conversations.setPurpose",
        ok_body(r#"{"ok":true}"#),
    )
    .await;
    let c = client(&server);
    c.set_topic("C0TEAM", "Ship it").await.unwrap();
    c.set_purpose("C0TEAM", "Why we exist").await.unwrap();
    let t = &requests(&server, "conversations.setTopic").await[0];
    assert_eq!(field(t, "channel").as_deref(), Some("C0TEAM"));
    assert_eq!(field(t, "topic").as_deref(), Some("Ship it"));
    let p = &requests(&server, "conversations.setPurpose").await[0];
    assert_eq!(field(p, "purpose").as_deref(), Some("Why we exist"));
}

#[tokio::test]
async fn archive_sends_channel() {
    let server = MockServer::start().await;
    mount(&server, "conversations.archive", ok_body(r#"{"ok":true}"#)).await;
    client(&server).archive("C0TEAM").await.unwrap();
    let sent = &requests(&server, "conversations.archive").await[0];
    assert_eq!(field(sent, "channel").as_deref(), Some("C0TEAM"));
}

#[tokio::test]
async fn unarchive_sends_channel_and_keeps_the_code() {
    let server = MockServer::start().await;
    mount(
        &server,
        "conversations.unarchive",
        slack_error("not_archived"),
    )
    .await;
    let refused = client(&server).unarchive("C0TEAM").await;
    assert!(
        matches!(&refused, Err(Error::Slack { code }) if code == "not_archived"),
        "{refused:?}"
    );
    let sent = &requests(&server, "conversations.unarchive").await[0];
    assert_eq!(field(sent, "channel").as_deref(), Some("C0TEAM"));
}

#[tokio::test]
async fn permissions_info_sends_json_names() {
    let server = MockServer::start().await;
    mount(
        &server,
        "permissions.info",
        ok_body(r#"{"ok":true,"allowed":["RENAME_CHANNEL"]}"#),
    )
    .await;
    let c = client(&server);
    let allowed = c
        .permissions_info(
            "U0ANN",
            Some("C0TEAM"),
            &["RENAME_CHANNEL", "ARCHIVE_CHANNEL"],
        )
        .await
        .unwrap();
    assert_eq!(allowed, ["RENAME_CHANNEL"]);
    c.permissions_info("U0ANN", None, &["RENAME_CHANNEL"])
        .await
        .unwrap();
    let sent = requests(&server, "permissions.info").await;
    assert_eq!(field(&sent[0], "user_id").as_deref(), Some("U0ANN"));
    assert_eq!(field(&sent[0], "channel_id").as_deref(), Some("C0TEAM"));
    assert_eq!(
        json_field(&sent[0], "permissions"),
        json!(["RENAME_CHANNEL", "ARCHIVE_CHANNEL"])
    );
    assert_eq!(field(&sent[1], "channel_id"), None);
}

#[tokio::test]
async fn set_presence_sends_away_or_auto() {
    let server = MockServer::start().await;
    mount(&server, "users.setPresence", ok_body(r#"{"ok":true}"#)).await;
    let c = client(&server);
    c.set_presence(true).await.unwrap();
    c.set_presence(false).await.unwrap();
    let sent = requests(&server, "users.setPresence").await;
    assert_eq!(field(&sent[0], "presence").as_deref(), Some("away"));
    assert_eq!(field(&sent[1], "presence").as_deref(), Some("auto"));
}

#[tokio::test]
async fn get_presence_reads_your_own() {
    let server = MockServer::start().await;
    let reply = r#"{"ok":true,"presence":"away","online":true,"auto_away":false,"manual_away":true,"connection_count":1,"last_activity":1419027078}"#;
    mount(&server, "users.getPresence", ok_body(reply)).await;
    let own = client(&server).users_get_presence().await.unwrap();
    assert_eq!(
        own,
        OwnPresence {
            presence: Presence::Away,
            manual_away: true
        }
    );
    // No `user`: yourself.
    let sent = requests(&server, "users.getPresence").await;
    assert_eq!(field(&sent[0], "user"), None);
}

#[tokio::test]
async fn get_presence_without_manual_away_is_an_error() {
    let server = MockServer::start().await;
    let reply = r#"{"ok":true,"presence":"away"}"#;
    mount(&server, "users.getPresence", ok_body(reply)).await;
    assert!(client(&server).users_get_presence().await.is_err());
}
