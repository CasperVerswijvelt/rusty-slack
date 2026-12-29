//! A damaged or foreign cache file keeps what can be read of it, and a disk that takes no write
//! loses none.

use super::*;
use crate::{EmojiUseRecord, OutboxRecord, StatusRecentRecord};
use std::io::{Seek, SeekFrom, Write as _};
use std::path::PathBuf;

fn scratch() -> (tempfile::TempDir, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("cache.sqlite");
    (tmp, path)
}

fn sent(text: &str) -> OutboxRecord {
    OutboxRecord {
        channel: "C1".into(),
        thread_ts: None,
        user: Some("U1".into()),
        ts: "1700000000.000100".into(),
        text: text.into(),
        broadcast: false,
        files: false,
        rich: None,
    }
}

/// One of each thing this computer alone knows, and `drafts` drafts big enough for a page each.
fn fill(path: &Path, drafts: usize) {
    let s = Store::open(path).unwrap();
    s.put_outbox(&sent("not sent")).unwrap();
    s.set_pref("sort", "recent").unwrap();
    s.set_collapsed("L1", true).unwrap();
    s.set_unsent("files:C1", Some("[]")).unwrap();
    // Two of one time: only their rowids order them.
    s.touch_recent("C2", 5).unwrap();
    s.touch_recent("C1", 5).unwrap();
    for i in 0..drafts {
        let text = format!("draft {i} {}", "x".repeat(3000));
        s.save_draft(&format!("C{i:03}"), &text, i as i64).unwrap();
    }
}

fn overwrite(path: &Path, at: u64, bytes: &[u8]) {
    let mut f = std::fs::OpenOptions::new().write(true).open(path).unwrap();
    f.seek(SeekFrom::Start(at)).unwrap();
    f.write_all(bytes).unwrap();
}

/// The first page of table `name`, from 1, and the size of a page.
fn root_page(path: &Path, name: &str) -> (u64, u64) {
    let db = Connection::open(path).unwrap();
    let sql = "SELECT rootpage FROM sqlite_master WHERE name = ?1";
    let page = db.query_row(sql, [name], |r| r.get(0)).unwrap();
    let size = db.query_row("PRAGMA page_size", [], |r| r.get(0)).unwrap();
    (page, size)
}

#[test]
fn a_file_of_garbage_is_put_aside_for_a_new_cache() {
    let (_tmp, path) = scratch();
    std::fs::write(&path, b"no database, only words ".repeat(400)).unwrap();
    std::fs::write(beside(&path, "-journal"), "left").unwrap();
    let (s, rebuilt) = Store::open_repaired(&path).unwrap();
    assert!(rebuilt);
    s.save_draft("C1", "typed after", 1).unwrap();
    drop(s);
    assert!(beside(&path, DAMAGED).exists() && !beside(&path, FRESH).exists());
    let (s, rebuilt) = Store::open_repaired(&path).unwrap();
    assert!(!rebuilt, "rebuilt once");
    assert_eq!(s.drafts_timed().unwrap().len(), 1);
}

#[test]
fn a_shortened_file_gives_back_what_it_still_holds() {
    let (_tmp, path) = scratch();
    fill(&path, 40);
    let size = std::fs::metadata(&path).unwrap().len();
    let f = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
    f.set_len(size - size / 5).unwrap();
    drop(f);
    let (s, rebuilt) = Store::open_repaired(&path).unwrap();
    assert!(rebuilt);
    assert_eq!(s.outbox().unwrap()[0].1.text, "not sent");
    assert_eq!(s.pref("sort").unwrap().as_deref(), Some("recent"));
    assert_eq!(s.collapsed().unwrap(), ["L1"]);
    assert_eq!(s.unsent().unwrap().len(), 1);
    assert_eq!(s.recents().unwrap(), ["C1", "C2"]);
    let drafts = s.drafts_timed().unwrap();
    assert!(drafts.len() > 10 && drafts.len() < 40, "{}", drafts.len());
}

