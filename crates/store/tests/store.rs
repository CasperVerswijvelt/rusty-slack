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
    };
    assert_eq!(s.workspace().unwrap(), None);
    s.put_workspace(&w).unwrap();
    assert_eq!(s.workspace().unwrap(), Some(w));

    let u = UserRecord {
        id: "U1".into(),
        name: "a".into(),
        real_name: "A B".into(),
        display_name: "ab".into(),
    };
    s.put_users(std::slice::from_ref(&u)).unwrap();
    assert_eq!(s.users(&["U1".into(), "U9".into()]).unwrap(), vec![u]);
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
    };
    s.put_conversations(&[conv("C1"), conv("C2"), conv("C3")])
        .unwrap();
    let mut c2 = conv("C2");
    c2.unread = true;
    s.replace_conversations(&[c2.clone(), conv("C4")]).unwrap();
    assert_eq!(s.conversations().unwrap(), vec![c2, conv("C4")]);
}
