//! Schema and version. Bump `VERSION` on any change: the cache is disposable and is reset,
//! all but the [`KEPT`] tables. A change to any of those needs a real migration. An index can be
//! added without a bump, as [`THREAD_INDEX`].
//!
//! A new table is listed in `KEPT` or in `DISPOSABLE`: what Slack can give back may drop, what
//! only this computer knows may not. A test fails for a table in neither.

pub const VERSION: i32 = 26;

/// The tables a version change keeps, each created on every open.
pub const KEPT: [(&str, &str); 16] = [
    (DRAFTS_TABLE, DRAFTS_SQL),
    (EDITS_TABLE, EDITS_SQL),
    (OUTBOX_TABLE, OUTBOX_SQL),
    (DOWNLOADS_TABLE, DOWNLOADS_SQL),
    (SCHEDULED_THREADS_TABLE, SCHEDULED_THREADS_SQL),
    (STATUS_RECENTS_TABLE, STATUS_RECENTS_SQL),
    (STATUS_PAUSE_TABLE, STATUS_PAUSE_SQL),
    (SIDEBAR_LOCAL_TABLE, SIDEBAR_LOCAL_SQL),
    (UNSENT_TABLE, UNSENT_SQL),
    (PREFS_TABLE, PREFS_SQL),
    (COLLAPSED_TABLE, COLLAPSED_SQL),
    (RECENTS_TABLE, RECENTS_SQL),
    (SEARCHES_TABLE, SEARCHES_SQL),
    (EMOJI_USE_TABLE, EMOJI_USE_SQL),
    (SAVED_DRAFTS_TABLE, SAVED_DRAFTS_SQL),
    (FILE_VIEWS_TABLE, FILE_VIEWS_SQL),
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

/// Drafts put aside with "Save as draft": user-authored like drafts, and kept the same way.
/// An id is never used again: a pick under way is known by it.
const SAVED_DRAFTS_TABLE: &str = "saved_drafts";
const SAVED_DRAFTS_SQL: &str = "
CREATE TABLE IF NOT EXISTS saved_drafts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    key TEXT NOT NULL,
    text TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);
";

/// Message edits not saved: user-authored like drafts, and kept the same way.
const EDITS_TABLE: &str = "edits";
const EDITS_SQL: &str = "
CREATE TABLE IF NOT EXISTS edits (
    channel TEXT NOT NULL,
    ts TEXT NOT NULL,
    value TEXT NOT NULL,
    PRIMARY KEY (channel, ts)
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

/// Choices made here and never sent to Slack: the sidebar filters and hide muted, the filters of
/// DMs and Activity, the VIP switch, the closed DMs, the reminders told. Slack's own values in it (`channel_sort`,
/// `vip_users`, `sidebar_behavior`) are only for the start: a sync writes over them. A sort or
/// VIP list that Slack's answer leaves out stays as it was, as after any restart.
const PREFS_TABLE: &str = "prefs";
const PREFS_SQL: &str = "
CREATE TABLE IF NOT EXISTS prefs (
    name TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
";

/// The sections folded here: Slack is not told. An id it no longer lists folds nothing.
const COLLAPSED_TABLE: &str = "collapsed";
const COLLAPSED_SQL: &str = "
CREATE TABLE IF NOT EXISTS collapsed (
    section_id TEXT PRIMARY KEY
);
";

/// The conversations opened here, which order "Jump to". One you are no longer in is skipped.
const RECENTS_TABLE: &str = "recents";
const RECENTS_SQL: &str = "
CREATE TABLE IF NOT EXISTS recents (
    channel TEXT PRIMARY KEY,
    opened_at INTEGER NOT NULL
);
";

/// The files looked at here, for "Recently viewed": ids only, Slack keeps no list we can ask for.
const FILE_VIEWS_TABLE: &str = "file_views";
const FILE_VIEWS_SQL: &str = "
CREATE TABLE IF NOT EXISTS file_views (
    file_id TEXT PRIMARY KEY,
    viewed_at INTEGER NOT NULL
);
";

/// The searches typed here. Private: never log them.
const SEARCHES_TABLE: &str = "searches";
const SEARCHES_SQL: &str = "
CREATE TABLE IF NOT EXISTS searches (
    text TEXT PRIMARY KEY,
    searched_at INTEGER NOT NULL
);
";

/// The emoji you used, counted here for "Frequently used": Slack does not take our counts.
const EMOJI_USE_TABLE: &str = "emoji_use";
const EMOJI_USE_SQL: &str = "
CREATE TABLE IF NOT EXISTS emoji_use (
    name TEXT PRIMARY KEY,
    count INTEGER NOT NULL,
    used_at INTEGER NOT NULL
);
";

/// The tables a version change drops, each with where its rows come from again.
#[cfg(test)]
const DISPOSABLE: [(&str, &str); 8] = [
    ("workspace", "client.userBoot, at each sync"),
    (
        "conversations",
        "client.userBoot and client.counts, at each sync",
    ),
    ("users", "users.info, when a name is needed"),
    (
        "messages",
        "the history, when a conversation opens; what Slack does not have is in outbox",
    ),
    ("custom_emoji", "emoji.list, once a launch"),
    (
        "muted",
        "Slack's mute prefs, at each sync; a mute is always written there",
    ),
    (
        "sections",
        "users.channelSections.list, at each sync; the local order is in sidebar_local",
    ),
    ("section_channels", "as sections, the stars from stars.list"),
];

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
    reply_users TEXT NOT NULL,
    root TEXT,
    PRIMARY KEY (channel, ts)
);
CREATE TABLE custom_emoji (
    name TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
CREATE TABLE muted (
    id TEXT PRIMARY KEY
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
CREATE INDEX messages_order ON messages (channel, ts_key);
";

#[cfg(test)]
mod tests;
