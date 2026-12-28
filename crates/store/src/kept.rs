//! The kept tables ([`schema::KEPT`]) when something is wrong: other columns, a damaged file, a
//! disk that takes no writes. Private: never log what is in them.

use crate::{Error, Result, Store, schema};
use rusqlite::types::{Value, ValueRef};
use rusqlite::{Connection, ErrorCode, ffi, params_from_iter};
use std::path::{Path, PathBuf};

/// Why the cache file cannot be read or written, apart from what was asked of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trouble {
    /// No room left.
    Full,
    /// What the file holds is damaged, or it is no database.
    Damaged,
    /// Read-only, in use, no permission or a failing disk.
    Unwritable,
}

impl Error {
    /// What is wrong with the file, when that is why it failed.
    pub fn trouble(&self) -> Option<Trouble> {
        let Error::Sqlite(e) = self else { return None };
        Some(match e.sqlite_error_code()? {
            ErrorCode::DiskFull => Trouble::Full,
            ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase => Trouble::Damaged,
            ErrorCode::ReadOnly
            | ErrorCode::DatabaseBusy
            | ErrorCode::DatabaseLocked
            | ErrorCode::CannotOpen
            | ErrorCode::PermissionDenied
            | ErrorCode::AuthorizationForStatementDenied
            | ErrorCode::SystemIoFailure => Trouble::Unwritable,
            _ => return None,
        })
    }

    /// Whether the file is known to take no write: full, read-only or failing. Not one that is
    /// only in use.
    pub fn refuses_writes(&self) -> bool {
        let Error::Sqlite(e) = self else { return false };
        matches!(
            e.sqlite_error_code(),
            Some(
                ErrorCode::DiskFull
                    | ErrorCode::ReadOnly
                    | ErrorCode::CannotOpen
                    | ErrorCode::PermissionDenied
                    | ErrorCode::SystemIoFailure
            )
        )
    }
}

type Write = Box<dyn Fn(&Connection) -> rusqlite::Result<()> + Send>;

/// One write of a kept table. `key` names what it sets: a newer write of the same replaces it.
pub(crate) struct Keep {
    key: String,
    write: Write,
}

impl Keep {
    pub fn new(
        key: impl Into<String>,
        write: impl Fn(&Connection) -> rusqlite::Result<()> + Send + 'static,
    ) -> Keep {
        Keep {
            key: key.into(),
            write: Box::new(write),
        }
    }
}

/// The writes the file did not take, oldest first, and why.
#[derive(Default)]
pub(crate) struct Waiting {
    writes: Vec<Keep>,
    trouble: Option<Trouble>,
}

fn write_all(conn: &Connection, writes: &[Keep]) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    for w in writes {
        (w.write)(&tx)?;
    }
    Ok(tx.commit()?)
}

impl Store {
    /// Makes `writes` in one transaction, or as a part of the one that runs. Writes the file
    /// cannot take now wait in memory for [`Store::write_waiting`]; the error is given all the
    /// same.
    pub(crate) fn keep(&self, writes: Vec<Keep>) -> Result<()> {
        if !self.conn.is_autocommit() {
            return Ok(writes.iter().try_for_each(|w| (w.write)(&self.conn))?);
        }
        let done = write_all(&self.conn, &writes);
        let mut waiting = self.waiting.borrow_mut();
        let newer = |old: &Keep| writes.iter().any(|w| w.key == old.key);
        waiting.writes.retain(|old| !newer(old));
        if let Some(trouble) = done.as_ref().err().and_then(Error::trouble) {
            waiting.trouble = Some(trouble);
            waiting.writes.extend(writes);
        }
        done
    }

    /// [`Store::keep`] of the one row `key` names.
    pub(crate) fn set_row(
        &self,
        key: impl Into<String>,
        write: impl Fn(&Connection) -> rusqlite::Result<usize> + Send + 'static,
    ) -> Result<()> {
        self.keep(vec![Keep::new(key, move |db| write(db).map(drop))])
    }

