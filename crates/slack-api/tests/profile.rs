//! Full profiles, the team's profile fields, profile edits and group members against a local
//! `wiremock` server. No network.

mod common;

use std::collections::BTreeMap;

use common::{client, field, json_field, ok_body, requests, slack_error};
use serde_json::json;
use slack_api::{Error, FieldKind, FieldValue, ProfileChange};
use wiremock::matchers::path;
use wiremock::{Mock, MockServer, ResponseTemplate};

async fn mount(server: &MockServer, method: &str, response: ResponseTemplate) {
    server.reset().await;
    Mock::given(path(format!("/api/{method}")))
        .respond_with(response)
        .mount(server)
        .await;
}

fn profile_body(profile: serde_json::Value) -> ResponseTemplate {
    ok_body(&json!({"ok": true, "profile": profile}).to_string())
}

fn value(value: &str, alt: &str) -> FieldValue {
    FieldValue {
        value: value.into(),
        alt: alt.into(),
    }
}

#[tokio::test]
async fn profile_get_reads_the_profile() {
    let server = MockServer::start().await;
    mount(
        &server,
        "users.profile.get",
        profile_body(json!({
            "real_name": "Ada Example",
            "display_name": "ada",
            "title": "Engineer",
            "phone": "+1 555 0100",
            "email": "ada@example.com",
            "pronouns": "she/her",
            "start_date": "2021-03-15",
            "status_text": "Away",
            "status_emoji": ":palm_tree:",
            "status_expiration": "1800000000",
            "image_72": "https://avatars.slack-edge.com/72.png",
            "image_192": "https://avatars.slack-edge.com/192.png",
            "fields": {
                "Xf1": {"value": "Design", "alt": ""},
                "Xf2": {"value": ["a", "b"]},
                "Xf3": {"value": 7},
                "Xf4": {"value": "https://example.com", "alt": "Site"},
            },
        })),
    )
    .await;
    let p = client(&server).profile_get("U1").await.unwrap();
    assert_eq!(p.real_name.as_deref(), Some("Ada Example"));
    assert_eq!(p.display_name.as_deref(), Some("ada"));
    assert_eq!(p.title.as_deref(), Some("Engineer"));
    assert_eq!(p.phone.as_deref(), Some("+1 555 0100"));
    assert_eq!(p.email.as_deref(), Some("ada@example.com"));
    assert_eq!(p.pronouns.as_deref(), Some("she/her"));
    assert_eq!(p.start_date.as_deref(), Some("2021-03-15"));
    assert_eq!(p.status_text.as_deref(), Some("Away"));
    assert_eq!(p.status_emoji.as_deref(), Some(":palm_tree:"));
    assert_eq!(p.status_expiration, Some(1_800_000_000));
    assert_eq!(
        p.avatar_url.as_deref(),
        Some("https://avatars.slack-edge.com/192.png")
    );
    let expected = BTreeMap::from([
        ("Xf1".to_owned(), value("Design", "")),
        ("Xf2".to_owned(), value("a,b", "")),
        ("Xf4".to_owned(), value("https://example.com", "Site")),
    ]);
    assert_eq!(p.fields, expected);

    let sent = requests(&server, "users.profile.get").await;
    assert_eq!(field(&sent[0], "user").as_deref(), Some("U1"));
    assert_eq!(field(&sent[0], "include_labels"), None);
}

#[tokio::test]
async fn profile_fields_may_be_null_empty_or_missing() {
    let server = MockServer::start().await;
    for profile in [
        json!({"fields": null, "title": 3}),
        json!({"fields": []}),
        json!({"email": ""}),
    ] {
        mount(&server, "users.profile.get", profile_body(profile)).await;
        let p = client(&server).profile_get("U1").await.unwrap();
        assert!(p.fields.is_empty());
        assert_eq!(p.email, None);
        assert_eq!(p.title, None);
    }
}

#[tokio::test]
async fn team_profile_reads_fields_and_sections() {
    let server = MockServer::start().await;
    mount(
        &server,
        "team.profile.get",
        profile_body(json!({
            "fields": [
                {"id": "Xf1", "ordering": 2, "label": "Department", "hint": "Where",
                 "type": "options_list", "possible_values": ["Design", "Product"],
                 "options": {"is_scim": true, "is_protected": false},
                 "is_hidden": false, "section_id": "S1"},
                {"id": "Xf2", "ordering": "3", "label": "New", "type": "hologram",
                 "possible_values": null, "options": null, "is_hidden": true},
                {"label": "no id"},
            ],
            "sections": [
                {"id": "S1", "label": "About me", "order": 1, "is_hidden": false,
                 "section_type": "custom"},
            ],
        })),
    )
    .await;
    let team = client(&server).team_profile().await.unwrap();
    assert_eq!(team.fields.len(), 2);
    let first = &team.fields[0];
    assert_eq!((first.id.as_str(), first.ordering), ("Xf1", 2));
    assert_eq!(first.label, "Department");
    assert_eq!(first.hint, "Where");
    assert_eq!(first.kind, FieldKind::OptionsList);
    assert_eq!(first.possible_values, ["Design", "Product"]);
    assert!(first.is_scim && !first.is_protected && !first.is_hidden);
    assert_eq!(first.section_id, "S1");
    let second = &team.fields[1];
    assert_eq!(second.kind, FieldKind::Text);
    assert_eq!(second.ordering, 3);
    assert!(second.is_hidden && second.possible_values.is_empty());
    let section = &team.sections[0];
    assert_eq!((section.id.as_str(), section.order), ("S1", 1));
    assert_eq!(section.label, "About me");
    assert_eq!(section.section_type, "custom");

    let sent = requests(&server, "team.profile.get").await;
    assert_eq!(field(&sent[0], "visibility").as_deref(), Some("visible"));
}

