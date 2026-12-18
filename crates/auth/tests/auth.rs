//! Synthetic data only: no real tokens, cookies or workspaces.

use secrecy::{ExposeSecret, SecretString};
use slack_auth::{HelperOutput, StoredSession, parse_helper_output, parse_local_config};
use url::Url;

const LOCAL_CONFIG: &str = r#"{
  "teams": {
    "T0000AAAA": {
      "id": "T0000AAAA",
      "name": "Acme",
      "url": "https://acme.slack.com/",
      "domain": "acme",
      "token": "xoxc-fake-acme"
    },
    "T0000BBBB": {
      "id": "T0000BBBB",
      "name": "Beta Corp",
      "url": "https://beta.slack.com/",
      "token": "xoxc-fake-beta"
    },
    "T0000CCCC": {
      "id": "T0000CCCC",
      "name": "Signed Out",
      "url": "https://gamma.slack.com/"
    },
    "T0000DDDD": {
      "id": "T0000DDDD",
      "name": "Empty Token",
      "url": "https://delta.slack.com/",
      "token": ""
    }
  },
  "lastActiveTeamId": "T0000AAAA"
}"#;

#[test]
fn parse_local_config_extracts_all_teams() {
    let teams = parse_local_config(LOCAL_CONFIG);
    let summary: Vec<(&str, &str, &str, &str)> = teams
        .iter()
        .map(|t| {
            (
                t.id.as_str(),
                t.name.as_str(),
                t.url.as_str(),
                t.token.expose_secret(),
            )
        })
        .collect();
    assert_eq!(
        summary,
        vec![
            (
                "T0000AAAA",
                "Acme",
                "https://acme.slack.com/",
                "xoxc-fake-acme"
            ),
            (
                "T0000BBBB",
                "Beta Corp",
                "https://beta.slack.com/",
                "xoxc-fake-beta"
            ),
        ]
    );
}

#[test]
fn parse_local_config_skips_teams_without_token() {
    let teams = parse_local_config(LOCAL_CONFIG);
    assert!(
        teams
            .iter()
            .all(|t| t.id != "T0000CCCC" && t.id != "T0000DDDD")
    );
    assert!(parse_local_config(r#"{"teams":{}}"#).is_empty());
    assert!(parse_local_config("not json").is_empty());
    assert!(parse_local_config("null").is_empty());
}

#[test]
fn stored_session_debug_redacts_secrets() {
    let session = StoredSession {
        team_id: "T0000AAAA".into(),
        team_name: "Acme".into(),
        team_url: Url::parse("https://acme.slack.com/").unwrap(),
        token: SecretString::from("xoxc-fake-secret-token"),
        d_cookie: SecretString::from("xoxd-fake-secret-cookie"),
    };
    let debug = format!("{session:?}");
    assert!(debug.contains("T0000AAAA"));
    assert!(!debug.contains("xoxc-fake-secret-token"), "{debug}");
    assert!(!debug.contains("xoxd-fake-secret-cookie"), "{debug}");

    let output = HelperOutput::from_capture(LOCAL_CONFIG, "xoxd-fake-secret-cookie").unwrap();
    let debug = format!("{output:?}");
    assert!(!debug.contains("xoxc-fake"), "{debug}");
    assert!(!debug.contains("xoxd-fake-secret-cookie"), "{debug}");
}

#[test]
fn helper_output_parses_into_sessions() {
    // Build the output the way the helper does, then read it back the way the app does.
    let output = HelperOutput::from_capture(LOCAL_CONFIG, "xoxd-fake%2Fcookie").unwrap();
    let stdout = output.to_json();
    let sessions = parse_helper_output(stdout.as_bytes()).unwrap();

    assert_eq!(sessions.len(), 2);
    let acme = &sessions[0];
    assert_eq!(acme.team_id, "T0000AAAA");
    assert_eq!(acme.team_name, "Acme");
    assert_eq!(acme.team_url.as_str(), "https://acme.slack.com/");
    assert_eq!(acme.token.expose_secret(), "xoxc-fake-acme");
    assert_eq!(acme.d_cookie.expose_secret(), "xoxd-fake%2Fcookie");
    assert_eq!(sessions[1].team_id, "T0000BBBB");
    assert_eq!(sessions[1].d_cookie.expose_secret(), "xoxd-fake%2Fcookie");

    // The wire format is the one the plan names.
    let raw: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    let mut keys: Vec<&str> = raw["teams"][0]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort();
    assert_eq!(keys, ["d_cookie", "id", "name", "token", "url"]);

    // No capture without a cookie or without a team that has a token.
    assert!(HelperOutput::from_capture(LOCAL_CONFIG, "").is_none());
    assert!(HelperOutput::from_capture(r#"{"teams":{}}"#, "xoxd-fake").is_none());
}

#[test]
fn bad_helper_output_error_never_echoes_content() {
    let stdout = br#"{"teams":[{"id":"T1","name":"A","url":"not a url","token":"xoxc-leak","d_cookie":"xoxd-leak"}]}"#;
    let err = parse_helper_output(stdout).unwrap_err();
    let text = format!("{err} {err:?}");
    assert!(!text.contains("leak"), "{text}");

    let err = parse_helper_output(b"{\"teams\": \"xoxc-leak\"}").unwrap_err();
    let text = format!("{err} {err:?}");
    assert!(!text.contains("leak"), "{text}");
}

#[test]
fn helper_output_rejects_non_slack_team_url() {
    let team = |id: &str, url: &str| {
        format!(
            r#"{{"id":"{id}","name":"N","url":"{url}","token":"xoxc-fake","d_cookie":"xoxd-fake"}}"#
        )
    };
    let output = |teams: &[String]| format!(r#"{{"teams":[{}]}}"#, teams.join(","));

    // Only foreign or plain http teams: nothing left, so an error.
    let bad = output(&[
        team("T1", "http://acme.slack.com/"),
        team("T2", "https://evil.example.com/"),
        team("T3", "https://slack.com.evil.example/"),
        team("T4", "https://evilslack.com/"),
    ]);
    assert!(parse_helper_output(bad.as_bytes()).is_err());
    assert!(parse_helper_output(br#"{"teams":[]}"#).is_err());

    // A foreign team is skipped, the Slack ones stay.
    let mixed = output(&[
        team("T1", "https://evil.example.com/"),
        team("T2", "https://acme.slack.com/"),
        team("T3", "https://slack.com/"),
    ]);
    let ids: Vec<String> = parse_helper_output(mixed.as_bytes())
        .unwrap()
        .into_iter()
        .map(|s| s.team_id)
        .collect();
    assert_eq!(ids, ["T2", "T3"]);

    // The local config parser skips them the same way.
    let config = r#"{"teams":{
      "T1":{"id":"T1","url":"http://acme.slack.com/","token":"xoxc-fake"},
      "T2":{"id":"T2","url":"https://evil.example.com/","token":"xoxc-fake"},
      "T3":{"id":"T3","url":"https://acme.slack.com/","token":"xoxc-fake"}
    }}"#;
    let ids: Vec<String> = parse_local_config(config)
        .into_iter()
        .map(|t| t.id)
        .collect();
    assert_eq!(ids, ["T3"]);
}
