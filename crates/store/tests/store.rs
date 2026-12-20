use slack_store::*;

fn msg(ts: &str, text: &str) -> MessageRecord {
    MessageRecord {
        channel: "C1".into(),
        ts: ts.into(),
        user: Some("U1".into()),
        text: text.into(),
        edited: false,
        reply_count: 0,
        subtype: None,
        author_name: None,
        thread_ts: None,
        latest_reply: None,
        reactions: vec![],
        files: vec![],
        attachments: vec![],
        blocks: vec![],
        pinned_to: vec![],
        rich_text: Vec::new(),
    }
}

#[test]
fn schema_version_mismatch_resets_cache() {
    let path = std::env::temp_dir().join(format!("slack-store-test-{}.sqlite", std::process::id()));
    let _ = std::fs::remove_file(&path);
    {
        let s = Store::open(&path).unwrap();
        s.put_messages("C1", &[msg("1.000001", "hi")]).unwrap();
    }
    {
        // Same version keeps data.
        let s = Store::open(&path).unwrap();
        assert_eq!(s.latest_messages("C1", 10).unwrap().len(), 1);
    }
    {
        let c = rusqlite::Connection::open(&path).unwrap();
        c.pragma_update(None, "user_version", 9999).unwrap();
    }
    let s = Store::open(&path).unwrap();
    assert!(s.latest_messages("C1", 10).unwrap().is_empty());
    s.put_messages("C1", &[msg("2.000001", "again")]).unwrap();
    assert_eq!(s.latest_messages("C1", 10).unwrap().len(), 1);
    drop(s);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn put_messages_upserts_by_ts() {
    let s = Store::open_in_memory().unwrap();
    s.put_messages("C1", &[msg("1700000000.000100", "old")])
        .unwrap();
    let mut edited = msg("1700000000.000100", "new");
    edited.edited = true;
    s.put_messages("C1", &[edited]).unwrap();
    s.put_messages("C2", &[msg("1700000000.000100", "other")])
        .unwrap();
    let got = s.latest_messages("C1", 10).unwrap();
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].text, "new");
    assert!(got[0].edited);
    assert_eq!(s.latest_messages("C2", 10).unwrap().len(), 1);
}

#[test]
fn latest_messages_returns_last_n_oldest_first() {
    let s = Store::open_in_memory().unwrap();
    // "999..." sorts after "1000..." lexically; numeric order must win.
    s.put_messages(
        "C1",
        &[
            msg("1700000000.000200", "c"),
            msg("999999999.000100", "a"),
            msg("1700000000.000100", "b"),
            msg("1700000001.000000", "d"),
        ],
    )
    .unwrap();
    let got: Vec<_> = s
        .latest_messages("C1", 3)
        .unwrap()
        .into_iter()
        .map(|m| m.text)
        .collect();
    assert_eq!(got, ["b", "c", "d"]);
    assert_eq!(s.latest_messages("C1", 0).unwrap().len(), 0);
}

