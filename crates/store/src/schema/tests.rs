//! What a cache file keeps when it is opened: every row, or every row of the kept tables.

use super::*;
use crate::Store;
use rusqlite::Connection;
use rusqlite::types::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

type Rows = BTreeMap<String, Vec<Vec<Value>>>;

/// Every row of every table.
fn rows(db: &Connection) -> Rows {
    let mut names = db
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'")
        .unwrap();
    let names = names.query_map([], |r| r.get::<_, String>(0)).unwrap();
    let read = |table: &str| {
        let mut st = db.prepare(&format!("SELECT * FROM {table}")).unwrap();
        let columns = st.column_count();
        let rows = st.query_map([], |r| (0..columns).map(|i| r.get(i)).collect());
        rows.unwrap().map(Result::unwrap).collect()
    };
    names
        .map(Result::unwrap)
        .map(|t| (t.clone(), read(&t)))
        .collect()
}

/// A cache file with a row in every table there is, so a new table is in it too.
fn filled(dir: &Path) -> (PathBuf, Rows) {
    let path = dir.join("cache.sqlite");
    drop(Store::open(&path).unwrap());
    let db = Connection::open(&path).unwrap();
    for table in rows(&db).keys() {
        let mut columns = db
            .prepare(&format!("SELECT type FROM pragma_table_info('{table}')"))
            .unwrap();
        let values: Vec<_> = columns
            .query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .map(|t| if t.unwrap() == "INTEGER" { "1" } else { "'x'" })
            .collect();
        let values = values.join(", ");
        db.execute(&format!("INSERT INTO {table} VALUES ({values})"), [])
            .unwrap();
    }
    let all = rows(&db);
    assert!(all.values().all(|r| r.len() == 1), "{all:?}");
    (path, all)
}

fn has_index(db: &Connection) -> bool {
    db.prepare("SELECT 1 FROM sqlite_master WHERE type = 'index' AND name = 'messages_thread'")
        .unwrap()
        .exists([])
        .unwrap()
}

#[test]
fn a_cache_without_the_thread_index_gets_it_and_keeps_every_row() {
    let tmp = tempfile::tempdir().unwrap();
    let (path, before) = filled(tmp.path());
    for (table, _) in KEPT {
        assert!(before.contains_key(table), "{table}");
    }
    let db = Connection::open(&path).unwrap();
    db.execute_batch("DROP INDEX messages_thread").unwrap();
    drop(Store::open(&path).unwrap());
    assert!(has_index(&db));
    assert_eq!(rows(&db), before);
}

/// The index only makes reads faster: opening goes on without it, and the next open adds it.
#[test]
fn a_cache_in_use_by_another_process_opens_without_the_thread_index() {
    for held in ["BEGIN IMMEDIATE", "BEGIN; SELECT count(*) FROM messages"] {
        let tmp = tempfile::tempdir().unwrap();
        let (path, before) = filled(tmp.path());
        let db = Connection::open(&path).unwrap();
        db.execute_batch("DROP INDEX messages_thread").unwrap();
        db.execute_batch(held).unwrap();
        let store = Store::open(&path).unwrap();
        assert!(!has_index(&db), "{held}");
        assert_eq!(store.drafts_timed().unwrap().len(), 1, "{held}");
        db.execute_batch("COMMIT").unwrap();
        store.set_pref("later", "write").unwrap();
        store
            .conn
            .execute("DELETE FROM prefs WHERE name = 'later'", [])
            .unwrap();
        drop(store);
        drop(Store::open(&path).unwrap());
        assert!(has_index(&db), "{held}");
        assert_eq!(rows(&db), before, "{held}");
    }
}

/// Dropping a table loses what only this computer knows, so that is decided for each one.
#[test]
fn every_table_is_kept_or_disposable() {
    let kept = KEPT.iter().map(|(table, _)| *table);
    let mut listed: Vec<&str> = kept.chain(DISPOSABLE.map(|(table, _)| table)).collect();
    listed.sort();
    let tables = rows(&Store::open_in_memory().unwrap().conn);
    for table in tables.keys() {
        assert!(
            listed.contains(&table.as_str()),
            "classify {table} in schema.rs: DISPOSABLE when Slack can give all of it back, else KEPT"
        );
    }
    assert!(
        tables.keys().eq(&listed),
        "listed twice or gone: {listed:?}"
    );
}

