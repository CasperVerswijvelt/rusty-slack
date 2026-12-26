use super::{last_own, newest_said};
use slack_store::MessageRecord;

fn rec(ts: &str, user: &str, text: &str) -> MessageRecord {
    MessageRecord {
        root: None,
        channel: "C1".into(),
        ts: ts.into(),
        user: Some(user.into()),
        text: text.into(),
        edited: false,
        reply_count: 0,
        subtype: None,
        author_name: None,
        bot_id: None,
        app_id: None,
        thread_ts: None,
        latest_reply: None,
        reply_users: Vec::new(),
        reactions: Vec::new(),
        files: Vec::new(),
        files_deleted: false,
        attachments: Vec::new(),
        blocks: Vec::new(),
        pinned_to: Vec::new(),
        rich_text: Vec::new(),
        bot: None,
    }
}

fn with_subtype(mut m: MessageRecord, subtype: &str) -> MessageRecord {
    m.subtype = Some(subtype.into());
    m
}

#[test]
fn picks_the_newest_own_plain_message() {
    let msgs = [
        rec("1.1", "me", "a"),
        rec("2.1", "me", "b"),
        rec("3.1", "you", "c"),
    ];
    assert_eq!(last_own(&msgs, Some("me")).as_deref(), Some("2.1"));
    assert_eq!(last_own(&msgs, None), None);
}

#[test]
fn skips_system_deleted_and_empty_messages() {
    let msgs = [
        rec("1.1", "me", "real"),
        with_subtype(rec("2.1", "me", "joined"), "channel_join"),
        with_subtype(rec("3.1", "me", "topic"), "channel_topic"),
        with_subtype(rec("4.1", "me", "This message was deleted."), "tombstone"),
        rec("5.1", "me", "  "),
    ];
    assert_eq!(last_own(&msgs, Some("me")).as_deref(), Some("1.1"));
}

#[test]
fn nothing_qualifies_gives_none() {
    let msgs = [
        rec("1.1", "you", "hi"),
        with_subtype(rec("2.1", "me", "left"), "channel_leave"),
    ];
    assert_eq!(last_own(&msgs, Some("me")), None);
}

#[test]
fn broadcast_replies_and_shared_files_qualify() {
    let msgs = [
        with_subtype(rec("1.1", "me", "see file"), "file_share"),
        with_subtype(rec("2.1", "me", "also here"), "thread_broadcast"),
    ];
    assert_eq!(last_own(&msgs, Some("me")).as_deref(), Some("2.1"));
}

#[test]
fn the_latest_message_is_anyones_but_not_a_system_line() {
    let msgs = [
        with_subtype(rec("1.1", "bot", "built"), "bot_message"),
        with_subtype(rec("2.1", "you", "joined"), "channel_join"),
        with_subtype(rec("3.1", "you", "This message was deleted."), "tombstone"),
    ];
    assert_eq!(newest_said(&msgs).as_deref(), Some("1.1"));
    assert_eq!(newest_said(&msgs[1..]), None);
}