#[test]
fn conversations_roundtrip_with_counts() {
    let s = Store::open_in_memory().unwrap();
    let chan = ConversationRecord {
        id: "C1".into(),
        name: "general".into(),
        kind: ConversationKind::Channel,
        is_private: true,
        unread: true,
        mentions: 3,
        latest_ts: Some("1700000000.000100".into()),
        dm_peer: None,
        mpim_members: vec![],
        last_read: None,
    };
    let im = ConversationRecord {
        id: "D1".into(),
        name: "".into(),
        kind: ConversationKind::Im,
        is_private: false,
        unread: false,
        mentions: 0,
        latest_ts: None,
        dm_peer: Some("U2".into()),
        mpim_members: vec![],
        last_read: None,
    };
    let mpim = ConversationRecord {
        id: "G1".into(),
        name: "mpdm".into(),
        kind: ConversationKind::Mpim,
        is_private: true,
        unread: true,
        mentions: 1,
        latest_ts: Some("1.000001".into()),
        dm_peer: None,
        mpim_members: vec!["U1".into(), "U2".into()],
        last_read: Some("1.000001".into()),
    };
    s.put_conversations(&[chan.clone(), im.clone(), mpim.clone()])
        .unwrap();
    assert_eq!(
        s.conversations().unwrap(),
        vec![chan.clone(), im.clone(), mpim.clone()]
    );
    let mut read = chan.clone();
    read.unread = false;
    read.mentions = 0;
    s.put_conversations(std::slice::from_ref(&read)).unwrap();
    assert_eq!(s.conversations().unwrap(), vec![read, im, mpim]);

    let w = WorkspaceRecord {
        team_id: "T1".into(),
        team_name: "Team".into(),
        team_url: "https://t.slack.com/".into(),
        self_user_id: "U1".into(),
        icon_url: Some("https://avatars.slack-edge.com/t_132.png".into()),
    };
    assert_eq!(s.workspace().unwrap(), None);
    s.put_workspace(&w).unwrap();
    assert_eq!(s.workspace().unwrap(), Some(w));

    let u = UserRecord {
        id: "U1".into(),
        name: "a".into(),
        real_name: "A B".into(),
        display_name: "ab".into(),
        avatar_url: Some("https://avatars.slack-edge.com/a_72.png".into()),
        is_bot: false,
        deleted: false,
        title: Some("Engineer".into()),
        tz: Some("Europe/Brussels".into()),
        tz_offset: Some(3600),
        status_text: Some(String::new()),
        status_emoji: Some(":calendar:".into()),
        status_expiration: Some(1_700_003_600),
        image_192: Some("https://avatars.slack-edge.com/a_192.png".into()),
    };
    s.put_users(std::slice::from_ref(&u)).unwrap();
    assert_eq!(s.users(&["U1".into(), "U9".into()]).unwrap(), vec![u]);
}

#[test]
fn known_users_lists_cached_users() {
    let s = Store::open_in_memory().unwrap();
    assert_eq!(s.known_users().unwrap(), vec![]);
    let user = |id: &str, is_bot: bool, deleted: bool| UserRecord {
        id: id.into(),
        name: id.to_lowercase(),
        real_name: format!("Real {id}"),
        display_name: String::new(),
        avatar_url: None,
        is_bot,
        deleted,
        ..Default::default()
    };
    let (bot, gone, person) = (
        user("U3", true, false),
        user("U2", false, true),
        user("U1", false, false),
    );
    s.put_users(&[bot.clone(), gone.clone(), person.clone()])
        .unwrap();
    // Every user, flags kept, by id.
    assert_eq!(s.known_users().unwrap(), vec![person, gone, bot]);
}

fn texts(s: &Store, channel: &str) -> Vec<String> {
    s.latest_messages(channel, 100)
        .unwrap()
        .into_iter()
        .map(|m| m.text)
        .collect()
}

#[test]
fn replace_messages_drops_missing_in_fetched_range() {
    let s = Store::open_in_memory().unwrap();
    s.put_messages(
        "C1",
        &[
            msg("100.000001", "old kept"),
            msg("200.000001", "deleted"),
            msg("300.000001", "kept"),
            msg("400.000001", "deleted too"),
        ],
    )
    .unwrap();
    s.put_messages("C2", &[msg("300.000001", "other channel")])
        .unwrap();
    // A page from ts 200 up: 200 and 400 are gone on Slack, 500 is new.
    let mut bot = msg("500.000001", "new");
    bot.user = None;
    bot.author_name = Some("Deploy bot".into());
    s.replace_messages(
        "C1",
        &[msg("300.000001", "kept"), bot.clone()],
        Some("200.000001"),
    )
    .unwrap();
    assert_eq!(texts(&s, "C1"), ["old kept", "kept", "new"]);
    assert_eq!(
        s.latest_messages("C1", 1).unwrap()[0]
            .author_name
            .as_deref(),
        Some("Deploy bot")
    );
    // The whole history fetched: everything older goes too.
    s.replace_messages("C1", &[msg("300.000001", "kept")], None)
        .unwrap();
    assert_eq!(texts(&s, "C1"), ["kept"]);
    assert_eq!(texts(&s, "C2"), ["other channel"]);
    // A bad ts writes nothing.
    assert!(s.replace_messages("C1", &[], Some("x")).is_err());
    assert_eq!(texts(&s, "C1"), ["kept"]);
}