/// The rows before and after a damaged page come back, and one damaged table costs no other.
#[test]
fn a_damaged_page_costs_only_its_rows() {
    let (_tmp, path) = scratch();
    fill(&path, 40);
    let db = Connection::open(&path).unwrap();
    // Any page of a draft in the middle.
    let sql = "SELECT pageno FROM dbstat WHERE name = 'drafts' AND pagetype = 'leaf'";
    let page = db.prepare(sql).and_then(|mut st| {
        let pages = st.query_map([], |r| r.get::<_, u64>(0))?;
        pages.collect::<rusqlite::Result<Vec<_>>>()
    });
    drop(db);
    let (root, size) = root_page(&path, "drafts");
    // Without `dbstat`, the drafts' pages follow their root, one each.
    let page = page.map_or(root + 20, |p| p[p.len() / 2]);
    overwrite(&path, (page - 1) * size, &vec![0xff; size as usize]);
    assert_eq!(
        Store::open(&path).err().and_then(|e| e.trouble()),
        Some(Trouble::Damaged),
        "found at the start"
    );
    let (s, rebuilt) = Store::open_repaired(&path).unwrap();
    assert!(rebuilt);
    let drafts = s.drafts_timed().unwrap();
    assert!(drafts.len() >= 30, "{}", drafts.len());
    assert_eq!(drafts[0].0, "C000");
    assert_eq!(drafts.last().unwrap().0, "C039");
    assert_eq!(s.outbox().unwrap().len(), 1);
}

/// The app was quit, or the disk was full, before the new file had its name.
#[test]
fn a_rebuild_that_did_not_end_is_done_again() {
    let (_tmp, path) = scratch();
    fill(&path, 1);
    std::fs::rename(&path, beside(&path, DAMAGED)).unwrap();
    std::fs::write(beside(&path, FRESH), "half").unwrap();
    let (s, rebuilt) = Store::open_repaired(&path).unwrap();
    assert!(rebuilt);
    assert_eq!(s.outbox().unwrap().len(), 1);
}

#[test]
fn a_rebuild_asked_for_is_done_once() {
    let (_tmp, path) = scratch();
    fill(&path, 1);
    std::fs::write(beside(&path, REPAIR), []).unwrap();
    assert!(Store::open_repaired(&path).unwrap().1);
    let (s, rebuilt) = Store::open_repaired(&path).unwrap();
    assert!(!rebuilt);
    assert_eq!(s.drafts_timed().unwrap().len(), 1);
    drop(s);
    // What a sign-out deletes is all there is.
    for file in cache_files(&path) {
        let _ = std::fs::remove_file(file);
    }
    assert!(!path.exists() && !beside(&path, DAMAGED).exists());
}

/// Nothing but damage puts a file aside.
#[test]
fn a_file_that_cannot_be_opened_stays_as_it_is() {
    let (_tmp, path) = scratch();
    std::fs::create_dir(&path).unwrap();
    let e = Store::open_repaired(&path).err().unwrap();
    assert_eq!(e.trouble(), Some(Trouble::Unwritable));
    assert!(path.is_dir() && !beside(&path, DAMAGED).exists());
}

/// The drafts are there to read, and a write says why it failed.
#[cfg(unix)]
#[test]
fn a_read_only_file_is_read_and_left_alone() {
    let (_tmp, path) = scratch();
    fill(&path, 1);
    let mut mode = std::fs::metadata(&path).unwrap().permissions();
    mode.set_readonly(true);
    std::fs::set_permissions(&path, mode).unwrap();
    if std::fs::OpenOptions::new().write(true).open(&path).is_ok() {
        return; // Root writes it all the same.
    }
    let (s, rebuilt) = Store::open_repaired(&path).unwrap();
    assert!(!rebuilt);
    assert_eq!(s.drafts_timed().unwrap().len(), 1);
    let refused = s.set_pref("sort", "name").unwrap_err();
    assert_eq!(refused.trouble(), Some(Trouble::Unwritable));
    assert_eq!(s.waiting(), Some(Trouble::Unwritable));
}

