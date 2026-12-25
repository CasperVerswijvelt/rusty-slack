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

#[test]
fn a_version_change_keeps_every_kept_table_and_drops_the_rest() {
    // Downloads are user state, and the server does not say which thread a scheduled message
    // replies in.
    for table in ["downloads", "scheduled_threads"] {
        assert!(KEPT.iter().any(|(kept, _)| *kept == table), "{table}");
    }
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