#[test]
fn replace_conversations_drops_ids_not_given() {
    let s = Store::open_in_memory().unwrap();
    let conv = |id: &str| ConversationRecord {
        id: id.into(),
        name: id.to_lowercase(),
        kind: ConversationKind::Channel,
        is_private: false,
        unread: false,
        mentions: 0,
        latest_ts: None,
        dm_peer: None,
        mpim_members: vec![],
        last_read: None,
    };
    s.put_conversations(&[conv("C1"), conv("C2"), conv("C3")])
        .unwrap();
    let mut c2 = conv("C2");
    c2.unread = true;
    s.replace_conversations(&[c2.clone(), conv("C4")]).unwrap();
    assert_eq!(s.conversations().unwrap(), vec![c2, conv("C4")]);
}

fn reply(ts: &str, parent: &str, text: &str) -> MessageRecord {
    let mut m = msg(ts, text);
    m.thread_ts = Some(parent.into());
    m
}

fn parent(ts: &str, text: &str) -> MessageRecord {
    let mut m = msg(ts, text);
    m.thread_ts = Some(ts.into());
    m.reply_count = 2;
    m.latest_reply = Some("400.000001".into());
    m
}

#[test]
fn old_schema_cache_resets() {
    let path = std::env::temp_dir().join(format!("slack-store-v2-{}.sqlite", std::process::id()));
    let _ = std::fs::remove_file(&path);
    {
        let c = rusqlite::Connection::open(&path).unwrap();
        c.execute_batch(
            "CREATE TABLE messages (channel TEXT, ts TEXT, ts_key INTEGER, text TEXT);
             INSERT INTO messages VALUES ('C1', '1.000001', 1000001, 'old');",
        )
        .unwrap();
        c.pragma_update(None, "user_version", 2).unwrap();
    }
    let s = Store::open(&path).unwrap();
    assert!(s.latest_messages("C1", 10).unwrap().is_empty());
    s.put_messages("C1", &[parent("1.000001", "p")]).unwrap();
    assert_eq!(s.latest_messages("C1", 10).unwrap().len(), 1);
    drop(s);
    let c = rusqlite::Connection::open(&path).unwrap();
    let v: i32 = c
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(v, 15);
    drop(c);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn latest_messages_excludes_thread_replies_but_keeps_parents_and_broadcasts() {
    let s = Store::open_in_memory().unwrap();
    let mut bc = reply("400.000001", "200.000001", "broadcast");
    bc.subtype = Some("thread_broadcast".into());
    s.put_messages(
        "C1",
        &[
            msg("100.000001", "plain"),
            parent("200.000001", "parent"),
            reply("300.000001", "200.000001", "reply"),
            bc,
        ],
    )
    .unwrap();
    assert_eq!(texts(&s, "C1"), ["plain", "parent", "broadcast"]);
}

#[test]
fn messages_before_returns_older_page_oldest_first() {
    let s = Store::open_in_memory().unwrap();
    s.put_messages(
        "C1",
        &[
            msg("100.000001", "a"),
            msg("200.000001", "b"),
            reply("250.000001", "100.000001", "reply"),
            msg("300.000001", "c"),
            msg("400.000001", "d"),
        ],
    )
    .unwrap();
    let got = |before, n| -> Vec<String> {
        s.messages_before("C1", before, n)
            .unwrap()
            .into_iter()
            .map(|m| m.text)
            .collect()
    };
    assert_eq!(got("400.000001", 2), ["b", "c"]);
    assert_eq!(got("400.000001", 10), ["a", "b", "c"]);
    assert!(got("100.000001", 10).is_empty());
    assert!(s.messages_before("C1", "x", 1).is_err());
}

#[test]
fn thread_messages_returns_parent_and_replies_in_order() {
    let s = Store::open_in_memory().unwrap();
    s.put_messages(
        "C1",
        &[
            reply("400.000001", "200.000001", "r2"),
            msg("100.000001", "before"),
            reply("300.000001", "200.000001", "r1"),
            parent("200.000001", "parent"),
            reply("350.000001", "150.000001", "other thread"),
        ],
    )
    .unwrap();
    let got: Vec<_> = s
        .thread_messages("C1", "200.000001")
        .unwrap()
        .into_iter()
        .map(|m| m.text)
        .collect();
    assert_eq!(got, ["parent", "r1", "r2"]);
}

#[test]
fn reactions_roundtrip() {
    let s = Store::open_in_memory().unwrap();
    let mut m = msg("100.000001", "x");
    m.reactions = vec![
        ReactionRecord {
            name: "+1".into(),
            count: 2,
            users: vec!["U1".into(), "U2".into()],
        },
        ReactionRecord {
            name: "-1".into(),
            count: 1,
            users: vec!["U3".into()],
        },
    ];
    s.put_messages("C1", std::slice::from_ref(&m)).unwrap();
    assert_eq!(s.latest_messages("C1", 1).unwrap(), vec![m]);
}

#[test]
fn last_read_roundtrip() {
    let s = Store::open_in_memory().unwrap();
    let conv = ConversationRecord {
        id: "C1".into(),
        name: "general".into(),
        kind: ConversationKind::Channel,
        is_private: false,
        unread: true,
        mentions: 0,
        latest_ts: None,
        dm_peer: None,
        mpim_members: vec![],
        last_read: Some("100.000001".into()),
    };
    s.put_conversations(std::slice::from_ref(&conv)).unwrap();
    assert_eq!(
        s.conversations().unwrap()[0].last_read.as_deref(),
        Some("100.000001")
    );
    s.set_last_read("C1", "200.000001").unwrap();
    assert_eq!(
        s.conversations().unwrap()[0].last_read.as_deref(),
        Some("200.000001")
    );
}

#[test]
fn delete_message_removes_row() {
    let s = Store::open_in_memory().unwrap();
    s.put_messages("C1", &[msg("100.000001", "a"), msg("200.000001", "b")])
        .unwrap();
    s.put_messages("C2", &[msg("100.000001", "other")]).unwrap();
    s.delete_message("C1", "100.000001").unwrap();
    assert_eq!(texts(&s, "C1"), ["b"]);
    assert_eq!(texts(&s, "C2"), ["other"]);
    s.delete_message("C1", "999.000001").unwrap();
}

#[test]
fn replace_messages_keeps_thread_replies() {
    let s = Store::open_in_memory().unwrap();
    s.put_messages(
        "C1",
        &[
            parent("200.000001", "parent"),
            reply("300.000001", "200.000001", "reply"),
            msg("400.000001", "gone"),
        ],
    )
    .unwrap();
    s.replace_messages("C1", &[parent("200.000001", "parent")], None)
        .unwrap();
    assert_eq!(texts(&s, "C1"), ["parent"]);
    assert_eq!(s.thread_messages("C1", "200.000001").unwrap().len(), 2);
}

#[test]
fn replace_range_keeps_newer_and_older_rows() {
    let s = Store::open_in_memory().unwrap();
    s.put_messages(
        "C1",
        &[
            msg("100.000001", "older"),
            msg("200.000001", "edge from"),
            msg("250.000001", "deleted"),
            reply("260.000001", "200.000001", "reply kept"),
            msg("300.000001", "edge to"),
            msg("400.000001", "newer"),
        ],
    )
    .unwrap();
    s.replace_range(
        "C1",
        &[msg("200.000001", "edge from"), msg("220.000001", "new")],
        "200.000001",
        "300.000001",
    )
    .unwrap();
    assert_eq!(
        texts(&s, "C1"),
        ["older", "edge from", "new", "edge to", "newer"]
    );
    assert_eq!(s.thread_messages("C1", "200.000001").unwrap().len(), 2);
}

#[test]
fn replace_thread_drops_replies_deleted_elsewhere() {
    let s = Store::open_in_memory().unwrap();
    s.put_messages(
        "C1",
        &[
            parent("200.000001", "parent"),
            reply("300.000001", "200.000001", "r1"),
            reply("400.000001", "200.000001", "deleted"),
            reply("450.000001", "150.000001", "other thread"),
            msg("500.000001", "top"),
        ],
    )
    .unwrap();
    s.replace_thread(
        "C1",
        "200.000001",
        &[
            parent("200.000001", "parent v2"),
            reply("300.000001", "200.000001", "r1"),
            reply("600.000001", "200.000001", "r3"),
        ],
        None,
    )
    .unwrap();
    let got: Vec<_> = s
        .thread_messages("C1", "200.000001")
        .unwrap()
        .into_iter()
        .map(|m| m.text)
        .collect();
    assert_eq!(got, ["parent v2", "r1", "r3"]);
    assert_eq!(s.thread_messages("C1", "150.000001").unwrap().len(), 1);
    assert_eq!(texts(&s, "C1"), ["parent v2", "top"]);
}

#[test]
fn replace_thread_keeps_rows_beyond_fetched_range_and_broadcasts() {
    let s = Store::open_in_memory().unwrap();
    let mut broadcast = reply("350.000001", "200.000001", "broadcast");
    broadcast.subtype = Some("thread_broadcast".into());
    s.put_messages(
        "C1",
        &[
            parent("200.000001", "parent"),
            reply("300.000001", "200.000001", "r1"),
            broadcast,
            reply("400.000001", "200.000001", "deleted"),
            reply("700.000001", "200.000001", "past the cap"),
        ],
    )
    .unwrap();
    // A capped fetch: replies up to 500 only.
    s.replace_thread(
        "C1",
        "200.000001",
        &[
            parent("200.000001", "parent"),
            reply("300.000001", "200.000001", "r1"),
            reply("500.000001", "200.000001", "r2"),
        ],
        Some("500.000001"),
    )
    .unwrap();
    let got: Vec<_> = s
        .thread_messages("C1", "200.000001")
        .unwrap()
        .into_iter()
        .map(|m| m.text)
        .collect();
    assert_eq!(got, ["parent", "r1", "broadcast", "r2", "past the cap"]);
}

#[test]
fn files_survive_store_roundtrip() {
    let s = Store::open_in_memory().unwrap();
    let mut m = parent("100.000001", "see attached");
    m.files = vec![
        FileRecord {
            id: "F1".into(),
            name: Some("shot.png".into()),
            title: Some("Shot".into()),
            mimetype: Some("image/png".into()),
            filetype: Some("png".into()),
            size: Some(1_234_567),
            url_private: Some("https://files.slack.com/files-pri/T1-F1/shot.png".into()),
            url_private_download: Some(
                "https://files.slack.com/files-pri/T1-F1/download/shot.png".into(),
            ),
            thumbs: vec![
                ThumbRecord {
                    size: 360,
                    url: "https://files.slack.com/t360.png".into(),
                    w: Some(360),
                    h: Some(270),
                },
                ThumbRecord {
                    size: 720,
                    url: "https://files.slack.com/t720.png".into(),
                    w: None,
                    h: None,
                },
            ],
            original_w: Some(1440),
            original_h: Some(1080),
        },
        FileRecord {
            id: "F2".into(),
            ..FileRecord::default()
        },
    ];
    let mut r = reply("100.000002", "100.000001", "and this");
    r.files = vec![FileRecord {
        id: "F3".into(),
        filetype: Some("pdf".into()),
        ..FileRecord::default()
    }];
    s.put_messages("C1", &[m.clone(), r.clone()]).unwrap();
    assert_eq!(s.latest_messages("C1", 1).unwrap(), vec![m.clone()]);
    assert_eq!(
        s.thread_messages("C1", "100.000001").unwrap(),
        vec![m.clone(), r.clone()]
    );
    assert_eq!(s.message("C1", "100.000002").unwrap(), Some(r));
    assert_eq!(s.message("C1", "9.000001").unwrap(), None);
}

#[test]
fn custom_emoji_replace_and_read() {
    let s = Store::open_in_memory().unwrap();
    let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
    s.replace_custom_emoji(&[pair("a", "https://x/a.png"), pair("b", "alias:a")])
        .unwrap();
    s.replace_custom_emoji(&[pair("c", "alias:a")]).unwrap();
    assert_eq!(s.custom_emoji().unwrap(), vec![pair("c", "alias:a")]);
}

#[test]
fn muted_replace_and_read() {
    let s = Store::open_in_memory().unwrap();
    let ids = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert!(s.muted().unwrap().is_empty());
    s.replace_muted(&ids(&["C2", "C1", "C2"])).unwrap();
    assert_eq!(s.muted().unwrap(), ids(&["C1", "C2"]));
    s.replace_muted(&ids(&["D1"])).unwrap();
    assert_eq!(s.muted().unwrap(), ids(&["D1"]));
    s.replace_muted(&[]).unwrap();
    assert!(s.muted().unwrap().is_empty());
}

/// Drafts are user-authored: a schema version change drops the cache but keeps them.
#[test]
fn drafts_survive_schema_bump() {
    let path =
        std::env::temp_dir().join(format!("slack-store-drafts-{}.sqlite", std::process::id()));
    let _ = std::fs::remove_file(&path);
    {
        let s = Store::open(&path).unwrap();
        s.put_messages("C1", &[msg("1.000001", "hi")]).unwrap();
        s.save_draft("C1", "half a thought", 10).unwrap();
        s.save_draft("C1:1.000001", "a reply", 11).unwrap();
        s.save_draft("C2", "gone", 12).unwrap();
        s.delete_draft("C2").unwrap();
        s.touch_recent("C1", 10).unwrap();
        s.replace_sections(&[section("L1", "standard", None, &["C1"])])
            .unwrap();
        s.set_collapsed("L1", true).unwrap();
        s.set_pref("channel_sort", "recent").unwrap();
    }
    {
        let c = rusqlite::Connection::open(&path).unwrap();
        c.pragma_update(None, "user_version", 9999).unwrap();
    }
    let s = Store::open(&path).unwrap();
    assert!(s.latest_messages("C1", 10).unwrap().is_empty());
    assert!(s.recents().unwrap().is_empty(), "recents are cache");
    assert!(s.sections().unwrap().is_empty(), "sections are cache");
    assert!(
        s.collapsed().unwrap().is_empty(),
        "collapse resets (logged cost)"
    );
    assert_eq!(s.pref("channel_sort").unwrap(), None);
    let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
    assert_eq!(
        s.drafts().unwrap(),
        vec![pair("C1", "half a thought"), pair("C1:1.000001", "a reply")]
    );
    s.save_draft("C1", "edited", 13).unwrap();
    assert_eq!(s.drafts().unwrap()[0], pair("C1", "edited"));
    drop(s);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn recents_keep_the_newest_fifty() {
    let s = Store::open_in_memory().unwrap();
    for i in 0..=slack_store::MAX_RECENTS as i64 {
        s.touch_recent(&format!("C{i}"), i).unwrap();
    }
    let r = s.recents().unwrap();
    assert_eq!(r.len(), slack_store::MAX_RECENTS);
    assert_eq!(r[0], format!("C{}", slack_store::MAX_RECENTS));
    assert!(!r.contains(&"C0".to_string()), "the oldest goes");
}

fn section(id: &str, kind: &str, next: Option<&str>, channels: &[&str]) -> SectionRecord {
    SectionRecord {
        id: id.into(),
        name: format!("name {id}"),
        emoji: format!("e{id}"),
        kind: kind.into(),
        next_id: next.map(Into::into),
        channel_ids: channels.iter().map(|c| c.to_string()).collect(),
    }
}

#[test]
fn sections_replace_and_read_in_list_order() {
    let s = Store::open_in_memory().unwrap();
    let a = section("L2", "standard", Some("L1"), &["C2", "C1"]);
    let b = section("L1", "channels", None, &[]);
    s.replace_sections(&[a.clone(), b.clone()]).unwrap();
    assert_eq!(s.sections().unwrap(), vec![a.clone(), b]);
    s.replace_sections(std::slice::from_ref(&a)).unwrap();
    assert_eq!(s.sections().unwrap(), vec![a], "replace drops the rest");
}

#[test]
fn prefs_set_and_overwrite() {
    let s = Store::open_in_memory().unwrap();
    assert_eq!(s.pref("channel_sort").unwrap(), None);
    s.set_pref("channel_sort", "default").unwrap();
    s.set_pref("channel_sort", "recent").unwrap();
    assert_eq!(s.pref("channel_sort").unwrap().as_deref(), Some("recent"));
}

#[test]
fn collapse_survives_restart() {
    let path = std::env::temp_dir().join(format!(
        "slack-store-collapse-{}.sqlite",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&path);
    {
        let s = Store::open(&path).unwrap();
        s.set_collapsed("L1", true).unwrap();
        s.set_collapsed("L2", true).unwrap();
        s.set_collapsed("L2", false).unwrap();
        s.set_collapsed("L3", true).unwrap();
    }
    let s = Store::open(&path).unwrap();
    assert_eq!(s.collapsed().unwrap(), ["L1", "L3"]);
    drop(s);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn attachments_survive_cache_round_trip() {
    let attachment = AttachmentRecord {
        id: Some(1),
        title: Some("Example".into()),
        title_link: Some("https://example.com/a".into()),
        from_url: Some("https://example.com/a".into()),
        color: Some("36a64f".into()),
        image_url: Some("https://example.com/i.png".into()),
        image_width: Some(640),
        image_height: Some(480),
        fields: vec![AttachmentFieldRecord {
            title: Some("Status".into()),
            value: Some("open".into()),
            short: true,
        }],
        message_blocks: vec![BlockRecord::Header { text: "h".into() }],
        ..AttachmentRecord::default()
    };
    let blocks = vec![
        BlockRecord::Section {
            text: Some(BlockTextRecord {
                text: "*hi*".into(),
                mrkdwn: true,
            }),
            fields: vec![],
            accessory_image: Some(BlockImageRecord {
                url: "https://example.com/a.png".into(),
                alt: None,
            }),
        },
        BlockRecord::Context {
            elements: vec![ContextElementRecord::Image {
                url: "https://example.com/c.png".into(),
                alt: Some("c".into()),
            }],
        },
        BlockRecord::Divider,
        BlockRecord::Other,
    ];
    let mut m = msg("1.000001", "link");
    m.attachments = vec![attachment];
    m.blocks = blocks;
    m.pinned_to = vec!["C1".into()];
    let s = Store::open_in_memory().unwrap();
    s.put_messages("C1", std::slice::from_ref(&m)).unwrap();
    assert_eq!(s.message("C1", "1.000001").unwrap().unwrap(), m);
    assert_eq!(s.latest_messages("C1", 10).unwrap(), vec![m]);
}

#[test]
fn scheduled_threads_persist_and_prune() {
    let path =
        std::env::temp_dir().join(format!("slack-store-sched-{}.sqlite", std::process::id()));
    let _ = std::fs::remove_file(&path);
    {
        let s = Store::open(&path).unwrap();
        s.put_scheduled_thread("Q1", "C1", "1.000001").unwrap();
        s.put_scheduled_thread("Q2", "C1", "2.000001").unwrap();
    }
    let s = Store::open(&path).unwrap();
    assert_eq!(
        s.scheduled_thread("Q1").unwrap().as_deref(),
        Some("1.000001")
    );
    s.retain_scheduled_threads(&["Q2".to_string()]).unwrap();
    assert_eq!(s.scheduled_thread("Q1").unwrap(), None);
    s.delete_scheduled_thread("Q2").unwrap();
    assert_eq!(s.scheduled_thread("Q2").unwrap(), None);
    drop(s);
    let _ = std::fs::remove_file(&path);
}
