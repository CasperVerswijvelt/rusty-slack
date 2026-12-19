//! Round trip through the real platform secret store (Keychain, Credential
//! Manager, Secret Service). Ignored: it writes to the user's store and can
//! prompt. Run it by hand on a machine with a store and no session to lose:
//! `cargo test -p slack-auth --test platform_store -- --ignored`.
//! Agents and CI never run it.

use secrecy::{ExposeSecret, SecretString};
use slack_auth::{KeychainStore, SessionStore, StoredSession};
use url::Url;

/// Not a real team id, so it never collides with a signed-in workspace.
const TEAM: &str = "TRUSTYSLACKROUNDTRIP";

#[test]
#[ignore = "writes to the real platform secret store"]
fn platform_store_round_trip() {
    let dir = std::env::temp_dir().join(format!("slack-auth-platform-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let store = KeychainStore::with_data_dir(&dir);
    let session = StoredSession {
        team_id: TEAM.into(),
        team_name: "Round trip".into(),
        team_url: Url::parse("https://round-trip.slack.com/").unwrap(),
        token: SecretString::from("xoxc-fake-round-trip".to_owned()),
        d_cookie: SecretString::from("fake-d-cookie".to_owned()),
    };

    store.save(&session).unwrap();
    let loaded = store.load_all().unwrap();
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded[0].team_id, TEAM);
    assert_eq!(loaded[0].token.expose_secret(), "xoxc-fake-round-trip");
    assert_eq!(loaded[0].d_cookie.expose_secret(), "fake-d-cookie");

    store.delete(TEAM).unwrap();
    assert!(store.load_all().unwrap().is_empty());
    // A second delete finds no item and still succeeds.
    store.delete(TEAM).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}
