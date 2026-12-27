//! A cache file that is damaged or cannot be opened, at launch and offline.

use crate::launch::{FakeSessions, cache_with, launch_all, stop};
use crate::sync_support::*;
use slack_core::{Command, Status};
use slack_store::Store;
use std::path::Path;
use std::time::Duration;

/// Overwrites the first page of `name`, and says that the file changed, so an open connection
/// reads it again.
fn damage(cache: &Path, name: &str) {
    let db = rusqlite::Connection::open(cache).unwrap();
    let sql = "SELECT rootpage FROM sqlite_master WHERE name = ?1";
    let page: usize = db.query_row(sql, [name], |r| r.get(0)).unwrap();
    let size: usize = db.query_row("PRAGMA page_size", [], |r| r.get(0)).unwrap();
    drop(db);
    let mut bytes = std::fs::read(cache).unwrap();
    bytes[(page - 1) * size..page * size].fill(0xff);
    bytes[24..28].fill(0x7f);
    std::fs::write(cache, bytes).unwrap();
}

/// Offline too: a damaged cache gives back what was typed and says so.
#[test]
fn a_damaged_cache_gives_back_drafts_and_unsent_messages() {
    let (_tmp, dir) = scratch();
    cache_with(&dir, "TA", "CA1", "alpha-room");
    let cache = dir.join("cache-TA.sqlite");
    let store = Store::open(&cache).unwrap();
    store.save_draft("CA1", "typed", 1).unwrap();
    let unsent = slack_store::OutboxRecord {
        channel: "CA1".into(),
        thread_ts: None,
        user: None,
        ts: "1700000000.000100".into(),
        text: "not sent".into(),
        broadcast: false,
        files: false,
        rich: None,
    };
    store.put_outbox(&unsent).unwrap();
    drop(store);
    // Shorter than it says.
    let size = std::fs::metadata(&cache).unwrap().len();
    let file = std::fs::OpenOptions::new().write(true).open(&cache);
    file.unwrap().set_len(size - 4096).unwrap();
    let sessions = FakeSessions::new(&["TA"], &["TA"]);
    let (cores, rx) = launch_all(&dir, sessions);
    let v = wait_for(&cores[0], &rx, |v| v.toast.is_some());
    assert!(v.toast.as_ref().unwrap().text.contains("was damaged"));
    assert_eq!(v.drafts.get("CA1").map(String::as_str), Some("typed"));
    assert!(dir.join("cache-TA.sqlite.damaged").exists());
    stop(cores, rx);
    let texts = Store::open(&cache).unwrap().outbox().unwrap();
    assert_eq!(texts[0].1.text, "not sent");
}

/// Said at once, not only after a sync that offline never comes.
#[test]
fn a_cache_that_cannot_be_opened_is_said_offline() {
    let (_tmp, dir) = scratch();
    let cache = dir.join("cache-TA.sqlite");
    std::fs::create_dir(&cache).unwrap();
    let (cores, rx) = launch_all(&dir, FakeSessions::new(&["TA"], &["TA"]));
    let v = wait_for(&cores[0], &rx, |v| v.toast.is_some());
    assert!(v.toast.as_ref().unwrap().text.contains("Cache unavailable"));
    stop(cores, rx);
    assert!(cache.is_dir(), "left alone");
}

/// The drafts' index alone is damaged: the drafts are all shown.
#[test]
fn a_damaged_index_hides_no_draft() {
    let (_tmp, dir) = scratch();
    cache_with(&dir, "TA", "CA1", "alpha-room");
    let cache = dir.join("cache-TA.sqlite");
    let store = Store::open(&cache).unwrap();
    store.save_draft("CA1", "typed", 1).unwrap();
    drop(store);
    damage(&cache, "sqlite_autoindex_drafts_1");
    let (cores, rx) = launch_all(&dir, FakeSessions::new(&["TA"], &["TA"]));
    let v = wait_for(&cores[0], &rx, |v| v.toast.is_some());
    assert_eq!(v.drafts.get("CA1").map(String::as_str), Some("typed"));
    stop(cores, rx);
}

/// Damage met while there is no session: what was typed before it and after is kept.
#[test]
fn damage_without_a_session_costs_no_draft() {
    let (_tmp, dir) = scratch();
    cache_with(&dir, "TA", "CA1", "alpha-room");
    let cache = dir.join("cache-TA.sqlite");
    let (cores, rx) = launch_all(&dir, FakeSessions::new(&["TA"], &[]));
    wait_for(&cores[0], &rx, |v| v.status == Status::NoSession);
    let type_and_flush = |key: &str| {
        cores[0].send(Command::SaveDraft {
            key: key.into(),
            text: "typed".into(),
        });
        assert!(cores[0].flush_drafts_within(Duration::from_secs(20)));
    };
    type_and_flush("CA1");
    damage(&cache, "drafts");
    type_and_flush("CA2");
    type_and_flush("CA3");
    stop(cores, rx);
    let drafts = Store::open(&cache).unwrap().drafts_timed().unwrap();
    let keys: Vec<&str> = drafts.iter().map(|d| d.0.as_str()).collect();
    assert_eq!(keys, ["CA1", "CA2", "CA3"]);
}