/// Tables of a version this one does not know.
#[test]
fn a_kept_table_with_other_columns_opens_and_keeps_its_rows() {
    let (_tmp, path) = scratch();
    fill(&path, 0);
    let db = Connection::open(&path).unwrap();
    db.execute_batch(
        "ALTER TABLE prefs ADD COLUMN note TEXT;
         DROP TABLE drafts;
         CREATE TABLE drafts (key TEXT PRIMARY KEY, text TEXT NOT NULL, saved TEXT NOT NULL);
         INSERT INTO drafts VALUES ('C1', 'mine', 'today');
         DROP TABLE searches;
         CREATE TABLE searches (text TEXT, searched_at INTEGER NOT NULL, place TEXT NOT NULL,
                                PRIMARY KEY (text, place));
         INSERT INTO searches VALUES ('roadmap', 3, 'files'), ('roadmap', 4, 'people');
         DROP TABLE recents;
         CREATE TABLE recents (other TEXT);",
    )
    .unwrap();
    db.pragma_update(None, "user_version", schema::VERSION + 1)
        .unwrap();
    drop(db);
    for _ in 0..2 {
        let s = Store::open(&path).unwrap();
        assert_eq!(s.drafts_timed().unwrap(), [("C1".into(), "mine".into(), 0)]);
        assert_eq!(s.searches().unwrap(), ["roadmap"]);
        assert_eq!(s.pref("sort").unwrap().as_deref(), Some("recent"));
        assert_eq!(s.outbox().unwrap().len(), 1);
    }
    let s = Store::open(&path).unwrap();
    s.save_draft("C2", "later", 5).unwrap();
    s.touch_recent("C1", 5).unwrap();
    s.set_pref("sort", "name").unwrap();
    s.touch_search("roadmap", 6).unwrap();
    assert_eq!(s.searches().unwrap(), ["roadmap"]);
}

#[test]
fn one_unreadable_row_hides_no_other() {
    let s = Store::open_in_memory().unwrap();
    s.put_outbox(&sent("one")).unwrap();
    s.put_outbox(&sent("two")).unwrap();
    s.save_draft("C1", "one", 1).unwrap();
    s.save_draft("C2", "two", 2).unwrap();
    s.set_unsent("a", Some("one")).unwrap();
    s.set_unsent("b", Some("two")).unwrap();
    s.conn
        .execute_batch(
            "UPDATE outbox SET text = CAST(x'ff' AS TEXT) WHERE text = 'one';
             UPDATE drafts SET updated_at = 'then' WHERE key = 'C1';
             UPDATE unsent SET value = x'00' WHERE name = 'a';",
        )
        .unwrap();
    assert_eq!(s.outbox().unwrap()[0].1.text, "two");
    assert_eq!(s.drafts_timed().unwrap()[0].0, "C2");
    assert_eq!(s.unsent().unwrap(), [("b".into(), "two".into())]);
}

/// A store whose file has no room for a value of [`big`].
fn full(path: &Path) -> Store {
    let s = Store::open(path).unwrap();
    s.limit_pages(1);
    s
}

fn big(word: &str) -> String {
    word.repeat(20_000)
}

#[test]
fn choices_a_full_disk_refused_are_written_when_there_is_room() {
    let (_tmp, path) = scratch();
    let s = full(&path);
    let refused = s.set_pref("sort", &big("old")).unwrap_err();
    assert_eq!(refused.trouble(), Some(Trouble::Full));
    s.set_pref("sort", &big("new")).unwrap_err();
    s.set_sidebar_local("order", &big("order")).unwrap_err();
    let recent = StatusRecentRecord {
        emoji: ":tea:".into(),
        text: big("tea"),
        clear: "never".into(),
    };
    s.replace_status_recents(&[recent]).unwrap_err();
    let used = EmojiUseRecord {
        name: big("tada"),
        count: 1,
        used_at: 1,
    };
    s.replace_emoji_use(&[used]).unwrap_err();
    s.set_unsent_rows(&[("files:C1".into(), Some(big("f")))], &[])
        .unwrap_err();
    assert_eq!(s.waiting(), Some(Trouble::Full));
    s.write_waiting().unwrap_err();
    s.limit_pages(1_000_000);
    s.write_waiting().unwrap();
    assert_eq!(s.waiting(), None);
    drop(s);
    let s = Store::open(&path).unwrap();
    assert_eq!(s.pref("sort").unwrap(), Some(big("new")));
    assert_eq!(s.sidebar_local("order").unwrap(), Some(big("order")));
    assert_eq!(s.status_recents().unwrap().len(), 1);
    assert_eq!(s.emoji_use().unwrap().len(), 1);
    assert_eq!(s.unsent().unwrap().len(), 1);
}

