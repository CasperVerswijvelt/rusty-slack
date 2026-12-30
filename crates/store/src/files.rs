//! Writing messages, without the files that were deleted.

use super::rows::readable;
use super::{FileRecord, MAX_FILE_VIEWS, MessageRecord, Result, Store};
use rusqlite::{Transaction, params};

/// Stands in the `files` column for the files of a message that were deleted: one without an id.
fn mark(files: &mut Vec<FileRecord>) {
    take_mark(files);
    files.push(FileRecord::default());
}

/// Takes the [`mark`] out of `files`; whether it was there.
pub(super) fn take_mark(files: &mut Vec<FileRecord>) -> bool {
    let before = files.len();
    files.retain(|f| !f.id.is_empty());
    files.len() != before
}

impl Store {
    /// File `id` was deleted: it leaves every kept message, and until the next start any message
    /// written with it, such as a page asked for before.
    pub fn drop_file(&self, id: &str) -> Result<()> {
        self.dropped_files.borrow_mut().insert(id.into());
        let tx = self.conn.unchecked_transaction()?;
        let with_it: Vec<(i64, String)> = tx
            .prepare("SELECT rowid, files FROM messages WHERE instr(files, ?1) > 0")?
            .query_map([serde_json::to_string(id)?], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<std::result::Result<_, _>>()?;
        for (row, files) in with_it {
            let mut files: Vec<FileRecord> = serde_json::from_str(&files)?;
            files.retain(|f| f.id != id);
            mark(&mut files);
            tx.execute(
                "UPDATE messages SET files = ?2 WHERE rowid = ?1",
                params![row, serde_json::to_string(&files)?],
            )?;
        }
        tx.execute("DELETE FROM file_views WHERE file_id = ?1", params![id])?;
        tx.commit()?;
        Ok(())
    }

    /// Records that file `id` was looked at, at `at` (milliseconds): it moves to the top. Keeps
    /// the newest [`MAX_FILE_VIEWS`].
    pub fn touch_file_view(&self, id: &str, at: i64) -> Result<()> {
        let id = id.to_string();
        self.set_row(format!("file_view:{id}"), move |db| {
            db.execute(
                "INSERT OR REPLACE INTO file_views (file_id, viewed_at) VALUES (?1, ?2)",
                params![id, at],
            )?;
            db.execute(
                "DELETE FROM file_views WHERE file_id NOT IN
                 (SELECT file_id FROM file_views ORDER BY viewed_at DESC, rowid DESC LIMIT ?1)",
                params![MAX_FILE_VIEWS as i64],
            )
        })
    }

    /// Forgets that file `id` was looked at.
    pub fn delete_file_view(&self, id: &str) -> Result<()> {
        let id = id.to_string();
        self.set_row(format!("file_view:{id}"), move |db| {
            db.execute("DELETE FROM file_views WHERE file_id = ?1", params![id])
        })
    }

    /// The files looked at, most recent first; the later touch wins a tie.
    pub fn file_views(&self) -> Result<Vec<String>> {
        let mut st = self
            .conn
            .prepare("SELECT file_id FROM file_views ORDER BY viewed_at DESC, rowid DESC")?;
        let rows = st.query_map([], |r| r.get(0))?;
        readable(rows)
    }

    /// `keys` are the `ts_key`s of `m`, in order.
    pub(super) fn insert_messages(
        &self,
        tx: &Transaction,
        channel: &str,
        m: &[MessageRecord],
        keys: &[i64],
    ) -> Result<()> {
        let mut st = tx.prepare(
        "INSERT OR REPLACE INTO messages
         (channel, ts, ts_key, user, text, edited, reply_count, subtype, author_name,
          thread_ts, latest_reply, reactions, files, attachments, blocks, pinned_to, rich_text,
          bot, bot_id, app_id, reply_users, root)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22)",
    )?;
        let dropped = self.dropped_files.borrow();
        for (r, key) in m.iter().zip(keys) {
            let mut files = r.files.clone();
            files.retain(|f| !dropped.contains(&f.id));
            if r.files_deleted || files.len() < r.files.len() {
                mark(&mut files);
            }
            st.execute(params![
                channel,
                r.ts,
                key,
                r.user,
                r.text,
                r.edited,
                r.reply_count,
                r.subtype,
                r.author_name,
                r.thread_ts,
                r.latest_reply,
                serde_json::to_string(&r.reactions)?,
                serde_json::to_string(&files)?,
                serde_json::to_string(&r.attachments)?,
                serde_json::to_string(&r.blocks)?,
                serde_json::to_string(&r.pinned_to)?,
                serde_json::to_string(&r.rich_text)?,
                serde_json::to_string(&r.bot)?,
                r.bot_id,
                r.app_id,
                serde_json::to_string(&r.reply_users)?,
                r.root.as_ref().map(serde_json::to_string).transpose()?,
            ])?;
        }
        Ok(())
    }
}
