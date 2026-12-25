//! Phase 8 Do Not Disturb and notification pref writes against a local `wiremock` server.
//! Fake ids, no network.

mod common;

use common::{client, field, json_field, ok_body, requests};
use serde_json::json;
use slack_api::NotifyTarget;
use wiremock::matchers::path;
use wiremock::{Mock, MockServer, ResponseTemplate};

async fn mount(server: &MockServer, api_method: &str, response: ResponseTemplate) {
    Mock::given(path(format!("/api/{api_method}")))
        .respond_with(response)
        .mount(server)
        .await;
}

#[tokio::test]
async fn dnd_info_parses_snooze_and_schedule() {
    let server = MockServer::start().await;
    mount(
        &server,
        "dnd.info",
        ok_body(
            &json!({"ok": true, "dnd_enabled": true, "next_dnd_start_ts": 1700050000,
                    "next_dnd_end_ts": 1700080000, "snooze_enabled": true,
                    "snooze_endtime": 1700003600, "snooze_remaining": 3000})
            .to_string(),
        ),
    )
    .await;
    let info = client(&server).dnd_info().await.unwrap();
    assert!(info.dnd_enabled && info.snooze_enabled && !info.snooze_indefinite);
    assert_eq!(info.next_start, Some(1_700_050_000));
    assert_eq!(info.next_end, Some(1_700_080_000));
    assert_eq!(info.snooze_end, Some(1_700_003_600));
    server.reset().await;
    // Off: the snooze fields are missing; an indefinite pause has a zero end.
    mount(
        &server,
        "dnd.info",
        ok_body(
            &json!({"ok": true, "dnd_enabled": false, "next_dnd_start_ts": 1,
                    "next_dnd_end_ts": 2, "snooze_enabled": true, "snooze_endtime": 0,
                    "snooze_is_indefinite": true})
            .to_string(),
        ),
    )
    .await;
    let info = client(&server).dnd_info().await.unwrap();
    assert!(!info.dnd_enabled && info.snooze_enabled && info.snooze_indefinite);
    assert_eq!(info.snooze_end, None);
}

#[tokio::test]
async fn dnd_info_of_someone_sends_the_user() {
    let server = MockServer::start().await;
    let body = json!({"ok": true, "dnd_enabled": true, "next_dnd_start_ts": 1700050000,
        "next_dnd_end_ts": 1700080000});
    mount(&server, "dnd.info", ok_body(&body.to_string())).await;
    let info = client(&server).dnd_info_of("U2").await.unwrap();
    assert!(info.dnd_enabled && !info.snooze_enabled);
    assert_eq!(info.next_end, Some(1_700_080_000));
    let sent = &requests(&server, "dnd.info").await[0];
    assert_eq!(field(sent, "user").as_deref(), Some("U2"));
}

#[tokio::test]
async fn set_snooze_sends_minutes() {
    let server = MockServer::start().await;
    mount(
        &server,
        "dnd.setSnooze",
        ok_body(
            r#"{"ok":true,"snooze_enabled":true,"snooze_endtime":1700001800,"snooze_remaining":1800}"#,
        ),
    )
    .await;
    mount(
        &server,
        "dnd.endSnooze",
        ok_body(r#"{"ok":true,"dnd_enabled":true}"#),
    )
    .await;
    let c = client(&server);
    let info = c.dnd_set_snooze(30).await.unwrap();
    assert!(info.snooze_enabled);
    assert_eq!(info.snooze_end, Some(1_700_001_800));
    c.dnd_end_snooze().await.unwrap();
    let sent = &requests(&server, "dnd.setSnooze").await[0];
    assert_eq!(field(sent, "num_minutes").as_deref(), Some("30"));
    assert_eq!(requests(&server, "dnd.endSnooze").await.len(), 1);
}

#[tokio::test]
async fn prefs_set_many_sends_json() {
    let server = MockServer::start().await;
    mount(&server, "users.prefs.set", ok_body(r#"{"ok":true}"#)).await;
    let prefs = json!({"dnd_enabled": true, "dnd_start_hour": "9:00"});
    client(&server)
        .prefs_set_many(prefs.as_object().unwrap())
        .await
        .unwrap();
    let sent = &requests(&server, "users.prefs.set").await[0];
    assert_eq!(json_field(sent, "prefs"), prefs);
    assert_eq!(field(sent, "name"), None);
}

#[tokio::test]
async fn set_notification_channel_sends_channel_and_sync() {
    let server = MockServer::start().await;
    mount(
        &server,
        "users.prefs.setNotifications",
        ok_body(r#"{"ok":true}"#),
    )
    .await;
    client(&server)
        .prefs_set_notification(
            "desktop",
            "mentions_dms",
            &NotifyTarget::Channel("C0TEAM".into()),
            true,
        )
        .await
        .unwrap();
    let sent = &requests(&server, "users.prefs.setNotifications").await[0];
    assert_eq!(field(sent, "name").as_deref(), Some("desktop"));
    assert_eq!(field(sent, "value").as_deref(), Some("mentions_dms"));
    assert_eq!(field(sent, "channel_id").as_deref(), Some("C0TEAM"));
    assert_eq!(field(sent, "global").as_deref(), Some("false"));
    assert_eq!(field(sent, "sync").as_deref(), Some("true"));
}

#[tokio::test]
async fn set_notification_global_sends_global_true() {
    let server = MockServer::start().await;
    mount(
        &server,
        "users.prefs.setNotifications",
        ok_body(r#"{"ok":true}"#),
    )
    .await;
    client(&server)
        .prefs_set_notification(
            "global_keywords",
            "deploy,ship",
            &NotifyTarget::Global,
            false,
        )
        .await
        .unwrap();
    let sent = &requests(&server, "users.prefs.setNotifications").await[0];
    assert_eq!(field(sent, "name").as_deref(), Some("global_keywords"));
    assert_eq!(field(sent, "value").as_deref(), Some("deploy,ship"));
    assert_eq!(field(sent, "global").as_deref(), Some("true"));
    assert_eq!(field(sent, "sync").as_deref(), Some("false"));
    assert_eq!(field(sent, "channel_id"), None);
}