/// A file of version 22 keeps the user's choices, opened by that version or a later one.
/// Marked 22 or 21, it is a file from before a bump.
#[test]
fn a_version_22_file_keeps_what_only_this_computer_knows() {
    for version in [22, 21] {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("cache.sqlite");
        let db = Connection::open(&path).unwrap();
        db.execute_batch(include_str!("v22.sql")).unwrap();
        db.pragma_update(None, "user_version", version).unwrap();
        let before = rows(&db);
        let s = Store::open(&path).unwrap();
        for (name, value) in [
            ("sidebar_show", "unreads"),
            ("sidebar_hide_muted", "true"),
            ("dms_unreads", "true"),
        ] {
            assert_eq!(s.pref(name).unwrap().as_deref(), Some(value), "{name}");
        }
        assert_eq!(s.collapsed().unwrap(), ["L1"]);
        assert_eq!(s.recents().unwrap(), ["C2", "C1"]);
        assert_eq!(s.searches().unwrap(), ["roadmap", "budget"]);
        assert_eq!(s.sidebar_local("order").unwrap().unwrap(), r#"["L1"]"#);
        assert_eq!(s.drafts_timed().unwrap().len(), 1);
        assert_eq!(s.outbox().unwrap().len(), 1);
        assert_eq!(s.unsent().unwrap().len(), 1);
        assert_eq!(s.downloads().unwrap().len(), 1);
        assert_eq!(s.scheduled_thread("Q1").unwrap().unwrap(), "1.000001");
        assert_eq!(s.status_recents().unwrap().len(), 1);
        assert_eq!(s.status_pause().unwrap(), Some(1_700_000_000));
        // Still writable as this version writes them.
        s.set_pref("sidebar_show", "all").unwrap();
        s.set_collapsed("L1", false).unwrap();
        s.touch_recent("C1", 12).unwrap();
        s.touch_search("budget", 12).unwrap();
        assert_eq!(s.recents().unwrap(), ["C1", "C2"]);
        assert!(s.muted().unwrap().is_empty());
        assert!(s.sections().unwrap().is_empty());
        assert!(before.contains_key("muted"));
    }
}

#[test]
fn a_version_change_keeps_every_kept_table_and_drops_the_rest() {
    for version in [VERSION - 1, VERSION + 1] {
        let tmp = tempfile::tempdir().unwrap();
        let (path, before) = filled(tmp.path());
        let db = Connection::open(&path).unwrap();
        db.pragma_update(None, "user_version", version).unwrap();
        drop(Store::open(&path).unwrap());
        assert!(has_index(&db));
        let after = rows(&db);
        assert!(after.keys().eq(before.keys()));
        for (table, rows) in &after {
            if KEPT.iter().any(|(kept, _)| kept == table) {
                assert_eq!(rows, &before[table], "{table}");
            } else {
                assert!(rows.is_empty(), "{table}");
            }
        }
    }
}

#[test]
fn a_thread_is_read_and_replaced_through_its_index() {
    let store = Store::open_in_memory().unwrap();
    for sql in [crate::thread_sql(), crate::DROP_REPLIES.into()] {
        let mut st = store
            .conn
            .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
            .unwrap();
        let plan: Vec<String> = st
            .query_map(["C1", "1.000001"], |r| r.get(3))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        let plan = plan.join("; ");
        assert!(
            plan.contains("messages_thread (channel=? AND thread_ts=?)"),
            "{plan}"
        );
        assert!(!plan.contains("(channel=?)"), "the whole channel: {plan}");
    }
}

#[test]
fn emoji_use_is_replaced_whole_and_survives_a_restart() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("cache.sqlite");
    let used = |name: &str, count| crate::EmojiUseRecord {
        name: name.into(),
        count,
        used_at: 7,
    };
    let s = Store::open(&path).unwrap();
    s.replace_emoji_use(&[used("eyes", 1)]).unwrap();
    s.replace_emoji_use(&[used("heart", 2), used("tada", 3)])
        .unwrap();
    drop(s);
    let s = Store::open(&path).unwrap();
    assert_eq!(s.emoji_use().unwrap(), [used("heart", 2), used("tada", 3)]);
    s.replace_emoji_use(&[]).unwrap();
    assert!(s.emoji_use().unwrap().is_empty());
}