    /// Tries the waiting writes again, all or none.
    pub fn write_waiting(&self) -> Result<()> {
        let mut waiting = self.waiting.borrow_mut();
        if waiting.writes.is_empty() {
            return Ok(());
        }
        let done = write_all(&self.conn, &waiting.writes);
        match done.as_ref().err().and_then(Error::trouble) {
            Some(trouble) => waiting.trouble = Some(trouble),
            None => {
                let writes = std::mem::take(&mut waiting.writes);
                // One fails by itself, as it would each time: it does not hold up the others.
                if done.is_err() {
                    for one in &writes {
                        let _ = write_all(&self.conn, std::slice::from_ref(one));
                    }
                }
            }
        }
        done
    }

    /// Why writes wait, while some do.
    pub fn waiting(&self) -> Option<Trouble> {
        let waiting = self.waiting.borrow();
        waiting.trouble.filter(|_| !waiting.writes.is_empty())
    }

    /// What a load of a kept table gave; empty when it failed, which [`Store::unread`] says.
    pub fn loaded<T: Default>(&self, load: Result<T>) -> T {
        load.unwrap_or_else(|e| {
            if self.unread.get() != Some(Trouble::Damaged) {
                self.unread
                    .set(Some(e.trouble().unwrap_or(Trouble::Unwritable)));
            }
            T::default()
        })
    }

    /// Why a [`Store::loaded`] is empty, when one failed.
    pub fn unread(&self) -> Option<Trouble> {
        self.unread.get()
    }

    /// The last [`Store::repair`] failed.
    pub fn broken(&self) -> bool {
        self.broken.is_some()
    }

    /// Rebuilds the damaged file now, as [`Store::open_repaired`] does at a start. What waits
    /// waits on. False: the store has no file. After an error the store is empty and takes no
    /// write until a later call succeeds; a start or [`Store::open_repaired`] tries it too.
    pub fn repair(&mut self) -> Result<bool> {
        let Some(path) = self.broken.clone().or_else(|| self.path()) else {
            return Ok(false);
        };
        let _ = std::fs::write(beside(&path, REPAIR), []);
        let empty = Store::open_in_memory()?;
        empty.conn.pragma_update(None, "query_only", true)?;
        // Closes the file: Windows renames no open one.
        self.conn = empty.conn;
        self.broken = Some(path.clone());
        self.conn = open_or_rebuild(&path, true)?.0.conn;
        self.broken = None;
        self.unread.set(None);
        Ok(true)
    }

    /// For tests: the file takes at most `pages` pages.
    #[doc(hidden)]
    pub fn limit_pages(&self, pages: u32) {
        let sql = format!("PRAGMA max_page_count = {pages}");
        self.conn.query_row(&sql, [], |_| Ok(())).expect("pragma");
    }

    /// For tests: the file takes no write.
    #[doc(hidden)]
    pub fn read_only(&self, on: bool) {
        let set = self.conn.pragma_update(None, "query_only", on);
        set.expect("pragma");
    }

    /// [`Store::open`], and whether the file had to be rebuilt: a damaged one, or one that is no
    /// database, is put aside as `<path>.damaged` (one copy at most) and what can be read of the
    /// kept tables goes to a new file. Any other error leaves the file as it is.
    pub fn open_repaired(path: &Path) -> Result<(Store, bool)> {
        open_or_rebuild(path, false)
    }
}

/// [`Store::open_repaired`]; `damaged`: the file is known to be.
fn open_or_rebuild(path: &Path, damaged: bool) -> Result<(Store, bool)> {
    let (asked, aside) = (beside(path, REPAIR), beside(path, DAMAGED));
    // Missing beside its damaged copy: a rebuild that did not end.
    let unfinished = !path.exists() && aside.exists();
    if !unfinished && !(path.exists() && (damaged || asked.exists())) {
        match Store::open(path) {
            Err(e) if e.trouble() == Some(Trouble::Damaged) => {}
            opened => return Ok((opened?, false)),
        }
    }
    rebuild(path, &aside, unfinished)?;
    let store = Store::open(path)?;
    let _ = std::fs::remove_file(asked);
    Ok((store, true))
}

