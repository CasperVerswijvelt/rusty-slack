//! Schema and version. Bump `VERSION` on any change: the cache is disposable and is reset,
//! all but the [`KEPT`] tables. A change to any of those needs a real migration. An index can be
//! added without a bump, as [`THREAD_INDEX`].

pub const VERSION: i32 = 22;

/// The tables a version change keeps, each created on every open.
pub const KEPT: [(&str, &str); 8] = [
    (DRAFTS_TABLE, DRAFTS_SQL),
    (OUTBOX_TABLE, OUTBOX_SQL),
    (DOWNLOADS_TABLE, DOWNLOADS_SQL),
    (SCHEDULED_THREADS_TABLE, SCHEDULED_THREADS_SQL),
    (STATUS_RECENTS_TABLE, STATUS_RECENTS_SQL),
    (STATUS_PAUSE_TABLE, STATUS_PAUSE_SQL),
    (SIDEBAR_LOCAL_TABLE, SIDEBAR_LOCAL_SQL),
    (UNSENT_TABLE, UNSENT_SQL),
];

/// What a composer holds that no draft does: user-authored like drafts, and kept the same way.
const UNSENT_TABLE: &str = "unsent";
const UNSENT_SQL: &str = "
CREATE TABLE IF NOT EXISTS unsent (
    name TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
";

/// Kept across a version change: drafts are user-authored (docs/decisions.md). Runs on every
/// open. Any change to this table needs a real migration, never a drop.
const DRAFTS_TABLE: &str = "drafts";
const DRAFTS_SQL: &str = "
CREATE TABLE IF NOT EXISTS drafts (
    key TEXT PRIMARY KEY,
    text TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);
";

/// Messages sent that Slack has not confirmed: user-authored like drafts, and kept the same way.
const OUTBOX_TABLE: &str = "outbox";
const OUTBOX_SQL: &str = "
CREATE TABLE IF NOT EXISTS outbox (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    channel TEXT NOT NULL,
    thread_ts TEXT,
    user TEXT,
    ts TEXT NOT NULL,
    text TEXT NOT NULL,
    broadcast INTEGER NOT NULL,
    files INTEGER NOT NULL,
    rich TEXT
);
";

/// Files saved to the downloads folder, by file id. Created on every open like drafts, so a
/// version change keeps it: the files are on disk, and only this table knows where.
const DOWNLOADS_TABLE: &str = "downloads";
const DOWNLOADS_SQL: &str = "
CREATE TABLE IF NOT EXISTS downloads (
    file_id TEXT PRIMARY KEY,
    path TEXT NOT NULL
);
";

/// Which thread a scheduled message replies in: the server's list does not say, so a reset
/// would show a scheduled reply as a channel message. Created on every open; the sync prunes it.
const SCHEDULED_THREADS_TABLE: &str = "scheduled_threads";
const SCHEDULED_THREADS_SQL: &str = "
CREATE TABLE IF NOT EXISTS scheduled_threads (
    id TEXT PRIMARY KEY,
    channel TEXT NOT NULL,
    thread_ts TEXT NOT NULL
);
";

/// The statuses you set last, newest first: Slack does not know this list.
const STATUS_RECENTS_TABLE: &str = "status_recents";
const STATUS_RECENTS_SQL: &str = "
CREATE TABLE IF NOT EXISTS status_recents (
    position INTEGER PRIMARY KEY,
    emoji TEXT NOT NULL,
    text TEXT NOT NULL,
    clear TEXT NOT NULL
);
";

/// The end of the notification pause your status started, while there is one: Slack does not
/// say who started a pause.
const STATUS_PAUSE_TABLE: &str = "status_pause";
const STATUS_PAUSE_SQL: &str = "
CREATE TABLE IF NOT EXISTS status_pause (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    until INTEGER NOT NULL
);
";

/// How the user arranged the sidebar here (section order and sorts): Slack does not know it.
const SIDEBAR_LOCAL_TABLE: &str = "sidebar_local";
const SIDEBAR_LOCAL_SQL: &str = "
CREATE TABLE IF NOT EXISTS sidebar_local (
    name TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
";

/// Finds a thread's replies without reading the whole channel. Made on every open, so a cache
/// from before it keeps its rows. Only messages in a thread are in it.
pub const THREAD_INDEX: &str = "
CREATE INDEX IF NOT EXISTS messages_thread ON messages (channel, thread_ts)
WHERE thread_ts IS NOT NULL;
";

pub const SQL: &str = "
CREATE TABLE workspace (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    team_id TEXT NOT NULL,
    team_name TEXT NOT NULL,
    team_url TEXT NOT NULL,
    self_user_id TEXT NOT NULL,
    icon_url TEXT
);
CREATE TABLE conversations (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    kind INTEGER NOT NULL,
    is_private INTEGER NOT NULL,
    unread INTEGER NOT NULL,
    mentions INTEGER NOT NULL,
    latest_ts TEXT,
    dm_peer TEXT,
    mpim_members TEXT NOT NULL,
    last_read TEXT
);
CREATE TABLE users (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    real_name TEXT NOT NULL,
    display_name TEXT NOT NULL,
    avatar_url TEXT,
    is_bot INTEGER NOT NULL,
    deleted INTEGER NOT NULL,
    title TEXT,
    tz TEXT,
    tz_offset INTEGER,
    status_text TEXT,
    status_emoji TEXT,
    status_expiration INTEGER,
    image_192 TEXT
);
CREATE TABLE messages (
    channel TEXT NOT NULL,
    ts TEXT NOT NULL,
    ts_key INTEGER NOT NULL,
    user TEXT,
    text TEXT NOT NULL,
    edited INTEGER NOT NULL,
    reply_count INTEGER NOT NULL,
    subtype TEXT,
    author_name TEXT,
    bot_id TEXT,
    app_id TEXT,
    bot TEXT NOT NULL,
    thread_ts TEXT,
    latest_reply TEXT,
    reactions TEXT NOT NULL,
    files TEXT NOT NULL,
    attachments TEXT NOT NULL,
    blocks TEXT NOT NULL,
    pinned_to TEXT NOT NULL,
    rich_text TEXT NOT NULL,
    PRIMARY KEY (channel, ts)
);
CREATE TABLE custom_emoji (
    name TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
CREATE TABLE muted (
    id TEXT PRIMARY KEY
);
CREATE TABLE recents (
    channel TEXT PRIMARY KEY,
    opened_at INTEGER NOT NULL
);
CREATE TABLE searches (
    text TEXT PRIMARY KEY,
    searched_at INTEGER NOT NULL
);
CREATE TABLE sections (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    emoji TEXT NOT NULL,
    kind TEXT NOT NULL,
    next_id TEXT,
    position INTEGER NOT NULL
);
CREATE TABLE section_channels (
    section_id TEXT NOT NULL,
    channel_id TEXT NOT NULL,
    position INTEGER NOT NULL,
    PRIMARY KEY (section_id, channel_id)
);
CREATE TABLE prefs (
    name TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
CREATE TABLE collapsed (
    section_id TEXT PRIMARY KEY
);
CREATE INDEX messages_order ON messages (channel, ts_key);
";

#[cfg(test)]
mod tests;
