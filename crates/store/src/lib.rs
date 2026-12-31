//! SQLite cache. Disposable: a schema version change drops and recreates everything but the
//! tables of `schema::KEPT`, which need a real migration to change.

mod content;
mod elements;
mod emoji_use;
mod files;
mod kept;
mod outbox;
mod records;
mod rows;
mod saved_drafts;
mod schema;
mod sections;
mod status;

pub use content::{
    AttachmentFieldRecord, AttachmentRecord, BlockImageRecord, BlockRecord, BlockTextRecord,
    ContextElementRecord, TableAlignRecord, TableCellRecord, TableColumnRecord, TableRecord,
};
pub use elements::{
    ButtonRecord, ChoicesRecord, ConfirmRecord, ControlRecord, ConversationFilterRecord,
    ElementOptionRecord, ElementRecord, ElementValue, LegacyIdsRecord, OptionGroupRecord,
    OverflowRecord, PickerKindRecord, PickerRecord, PicksRecord, SelectRecord, SelectSourceRecord,
};
pub use kept::{Trouble, cache_files};
pub use records::{
    BotRecord, ClipRecord, ConversationKind, ConversationRecord, EmojiUseRecord, FileRecord,
    MessageRecord, OutboxRecord, ReactionRecord, RootRecord, SectionRecord, StatusRecentRecord,
    ThumbRecord, UserRecord, WorkspaceRecord,
};
pub use saved_drafts::SavedDraftRecord;

