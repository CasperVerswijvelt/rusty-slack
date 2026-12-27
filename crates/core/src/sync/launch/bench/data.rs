//! The invented workspaces the benches in `bench.rs` run on.

use slack_store::{
    ConversationKind, ConversationRecord, MessageRecord, ReactionRecord, SectionRecord, Store,
    UserRecord, WorkspaceRecord,
};

#[derive(Clone, Copy)]
pub(super) struct Size {
    pub name: &'static str,
    pub convs: usize,
    pub users: usize,
    pub rows: usize,
    /// Unread conversations, spread evenly; 0: one in seven.
    pub unread: usize,
    /// Custom emoji.
    pub emoji: usize,
    /// Channels in the channel browser; 0: not measured.
    pub browser: usize,
}

pub(super) const fn size(name: &'static str, convs: usize, users: usize, rows: usize) -> Size {
    Size {
        name,
        convs,
        users,
        rows,
        unread: 0,
        emoji: 0,
        browser: 0,
    }
}

pub(super) const SIZES: [Size; 8] = [
    size("S", 50, 100, 50),
    size("M", 500, 3_000, 1_000),
    size("L", 5_000, 30_000, 10_000),
    size("Lc", 5_000, 3_000, 1_000),
    size("Lu", 500, 30_000, 1_000),
    size("Lr", 500, 3_000, 10_000),
    // Only when `BENCH_SIZES` names them: a very large workspace and a realistic large one.
    Size {
        unread: 1_000,
        emoji: 5_000,
        browser: 20_000,
        ..size("XL", 20_000, 50_000, 1_000)
    },
    Size {
        unread: 200,
        emoji: 5_000,
        browser: 20_000,
        ..size("real", 2_000, 3_000, 1_000)
    },
];

pub(super) const T0: i64 = 1_700_000_000;
pub(super) const OPEN: &str = "C000000";
/// A channel that is not the open one.
pub(super) const OTHER: &str = "C000001";

pub(super) fn ts(i: usize) -> String {
    format!("{}.000100", T0 + 60 * i as i64)
}

pub(super) fn uid(i: usize) -> String {
    format!("U{i:06}")
}

pub(super) fn user(i: usize) -> UserRecord {
    UserRecord {
        id: uid(i),
        name: format!("user{i}"),
        real_name: format!("Test Person {i}"),
        display_name: format!("person{i}"),
        avatar_url: Some(format!("https://example.invalid/avatar/{i}_72.png")),
        image_192: Some(format!("https://example.invalid/avatar/{i}_192.png")),
        title: Some("Invented role".into()),
        tz: Some("Europe/Brussels".into()),
        status_emoji: i.is_multiple_of(10).then(|| ":palm_tree:".into()),
        status_text: i.is_multiple_of(10).then(|| "Away for a while".into()),
        ..Default::default()
    }
}

/// Six in ten are channels, three DMs, one a group DM.
pub(super) fn conv(i: usize, s: Size) -> ConversationRecord {
    let users = s.users;
    let kind = match i % 10 {
        0..=5 => ConversationKind::Channel,
        6..=8 => ConversationKind::Im,
        _ => ConversationKind::Mpim,
    };
    let unread = match s.unread {
        0 => i % 7 == 3,
        n => i % (s.convs / n) == 3 && i / (s.convs / n) < n,
    };
    ConversationRecord {
        id: format!("C{i:06}"),
        name: match kind {
            ConversationKind::Channel => format!("project-{i}-updates"),
            _ => String::new(),
        },
        kind,
        is_private: i.is_multiple_of(4),
        unread,
        mentions: u32::from(unread && i.is_multiple_of(3)),
        latest_ts: Some(ts(i % 90 + if unread { 100 } else { 0 })),
        dm_peer: (kind == ConversationKind::Im).then(|| uid(1 + i % (users - 1))),
        mpim_members: match kind {
            ConversationKind::Mpim => (1..4).map(|k| uid(1 + (i + k) % (users - 1))).collect(),
            _ => Vec::new(),
        },
        last_read: Some(ts(99)),
    }
}

pub(super) fn message(channel: &str, i: usize, users: usize) -> MessageRecord {
    let author = uid((i * 7) % users.min(200));
    let text = match i % 8 {
        0 => format!("Can <@{}> take a look at item {i} before lunch?", uid(1)),
        1 => format!("Notes are at <https://example.invalid/notes/{i}|the notes page> now."),
        2 => format!("*Done* with step {i}, `cargo test` passes :tada:"),
        _ => format!("Update {i}: the invented report is ready, nothing else changed since."),
    };
    MessageRecord {
        root: None,
        channel: channel.into(),
        ts: ts(i),
        user: Some(author),
        text,
        edited: false,
        reply_count: 0,
        subtype: None,
        author_name: None,
        bot_id: None,
        app_id: None,
        bot: None,
        thread_ts: None,
        latest_reply: None,
        reply_users: Vec::new(),
        reactions: if i.is_multiple_of(10) {
            vec![ReactionRecord {
                name: "eyes".into(),
                count: 2,
                users: vec![uid(1), uid(2)],
            }]
        } else {
            Vec::new()
        },
        files: Vec::new(),
        files_deleted: false,
        attachments: Vec::new(),
        blocks: Vec::new(),
        pinned_to: Vec::new(),
        rich_text: Vec::new(),
    }
}

pub(super) fn sections(convs: usize) -> Vec<SectionRecord> {
    let custom = (0..8).map(|s| SectionRecord {
        id: format!("L{s}"),
        name: format!("Section {s}"),
        emoji: String::new(),
        kind: "standard".into(),
        next_id: None,
        channel_ids: (0..convs / 40)
            .map(|k| format!("C{:06}", (s + 8 * k) * 5 % convs))
            .collect(),
    });
    let built_in = ["channels", "direct_messages"].map(|kind| SectionRecord {
        id: kind.into(),
        name: String::new(),
        emoji: String::new(),
        kind: kind.into(),
        next_id: None,
        channel_ids: Vec::new(),
    });
    custom.chain(built_in).collect()
}

/// A cache file as a sync would leave it, `rows` messages in the open channel.
pub(super) fn fill(path: &std::path::Path, s: Size) -> Store {
    let store = Store::open(path).unwrap();
    store
        .put_workspace(&WorkspaceRecord {
            team_id: "T0".into(),
            team_name: "Invented".into(),
            team_url: "https://example.invalid/".into(),
            self_user_id: uid(0),
            icon_url: None,
        })
        .unwrap();
    let convs: Vec<_> = (0..s.convs).map(|i| conv(i, s)).collect();
    store.replace_conversations(&convs).unwrap();
    let all: Vec<_> = (0..s.users).map(user).collect();
    store.put_users(&all).unwrap();
    store.replace_custom_emoji(&emoji(s.emoji)).unwrap();
    let msgs: Vec<_> = (0..s.rows).map(|i| message(OPEN, i, s.users)).collect();
    store.put_messages(OPEN, &msgs).unwrap();
    for c in [OTHER, "C000002"] {
        let msgs: Vec<_> = (0..100).map(|i| message(c, i, s.users)).collect();
        store.put_messages(c, &msgs).unwrap();
    }
    store
}

/// `n` custom emoji as the cache holds them, every tenth an alias.
pub(super) fn emoji(n: usize) -> Vec<(String, String)> {
    (0..n)
        .map(|i| {
            let value = match i % 10 {
                9 => format!("alias:team-emoji-{:05}", i - 1),
                _ => format!("https://example.invalid/emoji/{i}.png"),
            };
            (format!("team-emoji-{i:05}"), value)
        })
        .collect()
}
