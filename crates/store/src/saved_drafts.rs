//! The drafts put aside of each composer. Private: never log the text.

use crate::rows::readable;
use crate::{Result, Store};
use rusqlite::params;

/// A saved draft.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedDraftRecord {
    pub id: i64,
    /// Its composer's key.
    pub key: String,
    pub text: String,
    /// When it was saved, in milliseconds.
    pub updated_at: i64,
}

impl Store {
    /// Every saved draft, newest first.
    pub fn saved_drafts(&self) -> Result<Vec<SavedDraftRecord>> {
        let mut st = self.conn.prepare(
            "SELECT id, key, text, updated_at FROM saved_drafts
             ORDER BY updated_at DESC, id DESC",
        )?;
        let rows = st.query_map([], |r| {
            Ok(SavedDraftRecord {
                id: r.get(0)?,
                key: r.get(1)?,
                text: r.get(2)?,
                updated_at: r.get(3)?,
            })
        })?;
        readable(rows)
    }

    /// Writes `list` back under its ids, all or nothing; a row already there stays.
    pub fn restore_saved_drafts(&self, list: &[SavedDraftRecord]) -> Result<()> {
        self.in_one_write(|| {
            for d in list {
                self.conn.execute(
                    "INSERT OR IGNORE INTO saved_drafts (id, key, text, updated_at)
                     VALUES (?1, ?2, ?3, ?4)",
                    params![d.id, d.key, d.text, d.updated_at],
                )?;
            }
            Ok(())
        })
    }

    pub fn delete_saved_draft(&self, id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM saved_drafts WHERE id = ?1", params![id])?;
        Ok(())
    }

    /// Moves `text`, what composer `key` holds, to the saved drafts (blank saves none) and
    /// takes saved draft `open` of that composer out, all or nothing. With `write_box` the
    /// composer's draft becomes the taken text, or goes. Returns the taken text, empty without
    /// `open`. An `open` that is not there is an error.
    pub fn swap_draft(
        &self,
        key: &str,
        text: &str,
        open: Option<i64>,
        write_box: bool,
        now: i64,
    ) -> Result<String> {
        self.in_one_write(|| {
            let mut taken = String::new();
            if let Some(id) = open {
                let sql = "SELECT text FROM saved_drafts WHERE id = ?1 AND key = ?2";
                taken = self.conn.query_row(sql, params![id, key], |r| r.get(0))?;
            }
            if !text.trim().is_empty() {
                self.conn.execute(
                    "INSERT INTO saved_drafts (key, text, updated_at) VALUES (?1, ?2, ?3)",
                    params![key, text, now],
                )?;
            }
            // After the insert, so the new row never gets the taken one's id.
            if let Some(id) = open {
                self.delete_saved_draft(id)?;
            }
            if write_box {
                match taken.is_empty() {
                    true => self.delete_draft(key)?,
                    false => self.save_draft(key, &taken, now)?,
                }
            }
            Ok(taken)
        })
    }
}
