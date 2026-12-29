use slack_store::*;

use crate::support::*;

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
fn replace_thread_keeps_broadcasts() {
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
        ],
    )
    .unwrap();
    s.replace_thread(
        "C1",
        "200.000001",
        &[
            parent("200.000001", "parent"),
            reply("300.000001", "200.000001", "r1"),
            reply("500.000001", "200.000001", "r2"),
        ],
    )
    .unwrap();
    let got: Vec<_> = s
        .thread_messages("C1", "200.000001")
        .unwrap()
        .into_iter()
        .map(|m| m.text)
        .collect();
    assert_eq!(got, ["parent", "r1", "broadcast", "r2"]);
}

#[test]
fn an_arrival_writes_the_message_and_the_conversation() {
    let s = Store::open_in_memory().unwrap();
    let conv = ConversationRecord {
        id: "C1".into(),
        name: "general".into(),
        kind: ConversationKind::Channel,
        is_private: false,
        unread: true,
        mentions: 1,
        latest_ts: Some("100.000001".into()),
        dm_peer: None,
        mpim_members: Vec::new(),
        last_read: None,
    };
    let bad = [msg("100.000001", "a"), msg("x", "b")];
    assert!(s.put_arrival("C1", &bad, Some(&conv)).is_err());
    assert!(s.conversations().unwrap().is_empty());
    assert!(texts(&s, "C1").is_empty());

    s.put_arrival("C1", &bad[..1], Some(&conv)).unwrap();
    assert_eq!(texts(&s, "C1"), ["a"]);
    assert_eq!(s.conversations().unwrap(), [conv]);
}

#[test]
fn a_parent_keeps_its_repliers() {
    let s = Store::open_in_memory().unwrap();
    let mut root = parent("200.000001", "parent");
    root.reply_users = vec!["U2".into(), "U1".into()];
    s.put_messages("C1", std::slice::from_ref(&root)).unwrap();
    assert_eq!(s.thread_messages("C1", "200.000001").unwrap(), [root]);
}

/// The parent a broadcast quotes outlives writes that do not name it, and goes with its parent.
#[test]
fn a_broadcasts_root_is_kept_until_its_parent_is_deleted() {
    let s = Store::open_in_memory().unwrap();
    let mut bare = reply("400.000001", "200.000001", "broadcast");
    bare.subtype = Some("thread_broadcast".into());
    let root = RootRecord {
        text: "parent".into(),
        files: vec!["plan.pdf".into()],
        me_by: None,
    };
    let mut full = bare.clone();
    full.root = Some(root.clone());
    s.put_messages("C1", &[full]).unwrap();
    let kept = |s: &Store| s.message("C1", "400.000001").unwrap().unwrap().root;
    assert_eq!(kept(&s), Some(root.clone()));

    let again = std::slice::from_ref(&bare);
    s.put_messages("C1", again).unwrap();
    s.replace_messages("C1", again, None).unwrap();
    s.replace_range("C1", again, "300.000001", "500.000001")
        .unwrap();
    s.replace_thread("C1", "200.000001", again).unwrap();
    assert_eq!(kept(&s), Some(root));

    s.delete_message("C1", "200.000001").unwrap();
    assert_eq!(kept(&s), Some(RootRecord::default()));
}

#[test]
fn a_message_that_cannot_be_read_is_left_out_alone() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache.sqlite");
    let s = Store::open(&path).unwrap();
    let root = parent("100.000001", "root");
    let page = [
        root,
        reply("150.000001", "100.000001", "reply"),
        msg("200.000001", "b"),
        msg("300.000001", "c"),
    ];
    s.put_messages("C1", &page).unwrap();
    let spoil = |column: &str, ts: &str| {
        let sql = format!("UPDATE messages SET {column} = '{{' WHERE ts = '{ts}'");
        let conn = rusqlite::Connection::open(&path).unwrap();
        assert_eq!(conn.execute(&sql, []).unwrap(), 1);
    };
    spoil("reactions", "200.000001");
    assert_eq!(texts(&s, "C1"), ["root", "c"]);
    assert_eq!(s.message("C1", "200.000001").unwrap(), None);
    spoil("reply_count", "150.000001");
    let thread = s.thread_messages("C1", "100.000001").unwrap();
    assert_eq!(thread.len(), 1);
}