#[test]
fn a_file_from_before_saved_drafts_keeps_every_row() {
    let tmp = tempfile::tempdir().unwrap();
    let (path, mut before) = filled(tmp.path());
    let db = Connection::open(&path).unwrap();
    db.execute_batch("DROP TABLE saved_drafts").unwrap();
    db.pragma_update(None, "user_version", 25).unwrap();
    drop(Store::open(&path).unwrap());
    before.insert("saved_drafts".into(), Vec::new());
    let after = rows(&db);
    for (table, _) in KEPT {
        assert_eq!(after[table], before[table], "{table}");
    }
}

#[test]
fn a_saved_drafts_id_is_never_used_again() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::open(&tmp.path().join("cache.sqlite")).unwrap();
    let save = |text: &str| {
        s.swap_draft("C1", text, None, true, 1).unwrap();
        s.saved_drafts().unwrap()[0].id
    };
    let first = save("first");
    s.delete_saved_draft(first).unwrap();
    let second = save("second");
    assert!(second > first, "{first} {second}");
    // A row written back under its old id raises what comes next above it.
    let back = crate::SavedDraftRecord {
        id: second + 40,
        key: "C1".into(),
        text: "back".into(),
        updated_at: 0,
    };
    s.restore_saved_drafts(std::slice::from_ref(&back)).unwrap();
    s.delete_saved_draft(back.id).unwrap();
    assert!(save("third") > back.id);
}

#[test]
fn a_swap_moves_the_box_and_the_saved_draft_in_one_write() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("cache.sqlite");
    let s = Store::open(&path).unwrap();
    let saved = |s: &Store| {
        let all = s.saved_drafts().unwrap().into_iter();
        all.map(|d| (d.key, d.text)).collect::<Vec<_>>()
    };
    let boxed = |s: &Store| {
        let all = s.drafts_timed().unwrap().into_iter();
        all.map(|d| (d.0, d.1)).collect::<Vec<_>>()
    };
    let pair = |k: &str, t: &str| (k.to_string(), t.to_string());
    s.save_draft("C1:1.0", "first", 1).unwrap();
    assert_eq!(s.swap_draft("C1:1.0", "first", None, true, 2).unwrap(), "");
    s.save_draft("C1:1.0", "second", 3).unwrap();
    s.swap_draft("C1:1.0", "second", None, true, 4).unwrap();
    // Two for one thread, newest first.
    assert_eq!(
        saved(&s),
        [pair("C1:1.0", "second"), pair("C1:1.0", "first")]
    );
    assert!(boxed(&s).is_empty());

    s.save_draft("C1:1.0", "third", 5).unwrap();
    let first = s.saved_drafts().unwrap()[1].id;
    let got = s
        .swap_draft("C1:1.0", "third", Some(first), true, 6)
        .unwrap();
    assert_eq!(got, "first");
    assert_eq!(
        saved(&s),
        [pair("C1:1.0", "third"), pair("C1:1.0", "second")]
    );
    assert_eq!(boxed(&s), [pair("C1:1.0", "first")]);

    // One that is gone, or of another box, moves nothing.
    let before = (saved(&s), boxed(&s));
    let other = s.saved_drafts().unwrap()[0].id;
    for (key, id) in [("C2", other), ("C1:1.0", 999)] {
        assert!(s.swap_draft(key, "lost?", Some(id), true, 7).is_err());
        assert_eq!((saved(&s), boxed(&s)), before);
    }
    drop(s);
    let s = Store::open(&path).unwrap();
    assert_eq!((saved(&s), boxed(&s)), before, "after a restart");
    s.delete_saved_draft(other).unwrap();
    assert_eq!(saved(&s), [pair("C1:1.0", "second")]);
}