const DAMAGED: &str = ".damaged";
const FRESH: &str = ".new";
/// Marks a file to rebuild at the next [`Store::open_repaired`], should this run not get to it.
const REPAIR: &str = ".repair";
/// SQLite's files beside a database.
const SIDES: [&str; 3] = ["-wal", "-shm", "-journal"];

fn beside(path: &Path, suffix: &str) -> PathBuf {
    let mut p = path.as_os_str().to_owned();
    p.push(suffix);
    p.into()
}

/// Every file the cache at `path` can have, itself first.
pub fn cache_files(path: &Path) -> Vec<PathBuf> {
    let sets = ["", DAMAGED, FRESH].map(|set| beside(path, set));
    let with_sides = |p: &PathBuf| {
        let sides = SIDES.map(|side| beside(p, side));
        std::iter::once(p.clone()).chain(sides)
    };
    let mut files: Vec<_> = sets.iter().flat_map(with_sides).collect();
    files.push(beside(path, REPAIR));
    files
}

fn remove(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Moves the file at `path` to `aside`, unless an earlier start did, and makes a new one from it.
/// The new one gets its name last: until then the next start does it again.
fn rebuild(path: &Path, aside: &Path, unfinished: bool) -> Result<()> {
    if !unfinished {
        for side in SIDES {
            remove(&beside(aside, side))?;
        }
        remove(aside)?;
        std::fs::rename(path, aside)?;
    }
    for side in SIDES {
        // Its damaged file cannot be read right without them.
        match std::fs::rename(beside(path, side), beside(aside, side)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
    }
    let fresh = beside(path, FRESH);
    for side in SIDES {
        remove(&beside(&fresh, side))?;
    }
    remove(&fresh)?;
    let store = Store::open(&fresh)?;
    let tx = store.conn.unchecked_transaction()?;
    if let Ok(old) = Connection::open(aside) {
        // Else a file shorter than it says is not read at all.
        let _ = old.execute_batch("PRAGMA writable_schema = ON");
        for (table, _) in schema::KEPT {
            copy(&old, table, &tx, table)?;
        }
    }
    // Its ids go on from the time in ms: a lost one, still held in memory, is not given again.
    tx.execute_batch(
        "DELETE FROM sqlite_sequence WHERE name = 'outbox';
         INSERT INTO sqlite_sequence (name, seq)
         VALUES ('outbox', CAST(unixepoch('subsec') * 1000 AS INTEGER));",
    )?;
    tx.commit()?;
    drop(store);
    std::fs::rename(&fresh, path)?;
    Ok(())
}

#[derive(PartialEq)]
struct Column {
    name: String,
    kind: String,
    /// Its place in the primary key, 0 outside it.
    key: i64,
    /// `NOT NULL` without a default.
    needed: bool,
}

fn columns(db: &Connection, table: &str) -> rusqlite::Result<Vec<Column>> {
    let mut st = db.prepare(&format!("PRAGMA table_info(\"{table}\")"))?;
    let rows = st.query_map([], |r| {
        Ok(Column {
            name: r.get(1)?,
            kind: r.get(2)?,
            key: r.get(5)?,
            needed: r.get::<_, bool>(3)? && r.get::<_, Option<String>>(4)?.is_none(),
        })
    })?;
    rows.collect()
}

/// Copies what can be read of `from` in `old` to `to` in `new`, which may be the same file. A
/// value that is missing where one is needed is empty. An error is the new file's.
fn copy(old: &Connection, from: &str, new: &Connection, to: &str) -> rusqlite::Result<()> {
    let into = columns(new, to)?;
    // It cannot be read at all.
    let Ok(have) = columns(old, from) else {
        return Ok(());
    };
    let has = |c: &&Column| have.iter().any(|h| h.name == c.name);
    if !into.iter().any(|c| has(&c)) {
        return Ok(());
    }
    // The rowid orders what one time does not. A whole number key is the rowid itself.
    let own_id = into.iter().any(|c| c.key > 0 && c.kind == "INTEGER");
    let names: Vec<&str> = (!own_id).then_some("rowid").into_iter().collect();
    let names: Vec<_> = names
        .into_iter()
        .chain(into.iter().map(|c| c.name.as_str()))
        .collect();
    let marks = vec!["?"; names.len()].join(", ");
    let sql = format!(
        "INSERT OR IGNORE INTO \"{to}\" ({}) VALUES ({marks})",
        names.join(", ")
    );
    let mut put = new.prepare(&sql)?;
    let read = into.iter().map(|c| match has(&c) {
        true => c.name.as_str(),
        false => "NULL",
    });
    let read = read.collect::<Vec<_>>().join(", ");
    // A damaged page ends the read: the rows after it are read from the other end.
    for order in ["", "DESC"] {
        // Not through an index: that may be the damaged part.
        let sql =
            format!("SELECT rowid, {read} FROM \"{from}\" NOT INDEXED ORDER BY rowid {order}");
        let Ok(mut st) = old.prepare(&sql) else { break };
        let Ok(mut rows) = st.query([]) else { continue };
        loop {
            let row = match rows.next() {
                Ok(Some(row)) => row,
                Ok(None) => return Ok(()),
                Err(_) => break,
            };
            let id = (!own_id).then(|| row.get::<_, Value>(0));
            let mut values: Vec<Value> = id.transpose()?.into_iter().collect();
            for (i, c) in into.iter().enumerate() {
                values.push(match row.get_ref(i + 1)? {
                    ValueRef::Null if c.needed && c.kind == "INTEGER" => Value::Integer(0),
                    ValueRef::Null if c.needed => Value::Text(String::new()),
                    // What is not text of it is replaced, the rest stays.
                    ValueRef::Text(t) => Value::Text(String::from_utf8_lossy(t).into()),
                    other => other.into(),
                });
            }
            put.execute(params_from_iter(values))?;
        }
    }
    Ok(())
}

/// Checks every kept table and its index, so a damaged one is found at the start.
pub(crate) fn check(db: &Connection) -> Result<()> {
    for (table, _) in schema::KEPT {
        let sql = format!("PRAGMA integrity_check({table})");
        let said: String = db.query_row(&sql, [], |r| r.get(0))?;
        if said != "ok" {
            // A page the disk did not give is said with its error: that is no damage.
            let code = said.rsplit_once("error code=");
            let code = code.and_then(|(_, code)| code.trim().parse().ok());
            let e = ffi::Error::new(code.unwrap_or(ffi::SQLITE_CORRUPT));
            return Err(rusqlite::Error::SqliteFailure(e, None).into());
        }
    }
    Ok(())
}

/// Makes the kept tables this version cannot use into its own, with the columns both have. One
/// that only has more columns, which may stay empty, is left alone.
pub(crate) fn fit(db: &Connection) -> Result<()> {
    let wanted = Connection::open_in_memory()?;
    for (table, sql) in schema::KEPT {
        wanted.execute_batch(sql)?;
        let (want, have) = (columns(&wanted, table)?, columns(db, table)?);
        let same = |w: &Column, h: &Column| w.name == h.name && w.key == h.key;
        let all = want.iter().all(|w| have.iter().any(|h| same(w, h)));
        let more = |h: &&Column| !want.iter().any(|w| w.name == h.name);
        if have.is_empty() || all && !have.iter().filter(more).any(|h| h.needed || h.key > 0) {
            continue;
        }
        let old = format!("{table}_before");
        db.execute_batch(&format!(
            "DROP TABLE IF EXISTS {old}; ALTER TABLE {table} RENAME TO {old};"
        ))?;
        db.execute_batch(sql)?;
        copy(db, &old, db, table)?;
        db.execute_batch(&format!("DROP TABLE {old}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