#[tokio::test]
async fn profile_set_sends_only_changed_keys() {
    let server = MockServer::start().await;
    mount(
        &server,
        "users.profile.set",
        profile_body(json!({"title": "Lead"})),
    )
    .await;
    let change = ProfileChange {
        title: Some("Lead".into()),
        phone: Some(String::new()),
        ..Default::default()
    };
    let answer = client(&server).profile_set(&change).await.unwrap();
    assert_eq!(answer.title.as_deref(), Some("Lead"));
    let sent = requests(&server, "users.profile.set").await;
    assert_eq!(
        json_field(&sent[0], "profile"),
        json!({"title": "Lead", "phone": ""})
    );

    let change = ProfileChange {
        real_name: Some("Ada Example".into()),
        display_name: Some("ada".into()),
        fields: BTreeMap::from([("Xf1".to_owned(), value("Design", ""))]),
        ..Default::default()
    };
    client(&server).profile_set(&change).await.unwrap();
    let sent = requests(&server, "users.profile.set").await;
    assert_eq!(
        json_field(&sent[1], "profile"),
        json!({
            "real_name": "Ada Example",
            "display_name": "ada",
            "fields": {"Xf1": {"value": "Design", "alt": ""}},
        })
    );
}

#[tokio::test]
async fn usergroup_users_lists_ids() {
    let server = MockServer::start().await;
    mount(
        &server,
        "usergroups.users.list",
        ok_body(r#"{"ok":true,"users":["U1","U2",3]}"#),
    )
    .await;
    let ids = client(&server).usergroup_users("S1").await.unwrap();
    assert_eq!(ids, ["U1", "U2"]);
    let sent = requests(&server, "usergroups.users.list").await;
    assert_eq!(field(&sent[0], "usergroup").as_deref(), Some("S1"));
}

/// An answer without what was asked for is not an empty one.
#[tokio::test]
async fn a_reply_without_the_data_is_an_error() {
    let server = MockServer::start().await;
    let c = client(&server);
    for method in [
        "users.profile.get",
        "team.profile.get",
        "users.profile.set",
        "usergroups.users.list",
    ] {
        mount(&server, method, ok_body(r#"{"ok":true}"#)).await;
        let err = match method {
            "users.profile.get" => c.profile_get("U1").await.unwrap_err(),
            "team.profile.get" => c.team_profile().await.unwrap_err(),
            "users.profile.set" => c.profile_set(&Default::default()).await.unwrap_err(),
            _ => c.usergroup_users("S1").await.unwrap_err(),
        };
        assert!(matches!(err, Error::Decode(_)), "{method}: {err}");
    }
}

#[tokio::test]
async fn each_error_becomes_its_code() {
    let server = MockServer::start().await;
    let c = client(&server);
    for code in [
        "reserved_name",
        "name_not_allowed",
        "invalid_starts_with_at",
        "username_same",
        "not_admin",
        "no_permission",
        "permission_denied",
        "cannot_update_admin_user",
        "org_login_required",
        "invalid_profile",
        "profile_set_failed",
        "partial_profile_set_failed",
        "too_long",
    ] {
        mount(&server, "users.profile.set", slack_error(code)).await;
        let err = c.profile_set(&Default::default()).await.unwrap_err();
        assert!(matches!(&err, Error::Slack { code: got } if got == code));
    }
    mount(&server, "users.profile.set", slack_error("ratelimited")).await;
    let err = c.profile_set(&Default::default()).await.unwrap_err();
    assert!(matches!(err, Error::RateLimited { .. }));
    for code in ["no_such_subteam", "plan_upgrade_required"] {
        mount(&server, "usergroups.users.list", slack_error(code)).await;
        let err = c.usergroup_users("S1").await.unwrap_err();
        assert!(matches!(&err, Error::Slack { code: got } if got == code));
    }
}

#[tokio::test]
async fn debug_shows_no_private_value() {
    let server = MockServer::start().await;
    let profile = json!({
        "real_name": "secret-name", "display_name": "secret-handle", "title": "secret-title",
        "phone": "secret-phone", "email": "secret@example.com", "pronouns": "secret-pronouns",
        "start_date": "secret-date", "status_text": "secret-status",
        "status_emoji": ":secret:", "image_192": "https://example.com/secret.png",
        "fields": {"Xf1": {"value": "secret-value", "alt": "secret-alt"}},
    });
    mount(&server, "users.profile.get", profile_body(profile)).await;
    let p = client(&server).profile_get("U1").await.unwrap();
    let change = ProfileChange {
        real_name: Some("secret-name".into()),
        display_name: Some("secret-handle".into()),
        title: Some("secret-title".into()),
        phone: Some("secret-phone".into()),
        fields: p.fields.clone(),
    };
    let shown = format!("{p:?} {p:#?} {change:?} {:?}", p.fields);
    assert!(!shown.contains("secret"), "{shown}");
}
