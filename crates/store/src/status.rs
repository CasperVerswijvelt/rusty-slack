//! Your recent statuses, and whose pause the notifications have. Private: never log the texts.

use crate::kept::Keep;
use crate::rows::readable;
use crate::{Result, StatusRecentRecord, Store};
use rusqlite::{OptionalExtension, params};

impl Store {
    /// Makes `recents` the whole list, in this order.
    pub fn replace_status_recents(&self, recents: &[StatusRecentRecord]) -> Result<()> {
        let recents = recents.to_vec();
        self.keep(vec![Keep::new("status_recents", move |db| {
            db.execute("DELETE FROM status_recents", [])?;
            for (i, r) in recents.iter().enumerate() {
                db.execute(
                    "INSERT INTO status_recents (position, emoji, text, clear)
                     VALUES (?1, ?2, ?3, ?4)",
                    params![i as i64, r.emoji, r.text, r.clear],
                )?;
            }
            Ok(())
        })])
    }

    pub fn status_recents(&self) -> Result<Vec<StatusRecentRecord>> {
        let mut st = self
            .conn
            .prepare("SELECT emoji, text, clear FROM status_recents ORDER BY position")?;
        let rows = st.query_map([], |r| {
            Ok(StatusRecentRecord {
                emoji: r.get(0)?,
                text: r.get(1)?,
                clear: r.get(2)?,
            })
        })?;
        readable(rows)
    }

    /// The end (unix seconds) of the pause your status started; `None` forgets it.
    pub fn put_status_pause(&self, until: Option<i64>) -> Result<()> {
        self.set_row("status_pause", move |db| match until {
            Some(t) => db.execute(
                "INSERT OR REPLACE INTO status_pause (id, until) VALUES (1, ?1)",
                params![t],
            ),
            None => db.execute("DELETE FROM status_pause", []),
        })
    }

    pub fn status_pause(&self) -> Result<Option<i64>> {
        Ok(self
            .conn
            .query_row("SELECT until FROM status_pause WHERE id = 1", [], |r| {
                r.get(0)
            })
            .optional()?)
    }
}
