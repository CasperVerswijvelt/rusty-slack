//! Messages sent that Slack has not confirmed, and edits not saved. Private: never log the texts.

use crate::{OutboxRecord, Result, Store};
use rusqlite::params;

impl Store {
    /// Keeps `m` until [`Store::delete_outbox`]; returns its id.
    pub fn put_outbox(&self, m: &OutboxRecord) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO outbox (channel, thread_ts, user, ts, text, broadcast, files, rich)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                m.channel,
                m.thread_ts,
                m.user,
                m.ts,
                m.text,
                m.broadcast,
                m.files,
                m.rich
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// The messages kept, by id, oldest first.
    pub fn outbox(&self) -> Result<Vec<(i64, OutboxRecord)>> {
        let mut st = self.conn.prepare(
            "SELECT id, channel, thread_ts, user, ts, text, broadcast, files, rich
             FROM outbox ORDER BY id",
        )?;
        let rows = st.query_map([], |r| {
            Ok((
                r.get(0)?,
                OutboxRecord {
                    channel: r.get(1)?,
                    thread_ts: r.get(2)?,
                    user: r.get(3)?,
                    ts: r.get(4)?,
                    text: r.get(5)?,
                    broadcast: r.get(6)?,
                    files: r.get(7)?,
                    rich: r.get(8)?,
                },
            ))
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Keeps `value` under `name` in the `unsent` table; `None` deletes it.
    pub fn set_unsent(&self, name: &str, value: Option<&str>) -> Result<()> {
        match value {
            Some(value) => self.conn.execute(
                "INSERT OR REPLACE INTO unsent (name, value) VALUES (?1, ?2)",
                params![name, value],
            )?,
            None => self
                .conn
                .execute("DELETE FROM unsent WHERE name = ?1", params![name])?,
        };
        Ok(())
    }

    /// Keeps `value` as the open edit of message `ts`; `None` deletes it.
    pub fn set_edit(&self, channel: &str, ts: &str, value: Option<&str>) -> Result<()> {
        match value {
            Some(value) => self.conn.execute(
                "INSERT OR REPLACE INTO edits (channel, ts, value) VALUES (?1, ?2, ?3)",
                params![channel, ts, value],
            )?,
            None => self.conn.execute(
                "DELETE FROM edits WHERE channel = ?1 AND ts = ?2",
                params![channel, ts],
            )?,
        };
        Ok(())
    }

    /// Every `(channel, ts, value)` of [`Store::set_edit`], the last one written first.
    pub fn edits(&self) -> Result<Vec<(String, String, String)>> {
        let sql = "SELECT channel, ts, value FROM edits ORDER BY rowid DESC";
        let mut st = self.conn.prepare(sql)?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Runs `write` in one transaction: all of it lands, or none.
    pub fn in_one_write<T>(&self, write: impl FnOnce() -> Result<T>) -> Result<T> {
        let tx = self.conn.unchecked_transaction()?;
        let out = write()?;
        tx.commit()?;
        Ok(out)
    }

    /// Every `(name, value)` of [`Store::set_unsent`].
    pub fn unsent(&self) -> Result<Vec<(String, String)>> {
        let mut st = self.conn.prepare("SELECT name, value FROM unsent")?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Replaces the `rich` of message `id`.
    pub fn set_outbox_rich(&self, id: i64, rich: Option<&str>) -> Result<()> {
        let sql = "UPDATE outbox SET rich = ?2 WHERE id = ?1";
        self.conn.execute(sql, params![id, rich])?;
        Ok(())
    }

    pub fn delete_outbox(&self, id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM outbox WHERE id = ?1", params![id])?;
        Ok(())
    }
}