use kept::Waiting;
use rows::{message_row, readable, unreadable};
use rusqlite::{Connection, OptionalExtension, ToSql, Transaction, params, params_from_iter};
use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("sqlite: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("invalid message ts: {0:?}")]
    BadTs(String),
    #[error("reactions, files or content json: {0}")]
    Json(#[from] serde_json::Error),
    #[error("cache file: {0}")]
    File(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

/// Most recently opened conversations the Recent list and "Jump to" read.
pub const MAX_RECENTS: usize = 50;
/// Conversations whose last visit is kept, for what asks when one was last opened.
const MAX_VISITS: usize = 5_000;
/// Most recently viewed files kept.
pub const MAX_FILE_VIEWS: usize = 50;
/// Searches kept per workspace.
pub const MAX_SEARCHES: usize = 10;

/// How long a read or write waits for another process that has the file locked.
const BUSY_TIMEOUT: Duration = Duration::from_secs(2);

pub struct Store {
    conn: Connection,
    /// [`Store::drop_file`].
    dropped_files: RefCell<HashSet<String>>,
    /// Kept writes the file did not take ([`Store::keep`]).
    waiting: RefCell<Waiting>,
    /// Why a load of [`Store::loaded`] failed.
    unread: Cell<Option<Trouble>>,
    /// The file, while its rebuild has not succeeded ([`Store::repair`]).
    broken: Option<PathBuf>,
}

/// Slack ts ("1700000000.000100") as microseconds, so ordering is numeric.
fn ts_key(ts: &str) -> Result<i64> {
    let bad = || Error::BadTs(ts.to_string());
    let (secs, frac) = ts.split_once('.').unwrap_or((ts, ""));
    if frac.len() > 6 {
        return Err(bad());
    }
    let secs: i64 = secs.parse().map_err(|_| bad())?;
    let frac: i64 = if frac.is_empty() {
        0
    } else {
        format!("{frac:0<6}").parse().map_err(|_| bad())?
    };
    secs.checked_mul(1_000_000)
        .and_then(|s| s.checked_add(frac))
        .ok_or_else(bad)
}

/// Top-level rows: not a thread reply, or a reply also sent to the channel (D30).
const TOP_LEVEL: &str = "(thread_ts IS NULL OR thread_ts = ts OR subtype = 'thread_broadcast')";

const MESSAGE_COLS: &str = "channel, ts, user, text, edited, reply_count, subtype, author_name, \
                            thread_ts, latest_reply, reactions, files, attachments, blocks, pinned_to, rich_text, \
                            bot, bot_id, app_id, reply_users, root";

/// The message `?2` of channel `?1` and its replies. Not an OR of the two: SQLite would read
/// the whole channel for it.
fn thread_sql() -> String {
    format!(
        "SELECT {MESSAGE_COLS} FROM messages
         WHERE rowid IN (
             SELECT rowid FROM messages WHERE channel = ?1 AND ts = ?2
             UNION ALL
             SELECT rowid FROM messages WHERE channel = ?1 AND thread_ts = ?2
         ) ORDER BY ts_key"
    )
}

/// Broadcast replies stay: the channel history owns them.
const DROP_REPLIES: &str = "DELETE FROM messages WHERE channel = ?1 AND thread_ts = ?2
     AND ts != ?2 AND (subtype IS NULL OR subtype != 'thread_broadcast')";

const USER_COLUMNS: &str = "id, name, real_name, display_name, avatar_url, is_bot, deleted, \
     title, tz, tz_offset, status_text, status_emoji, status_expiration, image_192";

fn user_row(r: &rusqlite::Row) -> rusqlite::Result<UserRecord> {
    Ok(UserRecord {
        id: r.get(0)?,
        name: r.get(1)?,
        real_name: r.get(2)?,
        display_name: r.get(3)?,
        avatar_url: r.get(4)?,
        is_bot: r.get(5)?,
        deleted: r.get(6)?,
        title: r.get(7)?,
        tz: r.get(8)?,
        tz_offset: r.get(9)?,
        status_text: r.get(10)?,
        status_emoji: r.get(11)?,
        status_expiration: r.get(12)?,
        image_192: r.get(13)?,
    })
}

fn kind_to_int(k: ConversationKind) -> i64 {
    match k {
        ConversationKind::Channel => 0,
        ConversationKind::Im => 1,
        ConversationKind::Mpim => 2,
    }
}

fn kind_from_int(i: i64) -> rusqlite::Result<ConversationKind> {
    match i {
        0 => Ok(ConversationKind::Channel),
        1 => Ok(ConversationKind::Im),
        2 => Ok(ConversationKind::Mpim),
        _ => Err(rusqlite::Error::IntegralValueOutOfRange(2, i)),
    }
}

impl Store {
    /// Opens or creates the cache file. A different schema version resets it.
    pub fn open(path: &Path) -> Result<Store> {
        Self::init(Connection::open(path)?)
    }

    pub fn open_in_memory() -> Result<Store> {
        Self::init(Connection::open_in_memory()?)
    }

    /// The cache file; `None` in memory.
    pub fn path(&self) -> Option<PathBuf> {
        self.conn
            .path()
            .filter(|p| !p.is_empty())
            .map(PathBuf::from)
    }

    fn init(conn: Connection) -> Result<Store> {
        conn.busy_timeout(BUSY_TIMEOUT)?;
        let version: i32 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version != schema::VERSION {
            let tables: Vec<String> = conn
                .prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'")?
                .query_map([], |r| r.get(0))?
                .collect::<std::result::Result<_, _>>()?;
            let tx = conn.unchecked_transaction()?;
            let kept = |t: &String| schema::KEPT.iter().any(|(name, _)| name == t);
            for t in tables.iter().filter(|t| !kept(t)) {
                tx.execute_batch(&format!("DROP TABLE \"{t}\""))?;
            }
            kept::fit(&tx)?;
            tx.execute_batch(schema::SQL)?;
            tx.commit()?;
            conn.pragma_update(None, "user_version", schema::VERSION)?;
        }
        for (_, sql) in schema::KEPT {
            conn.execute_batch(sql)?;
        }
        kept::check(&conn)?;
        // Only speed: when another process has the file locked, the next open makes it.
        conn.busy_timeout(Duration::ZERO)?;
        let _ = conn.execute_batch(schema::THREAD_INDEX);
        conn.busy_timeout(BUSY_TIMEOUT)?;
        Ok(Store {
            conn,
            dropped_files: RefCell::default(),
            waiting: RefCell::default(),
            unread: Cell::default(),
            broken: None,
        })
    }

    pub fn put_workspace(&self, w: &WorkspaceRecord) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO workspace
             (id, team_id, team_name, team_url, self_user_id, icon_url)
             VALUES (1, ?1, ?2, ?3, ?4, ?5)",
            params![
                w.team_id,
                w.team_name,
                w.team_url,
                w.self_user_id,
                w.icon_url
            ],
        )?;
        Ok(())
    }

    pub fn workspace(&self) -> Result<Option<WorkspaceRecord>> {
        Ok(self
            .conn
            .query_row(
                "SELECT team_id, team_name, team_url, self_user_id, icon_url
                 FROM workspace WHERE id = 1",
                [],
                |r| {
                    Ok(WorkspaceRecord {
                        team_id: r.get(0)?,
                        team_name: r.get(1)?,
                        team_url: r.get(2)?,
                        self_user_id: r.get(3)?,
                        icon_url: r.get(4)?,
                    })
                },
            )
            .optional()?)
    }

    /// Upserts by id; conversations not given are left as they are.
    pub fn put_conversations(&self, c: &[ConversationRecord]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        insert_conversations(&tx, c)?;
        tx.commit()?;
        Ok(())
    }

    /// Makes `c` the whole conversation set: ids not given are deleted.
    pub fn replace_conversations(&self, c: &[ConversationRecord]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("DELETE FROM conversations", [])?;
        insert_conversations(&tx, c)?;
        tx.commit()?;
        Ok(())
    }

    pub fn conversations(&self) -> Result<Vec<ConversationRecord>> {
        let mut st = self.conn.prepare(
            "SELECT id, name, kind, is_private, unread, mentions, latest_ts, dm_peer, mpim_members, last_read
             FROM conversations ORDER BY id",
        )?;
        let rows = st.query_map([], |r| {
            let members: String = r.get(8)?;
            Ok(ConversationRecord {
                id: r.get(0)?,
                name: r.get(1)?,
                kind: kind_from_int(r.get(2)?)?,
                is_private: r.get(3)?,
                unread: r.get(4)?,
                mentions: r.get(5)?,
                latest_ts: r.get(6)?,
                dm_peer: r.get(7)?,
                mpim_members: members
                    .split(',')
                    .filter(|s| !s.is_empty())
                    .map(String::from)
                    .collect(),
                last_read: r.get(9)?,
            })
        })?;
        readable(rows)
    }

    /// Makes `emoji` the whole custom emoji set: (name, `emoji.list` value) pairs, the value
    /// an image URL or `alias:<name>`.
    pub fn replace_custom_emoji(&self, emoji: &[(String, String)]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("DELETE FROM custom_emoji", [])?;
        {
            let mut st = tx.prepare("INSERT INTO custom_emoji (name, value) VALUES (?1, ?2)")?;
            for (name, value) in emoji {
                st.execute(params![name, value])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn custom_emoji(&self) -> Result<Vec<(String, String)>> {
        let mut st = self
            .conn
            .prepare("SELECT name, value FROM custom_emoji ORDER BY name")?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        readable(rows)
    }

    /// Muted conversation ids, replacing the ones stored.
    pub fn replace_muted(&self, ids: &[String]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("DELETE FROM muted", [])?;
        {
            let mut st = tx.prepare("INSERT OR IGNORE INTO muted (id) VALUES (?1)")?;
            for id in ids {
                st.execute(params![id])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn muted(&self) -> Result<Vec<String>> {
        let mut st = self.conn.prepare("SELECT id FROM muted ORDER BY id")?;
        let rows = st.query_map([], |r| r.get(0))?;
        readable(rows)
    }

    /// Saves the draft of composer `key` (see `slack_core::composer_key`), `updated_at` in
    /// milliseconds.
    pub fn save_draft(&self, key: &str, text: &str, updated_at: i64) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO drafts (key, text, updated_at) VALUES (?1, ?2, ?3)",
            params![key, text, updated_at],
        )?;
        Ok(())
    }

    pub fn delete_draft(&self, key: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM drafts WHERE key = ?1", params![key])?;
        Ok(())
    }

    /// Every draft as (key, text, `updated_at`), by key.
    pub fn drafts_timed(&self) -> Result<Vec<(String, String, i64)>> {
        let mut st = self
            .conn
            .prepare("SELECT key, text, updated_at FROM drafts ORDER BY key")?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        readable(rows)
    }

    /// Remembers that file `file_id` was saved at `path` (replaces an earlier copy).
    pub fn put_download(&self, file_id: &str, path: &str) -> Result<()> {
        let (id, path) = (file_id.to_string(), path.to_string());
        self.set_row(format!("download:{id}"), move |db| {
            let sql = "INSERT OR REPLACE INTO downloads (file_id, path) VALUES (?1, ?2)";
            db.execute(sql, params![id, path])
        })
    }

    pub fn delete_download(&self, file_id: &str) -> Result<()> {
        let id = file_id.to_string();
        self.set_row(format!("download:{id}"), move |db| {
            db.execute("DELETE FROM downloads WHERE file_id = ?1", params![id])
        })
    }

    /// Every saved file as (file id, path).
    pub fn downloads(&self) -> Result<Vec<(String, String)>> {
        let mut st = self.conn.prepare("SELECT file_id, path FROM downloads")?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        readable(rows)
    }

    /// Remembers that scheduled message `id` replies in `thread_ts` (the list does not say).
    pub fn put_scheduled_thread(&self, id: &str, channel: &str, thread_ts: &str) -> Result<()> {
        let row = [id, channel, thread_ts].map(String::from);
        self.set_row(format!("scheduled:{id}"), move |db| {
            db.execute(
                "INSERT OR REPLACE INTO scheduled_threads (id, channel, thread_ts)
                 VALUES (?1, ?2, ?3)",
                params_from_iter(&row),
            )
        })
    }

    pub fn delete_scheduled_thread(&self, id: &str) -> Result<()> {
        let id = id.to_string();
        self.set_row(format!("scheduled:{id}"), move |db| {
            db.execute("DELETE FROM scheduled_threads WHERE id = ?1", params![id])
        })
    }

    /// The thread scheduled message `id` replies in, `""` for top level; `None` when unknown.
    pub fn scheduled_thread(&self, id: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT thread_ts FROM scheduled_threads WHERE id = ?1",
                params![id],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// Forgets every scheduled thread whose id is not in `keep`.
    pub fn retain_scheduled_threads(&self, keep: &[String]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        let ids: Vec<String> = {
            let mut st = tx.prepare("SELECT id FROM scheduled_threads")?;
            let rows = st.query_map([], |r| r.get(0))?;
            rows.collect::<std::result::Result<_, _>>()?
        };
        for id in ids.iter().filter(|i| !keep.contains(i)) {
            tx.execute("DELETE FROM scheduled_threads WHERE id = ?1", params![id])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Records that `channel` was opened at `opened_at` (milliseconds): one row each, the
    /// newest [`MAX_VISITS`] of them.
    pub fn touch_recent(&self, channel: &str, opened_at: i64) -> Result<()> {
        let channel = channel.to_string();
        self.set_row(format!("recent:{channel}"), move |db| {
            db.execute(
                "INSERT OR REPLACE INTO recents (channel, opened_at) VALUES (?1, ?2)",
                params![channel, opened_at],
            )?;
            db.execute(
                "DELETE FROM recents WHERE channel NOT IN
                 (SELECT channel FROM recents ORDER BY opened_at DESC, rowid DESC LIMIT ?1)",
                params![MAX_VISITS as i64],
            )
        })
    }

    /// The last [`MAX_RECENTS`] opened conversations, most recent first; the later touch wins
    /// a tie.
    pub fn recents(&self) -> Result<Vec<String>> {
        let mut st = self
            .conn
            .prepare("SELECT channel FROM recents ORDER BY opened_at DESC, rowid DESC LIMIT ?1")?;
        let rows = st.query_map(params![MAX_RECENTS as i64], |r| r.get(0))?;
        readable(rows)
    }

    /// When each conversation remembered was last opened, in milliseconds: more of them than
    /// [`Store::recents`] lists.
    pub fn recent_times(&self) -> Result<Vec<(String, i64)>> {
        let mut st = self
            .conn
            .prepare("SELECT channel, opened_at FROM recents")?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        readable(rows)
    }

    /// Records a search typed at `at` (milliseconds): the same text moves to the top, a blank
    /// one is not kept, and the newest [`MAX_SEARCHES`] stay. The text is private: never log it.
    pub fn touch_search(&self, text: &str, at: i64) -> Result<()> {
        let text = text.trim();
        if text.is_empty() {
            return Ok(());
        }
        let text = text.to_string();
        self.set_row(format!("search:{text}"), move |db| {
            db.execute(
                "INSERT OR REPLACE INTO searches (text, searched_at) VALUES (?1, ?2)",
                params![text, at],
            )?;
            db.execute(
                "DELETE FROM searches WHERE text NOT IN
                 (SELECT text FROM searches ORDER BY searched_at DESC, rowid DESC LIMIT ?1)",
                params![MAX_SEARCHES as i64],
            )
        })
    }

    /// Kept searches, newest first; the later touch wins a tie.
    pub fn searches(&self) -> Result<Vec<String>> {
        let mut st = self
            .conn
            .prepare("SELECT text FROM searches ORDER BY searched_at DESC, rowid DESC")?;
        let rows = st.query_map([], |r| r.get(0))?;
        readable(rows)
    }

    pub fn put_users(&self, u: &[UserRecord]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        {
            let mut st = tx.prepare(
                "INSERT OR REPLACE INTO users
                 (id, name, real_name, display_name, avatar_url, is_bot, deleted,
                  title, tz, tz_offset, status_text, status_emoji, status_expiration, image_192)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            )?;
            for r in u {
                st.execute(params![
                    r.id,
                    r.name,
                    r.real_name,
                    r.display_name,
                    r.avatar_url,
                    r.is_bot,
                    r.deleted,
                    r.title,
                    r.tz,
                    r.tz_offset,
                    r.status_text,
                    r.status_emoji,
                    r.status_expiration,
                    r.image_192
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Cached users among `ids`; unknown ids are skipped.
    pub fn users(&self, ids: &[String]) -> Result<Vec<UserRecord>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let marks = vec!["?"; ids.len()].join(",");
        let mut st = self.conn.prepare(&format!(
            "SELECT {USER_COLUMNS} FROM users WHERE id IN ({marks}) ORDER BY id"
        ))?;
        let rows = st.query_map(params_from_iter(ids), user_row)?;
        readable(rows)
    }

    /// Every cached user, bots and deleted accounts included, by id.
    pub fn known_users(&self) -> Result<Vec<UserRecord>> {
        let mut st = self
            .conn
            .prepare(&format!("SELECT {USER_COLUMNS} FROM users ORDER BY id"))?;
        let rows = st.query_map([], user_row)?;
        readable(rows)
    }

    /// Upserts by (channel, ts). The `channel` argument wins over each record's field.
    pub fn put_messages(&self, channel: &str, m: &[MessageRecord]) -> Result<()> {
        self.put_arrival(channel, m, None)
    }

    /// [`Store::put_messages`] and the conversation's new read state in one commit.
    pub fn put_arrival(
        &self,
        channel: &str,
        m: &[MessageRecord],
        conv: Option<&ConversationRecord>,
    ) -> Result<()> {
        let keys: Vec<i64> = m.iter().map(|r| ts_key(&r.ts)).collect::<Result<_>>()?;
        let tx = self.conn.unchecked_transaction()?;
        let m = self.keeping_roots(channel, m)?;
        self.insert_messages(&tx, channel, &m, &keys)?;
        if let Some(conv) = conv {
            insert_conversations(&tx, std::slice::from_ref(conv))?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Stores a fetched history page and drops the cached top-level messages of
    /// `channel` that Slack no longer has (thread replies are never dropped): those at or after `from_ts` (the
    /// oldest ts fetched), or all of them when `from_ts` is `None` (the page
    /// reached the start of the history).
    pub fn replace_messages(
        &self,
        channel: &str,
        m: &[MessageRecord],
        from_ts: Option<&str>,
    ) -> Result<()> {
        let keys: Vec<i64> = m.iter().map(|r| ts_key(&r.ts)).collect::<Result<_>>()?;
        let from = from_ts.map(ts_key).transpose()?.unwrap_or(i64::MIN);
        let tx = self.conn.unchecked_transaction()?;
        let m = self.keeping_roots(channel, m)?;
        let dropped = format!("channel = ?1 AND ts_key >= ?2 AND {TOP_LEVEL}");
        self.drop_rows(channel, &dropped, params![channel, from], &m)?;
        self.insert_messages(&tx, channel, &m, &keys)?;
        tx.commit()?;
        Ok(())
    }

    /// Drops the cached messages `dropped` picks, before the fetched `m` goes in. The unsaved edit
    /// of one Slack no longer has goes too.
    fn drop_rows(
        &self,
        channel: &str,
        dropped: &str,
        args: &[&dyn ToSql],
        m: &[MessageRecord],
    ) -> Result<()> {
        let edited =
            format!("SELECT ts FROM edits JOIN messages USING (channel, ts) WHERE {dropped}");
        let mut st = self.conn.prepare(&edited)?;
        let edited = st.query_map(args, |r| r.get::<_, String>(0))?;
        for ts in edited.collect::<std::result::Result<Vec<_>, _>>()? {
            if !m.iter().any(|m| m.ts == ts) {
                self.set_edit(channel, &ts, None)?;
            }
        }
        let sql = format!("DELETE FROM messages WHERE {dropped}");
        self.conn.execute(&sql, args)?;
        Ok(())
    }

    /// The last `limit` top-level messages of a channel, oldest first.
    pub fn latest_messages(&self, channel: &str, limit: usize) -> Result<Vec<MessageRecord>> {
        self.page(channel, i64::MAX, limit)
    }

    /// Up to `limit` top-level messages strictly older than `before_ts`, oldest first.
    pub fn messages_before(
        &self,
        channel: &str,
        before_ts: &str,
        limit: usize,
    ) -> Result<Vec<MessageRecord>> {
        self.page(channel, ts_key(before_ts)?, limit)
    }

    fn page(&self, channel: &str, before: i64, limit: usize) -> Result<Vec<MessageRecord>> {
        let mut st = self.conn.prepare(&format!(
            "SELECT {MESSAGE_COLS} FROM messages
             WHERE channel = ?1 AND ts_key < ?2 AND {TOP_LEVEL} ORDER BY ts_key DESC LIMIT ?3"
        ))?;
        let rows = st.query_map(params![channel, before, limit as i64], message_row)?;
        let mut out = readable(rows)?;
        out.reverse();
        Ok(out)
    }

    /// A thread: the parent, then its replies, oldest first.
    pub fn thread_messages(&self, channel: &str, thread_ts: &str) -> Result<Vec<MessageRecord>> {
        let mut st = self.conn.prepare(&thread_sql())?;
        let rows = st.query_map(params![channel, thread_ts], message_row)?;
        readable(rows)
    }

    /// Message `ts` of `channel`, reply or not.
    pub fn message(&self, channel: &str, ts: &str) -> Result<Option<MessageRecord>> {
        let sql = format!("SELECT {MESSAGE_COLS} FROM messages WHERE channel = ?1 AND ts = ?2");
        let row = self.conn.query_row(&sql, params![channel, ts], message_row);
        match row.optional() {
            Err(e) if unreadable(&e) => Ok(None),
            row => Ok(row?),
        }
    }

    /// Its unsaved edit goes with it.
    pub fn delete_message(&self, channel: &str, ts: &str) -> Result<()> {
        self.set_edit(channel, ts, None)?;
        self.conn.execute(
            "DELETE FROM messages WHERE channel = ?1 AND ts = ?2",
            params![channel, ts],
        )?;
        // Its replies in the channel no longer quote it.
        self.conn.execute(
            "UPDATE messages SET root = ?3 WHERE channel = ?1 AND thread_ts = ?2 AND ts != ?2
             AND subtype = 'thread_broadcast'",
            params![channel, ts, serde_json::to_string(&RootRecord::default())?],
        )?;
        Ok(())
    }

    /// `m`, its broadcasts without a parent taking the one cached for them: asked before a
    /// write drops or replaces their rows.
    fn keeping_roots<'a>(
        &self,
        channel: &str,
        m: &'a [MessageRecord],
    ) -> Result<Cow<'a, [MessageRecord]>> {
        let mut out = Cow::Borrowed(m);
        for (i, r) in m.iter().enumerate() {
            if r.root.is_none()
                && r.broadcast_of().is_some()
                && let Some(root) = self.message(channel, &r.ts)?.and_then(|c| c.root)
            {
                out.to_mut()[i].root = Some(root);
            }
        }
        Ok(out)
    }

    /// The cached messages of `channel` among `ts`, in one query.
    pub fn messages_at(&self, channel: &str, ts: &[&str]) -> Result<Vec<MessageRecord>> {
        let mut st = self.conn.prepare(&format!(
            "SELECT {MESSAGE_COLS} FROM messages
             WHERE channel = ?1 AND ts IN (SELECT value FROM json_each(?2))"
        ))?;
        let ts = serde_json::to_string(ts)?;
        let rows = st.query_map(params![channel, ts], message_row)?;
        readable(rows)
    }

    pub fn set_last_read(&self, channel: &str, ts: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE conversations SET last_read = ?2 WHERE id = ?1",
            params![channel, ts],
        )?;
        Ok(())
    }

    /// Stores an older page: drops cached top-level messages strictly between
    /// `from_ts` and `to_ts` (the fetched range), then inserts `m`.
    pub fn replace_range(
        &self,
        channel: &str,
        m: &[MessageRecord],
        from_ts: &str,
        to_ts: &str,
    ) -> Result<()> {
        let keys: Vec<i64> = m.iter().map(|r| ts_key(&r.ts)).collect::<Result<_>>()?;
        let (from, to) = (ts_key(from_ts)?, ts_key(to_ts)?);
        let tx = self.conn.unchecked_transaction()?;
        let m = self.keeping_roots(channel, m)?;
        let dropped = format!("channel = ?1 AND ts_key > ?2 AND ts_key < ?3 AND {TOP_LEVEL}");
        self.drop_rows(channel, &dropped, params![channel, from, to], &m)?;
        self.insert_messages(&tx, channel, &m, &keys)?;
        tx.commit()?;
        Ok(())
    }

    /// Stores a fetched thread: drops cached replies of `thread_ts` that Slack
    /// no longer has, then inserts `m` (parent and replies). Broadcast replies stay: the
    /// channel history owns them.
    pub fn replace_thread(
        &self,
        channel: &str,
        thread_ts: &str,
        m: &[MessageRecord],
    ) -> Result<()> {
        let keys: Vec<i64> = m.iter().map(|r| ts_key(&r.ts)).collect::<Result<_>>()?;
        let tx = self.conn.unchecked_transaction()?;
        let m = self.keeping_roots(channel, m)?;
        tx.execute(DROP_REPLIES, params![channel, thread_ts])?;
        self.insert_messages(&tx, channel, &m, &keys)?;
        tx.commit()?;
        Ok(())
    }
}

fn insert_conversations(tx: &Transaction, c: &[ConversationRecord]) -> Result<()> {
    let mut st = tx.prepare(
        "INSERT OR REPLACE INTO conversations
         (id, name, kind, is_private, unread, mentions, latest_ts, dm_peer, mpim_members, last_read)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
    )?;
    for r in c {
        st.execute(params![
            r.id,
            r.name,
            kind_to_int(r.kind),
            r.is_private,
            r.unread,
            r.mentions,
            r.latest_ts,
            r.dm_peer,
            r.mpim_members.join(","),
            r.last_read,
        ])?;
    }
    Ok(())
}
