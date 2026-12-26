-- A cache file as version 22 wrote it. Never edit: it stands for files on users' disks.
CREATE TABLE drafts (
    key TEXT PRIMARY KEY,
    text TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE TABLE outbox (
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
CREATE TABLE downloads (
    file_id TEXT PRIMARY KEY,
    path TEXT NOT NULL
);
CREATE TABLE scheduled_threads (
    id TEXT PRIMARY KEY,
    channel TEXT NOT NULL,
    thread_ts TEXT NOT NULL
);
CREATE TABLE status_recents (
    position INTEGER PRIMARY KEY,
    emoji TEXT NOT NULL,
    text TEXT NOT NULL,
    clear TEXT NOT NULL
);
CREATE TABLE status_pause (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    until INTEGER NOT NULL
);
CREATE TABLE sidebar_local (
    name TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
CREATE TABLE unsent (
    name TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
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
CREATE INDEX messages_thread ON messages (channel, thread_ts)
WHERE thread_ts IS NOT NULL;

INSERT INTO workspace VALUES (1, 'T1', 'Acme', 'https://acme.example/', 'U0', NULL);
INSERT INTO muted VALUES ('C2');
INSERT INTO sections VALUES ('L1', 'Projects', '', 'standard', NULL, 0);
INSERT INTO section_channels VALUES ('L1', 'C1', 0);
INSERT INTO drafts VALUES ('C1', 'half a thought', 10);
INSERT INTO outbox VALUES (1, 'C1', NULL, 'U0', '1.000001', 'not sent', 0, 0, NULL);
INSERT INTO downloads VALUES ('F1', '/tmp/plan.pdf');
INSERT INTO scheduled_threads VALUES ('Q1', 'C1', '1.000001');
INSERT INTO status_recents VALUES (0, ':palm_tree:', 'Away', 'today');
INSERT INTO status_pause VALUES (1, 1700000000);
INSERT INTO sidebar_local VALUES ('order', '["L1"]');
INSERT INTO prefs VALUES ('sidebar_show', 'unreads');
INSERT INTO prefs VALUES ('sidebar_hide_muted', 'true');
INSERT INTO prefs VALUES ('dms_unreads', 'true');
INSERT INTO collapsed VALUES ('L1');
INSERT INTO recents VALUES ('C1', 10);
INSERT INTO recents VALUES ('C2', 11);
INSERT INTO searches VALUES ('budget', 10);
INSERT INTO searches VALUES ('roadmap', 11);
INSERT INTO unsent VALUES ('gifs:C1', 'waiting');
PRAGMA user_version = 22;