/// What waits is older than any later write of the same.
#[test]
fn a_write_that_waited_never_lands_over_a_newer_one() {
    let (_tmp, path) = scratch();
    let s = full(&path);
    s.set_unsent("gifs:C1", Some(&big("gif"))).unwrap_err();
    s.set_unsent("gifs:C1", None).unwrap();
    assert_eq!(s.waiting(), None);
    s.set_unsent("gifs:C1", Some(&big("gif"))).unwrap_err();
    s.limit_pages(1_000_000);
    s.in_one_write(|| s.set_unsent("gifs:C1", None)).unwrap();
    s.write_waiting().unwrap();
    assert!(s.unsent().unwrap().is_empty());
}

/// The drafts are read through their index: a damaged one would hide them all.
#[test]
fn a_damaged_index_costs_no_row() {
    for table in ["drafts", "edits", "prefs", "unsent"] {
        let (_tmp, path) = scratch();
        fill(&path, 40);
        let (page, size) = root_page(&path, &format!("sqlite_autoindex_{table}_1"));
        overwrite(&path, (page - 1) * size, &vec![0xff; size as usize]);
        let (s, rebuilt) = Store::open_repaired(&path).unwrap();
        assert!(rebuilt, "{table}");
        assert_eq!(s.drafts_timed().unwrap().len(), 40);
        assert_eq!(s.pref("sort").unwrap().as_deref(), Some("recent"));
        assert_eq!(s.unsent().unwrap().len(), 1);
        drop(s);
        assert!(!Store::open_repaired(&path).unwrap().1, "sound now");
    }
}

/// A folder in the way of the new file: the rebuild fails until it is gone.
#[test]
fn a_repair_that_fails_loses_nothing_and_is_tried_again() {
    let (_tmp, path) = scratch();
    fill(&path, 1);
    let mut s = Store::open(&path).unwrap();
    std::fs::create_dir(beside(&path, FRESH)).unwrap();
    s.repair().unwrap_err();
    let refused = s.set_pref("sort", "name").unwrap_err();
    assert!(refused.trouble().is_some());
    s.save_draft("C1", "typed", 1).unwrap_err();
    s.repair().unwrap_err();
    std::fs::remove_dir(beside(&path, FRESH)).unwrap();
    assert!(s.repair().unwrap());
    s.write_waiting().unwrap();
    assert_eq!(s.pref("sort").unwrap().as_deref(), Some("name"));
    assert_eq!(s.drafts_timed().unwrap().len(), 1);
    assert_eq!(s.outbox().unwrap().len(), 1);
    drop(s);
    assert!(!Store::open_repaired(&path).unwrap().1, "repaired once");
    assert!(!Store::open_in_memory().unwrap().repair().unwrap());
}

/// Whoever still holds the id of a lost message does not delete a new one with it.
#[test]
fn a_rebuild_gives_no_outbox_id_again() {
    let (_tmp, path) = scratch();
    let mut s = Store::open(&path).unwrap();
    let before = s.put_outbox(&sent("before")).unwrap();
    let (page, size) = root_page(&path, "outbox");
    overwrite(&path, (page - 1) * size, &vec![0xff; size as usize]);
    assert!(s.repair().unwrap());
    assert!(s.outbox().unwrap().is_empty());
    assert_ne!(s.put_outbox(&sent("after")).unwrap(), before);
}
