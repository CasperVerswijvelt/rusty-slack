//! Dialog events: with the view nested, and with the id only.

use std::time::Duration;

use serde_json::{Value, json};
use slack_api::{ClientToken, Event};

use crate::support::{connected, next_event};

fn view() -> Value {
    serde_json::from_str(include_str!("../fixtures/view.json")).unwrap()
}

#[tokio::test]
async fn view_opened_reads_the_view_before_the_event() {
    let (_server, mut gateway, mut conn) = connected().await;
    conn.send(
        json!({"type": "view_opened", "view_id": "V0SECRETB", "root_view_id": "V0SECRETA",
        "previous_view_id": "V0SECRETA", "client_token": "web-1700000300123",
        "timeout_range": 10000, "view_type": "modal", "title": "Old title", "close": "Not now",
        "app_id": null, "app_installed_team_id": null, "channel_id": "C0GENERAL",
        "view": view(), "event_ts": "1700000301.000100"}),
    )
    .await;
    let event = next_event(&mut gateway).await;
    let shown = format!("{event:?}");
    let Event::ViewOpened(e) = event else {
        panic!("{shown}")
    };
    assert_eq!(e.view_id, "V0SECRETB");
    assert_eq!(e.root_id.as_deref(), Some("V0SECRETA"));
    assert_eq!(e.previous_id.as_deref(), Some("V0SECRETA"));
    assert_eq!(
        e.client_token,
        Some(ClientToken("web-1700000300123".into()))
    );
    assert_eq!(e.timeout, Some(Duration::from_secs(10)));
    assert_eq!(e.view_type.as_deref(), Some("modal"));
    assert_eq!(e.title, Some("New poll".into()));
    assert_eq!(e.close, Some("Not now".into()));
    assert_eq!(e.app_id.as_deref(), Some("A0POLLS"));
    assert_eq!(e.app_team_id.as_deref(), Some("T0EXAMPLE"));
    assert_eq!(e.channel.as_deref(), Some("C0GENERAL"));
    assert_eq!(e.view.unwrap().blocks.len(), 14);
    for secret in ["SECRET", "secret", "web-", "2031", "New poll"] {
        assert!(!shown.contains(secret), "{secret} in {shown}");
    }
}

#[tokio::test]
async fn view_updated_reads_its_view() {
    let (_server, mut gateway, mut conn) = connected().await;
    conn.send(
        json!({"type": "view_updated", "view_id": "V0SECRETB", "app_id": "A0POLLS",
        "app_installed_team_id": "T0EXAMPLE", "view": view()}),
    )
    .await;
    let Event::ViewUpdated(e) = next_event(&mut gateway).await else {
        panic!("not an update")
    };
    assert_eq!(e.view_id, "V0SECRETB");
    assert_eq!(e.app_id.as_deref(), Some("A0POLLS"));
    assert_eq!(e.app_team_id.as_deref(), Some("T0EXAMPLE"));
    assert_eq!(e.view.unwrap().id, "V0SECRETB");
}

#[tokio::test]
async fn a_dialog_event_without_a_view_keeps_the_id() {
    let (_server, mut gateway, mut conn) = connected().await;
    conn.send(json!({"type": "view_opened", "view": null}))
        .await; // No id: skipped.
    conn.send(
        json!({"type": "view_opened", "view_id": "V1", "title": "Loading",
        "client_token": "web-1"}),
    )
    .await;
    conn.send(json!({"type": "view_updated", "view_id": "V1", "view": null}))
        .await;
    let Event::ViewOpened(e) = next_event(&mut gateway).await else {
        panic!("not an open")
    };
    assert_eq!((e.view_id.as_str(), e.view), ("V1", None));
    assert_eq!(e.title, Some("Loading".into()));
    let Event::ViewUpdated(e) = next_event(&mut gateway).await else {
        panic!("not an update")
    };
    assert_eq!((e.view_id.as_str(), e.view), ("V1", None));
}
