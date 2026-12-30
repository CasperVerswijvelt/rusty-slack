use super::*;
use slack_store::{FileRecord, ReactionRecord};

fn file_record(id: &str) -> FileRecord {
    FileRecord {
        id: id.into(),
        name: Some(format!("{id}.png")),
        ..Default::default()
    }
}

fn channel(name: &str, kind: ChannelKind) -> ChannelRow {
    ChannelRow {
        id: "C1".into(),
        peer: None,
        name: name.into(),
        kind,
        unread: false,
        mentions: 0,
        avatar: None,
        has_draft: false,
        last_activity: None,
        member_count: 0,
        muted: false,
        presence: None,
        out_of_sight: false,
        starred: false,
        a11y_label: String::new(),
        general: false,
        second_name: String::new(),
        search_name: String::new(),
        last_message: String::new(),
        aliases: Vec::new(),
        home: SectionKind::Channels,
        vip: false,
        vip_can_change: false,
        lifted_from: None,
        status: None,
    }
}

#[test]
fn sidebar_row_a11y_label_reads_unread_and_mentions() {
    let mut r = channel("general", ChannelKind::Channel);
    assert_eq!(r.read_label(), "general");
    r.unread = true;
    assert_eq!(r.read_label(), "general, unread");
    r.mentions = 1;
    assert_eq!(r.read_label(), "general, unread, 1 mention");
    r.mentions = 3;
    r.muted = true;
    assert_eq!(r.read_label(), "general, unread, 3 mentions, muted");

    let mut dm = channel("Ana", ChannelKind::Im);
    dm.presence = Some(Presence::Active);
    assert_eq!(dm.read_label(), "Ana, active");
    dm.presence = Some(Presence::Away);
    dm.unread = true;
    assert_eq!(dm.read_label(), "Ana, away, unread");
    // Presence is only for a person.
    let mut group = channel("Ana, Bob", ChannelKind::Mpim);
    group.presence = Some(Presence::Active);
    assert_eq!(group.read_label(), "Ana, Bob");

    let mut private = channel("plans", ChannelKind::PrivateChannel);
    assert_eq!(private.read_label(), "plans, private");
    private.has_draft = true;
    assert_eq!(private.read_label(), "plans, private, draft");
}

#[test]
fn rail_tile_a11y_label_reads_unread() {
    let label = |unread, mentions, reminders, signed_out| {
        let badge = RailBadge {
            unread,
            mentions,
            reminders,
        };
        rail_tile_label("Acme", badge, signed_out)
    };
    assert_eq!(label(false, 0, 0, false), "Acme");
    assert_eq!(label(true, 0, 0, false), "Acme, has unread messages");
    // A count wins over the dot.
    assert_eq!(label(true, 2, 0, false), "Acme, 2 mentions");
    assert_eq!(label(false, 1, 0, false), "Acme, 1 mention");
    assert_eq!(label(true, 0, 1, false), "Acme, 1 reminder due");
    assert_eq!(label(true, 1, 2, false), "Acme, 1 mention, 2 reminders due");
    assert_eq!(label(false, 0, 0, true), "Acme, signed out");
}

fn row_of(m: &MessageRecord) -> MessageRow {
    let ctx = RowContext {
        self_id: Some("U0"),
        read_cursor: None,
        saved: None,
        uses: None,
        texts: None,
        hidden_files: None,
    };
    message_rows(std::slice::from_ref(m), &Names, chrono_tz::UTC, ctx).remove(0)
}

#[test]
fn message_row_a11y_label_reads_author_time_and_replies() {
    let mut m = msg(utc(2023, 11, 14, 10, 42), Some("U1"), "Shipping *today*.");
    let plain = row_of(&m);
    assert_eq!(
        plain.a11y_label(Default::default()),
        format!("ann, {}, Shipping today", plain.time_label)
    );

    m.reply_count = 3;
    m.reactions = vec![
        ReactionRecord {
            name: "tada".into(),
            count: 1,
            users: vec![],
        },
        ReactionRecord {
            name: "eyes".into(),
            count: 1,
            users: vec![],
        },
    ];
    let r = row_of(&m);
    assert_eq!(
        r.a11y_label(Default::default()),
        format!(
            "ann, {}, Shipping today. reactions: tada 1, eyes 1. 3 replies",
            r.time_label
        )
    );

    // With the newest reply known the sentence says when, seen from the day it is read on.
    m.latest_reply = Some(m.ts.clone());
    let on = |d| chrono::NaiveDate::from_ymd_opt(2023, 11, d).unwrap();
    let said = row_of(&m).a11y_label(on(14));
    assert!(
        said.ends_with(&format!("3 replies, last reply today at {}", r.time_label)),
        "{said}"
    );
    assert_eq!(
        row_of(&m).reply_bar_label(on(17)),
        "3 replies, last reply 3 days ago. View thread"
    );
    m.latest_reply = None;

    m.reply_count = 1;
    m.reactions.truncate(1);
    assert!(
        row_of(&m)
            .a11y_label(Default::default())
            .ends_with("Shipping today. reactions: tada 1. 1 reply")
    );

    // Edited, files, saved for later.
    m.reply_count = 0;
    m.reactions.clear();
    m.edited = true;
    m.files = vec![file_record("F1"), file_record("F2")];
    assert!(
        row_of(&m)
            .a11y_label(Default::default())
            .ends_with("Shipping today. F1.png, F2.png. edited"),
        "{}",
        row_of(&m).a11y_label(Default::default())
    );
    m.edited = false;
    m.files.clear();

    // Long text is cut.
    m.text = "word ".repeat(200);
    let long = row_of(&m).a11y_label(Default::default());
    assert!(long.chars().count() < 400, "{long}");
    assert!(long.ends_with("word… message continues"), "{long}");
}

#[test]
fn message_row_a11y_label_reads_state_between_files_and_reactions() {
    let mut m = msg(utc(2023, 11, 14, 10, 42), Some("U1"), "Plan.");
    m.files = vec![file_record("F1")];
    m.edited = true;
    m.reply_count = 2;
    m.reactions = vec![ReactionRecord {
        name: "sweat_smile".into(),
        count: 4,
        users: vec![],
    }];
    let mut row = row_of(&m);
    row.pinned_by = Some("you".into());
    row.saved = true;
    let head = format!("ann, {}, Plan. F1.png", row.time_label);
    let tail = "edited. pinned. saved for later. reactions: sweat smile 4. 2 replies";
    assert_eq!(
        row.a11y_label(Default::default()),
        format!("{head}. {tail}")
    );
    row.send_state = SendState::Pending;
    assert_eq!(
        row.a11y_label(Default::default()),
        format!("{head}. sending. {tail}")
    );
    row.send_state = SendState::Failed;
    assert_eq!(
        row.a11y_label(Default::default()),
        format!("{head}. not sent. {tail}")
    );
}

#[test]
fn a_message_list_is_named_by_its_conversation() {
    assert_eq!(feed_label("#general", false), "Messages in #general");
    assert_eq!(feed_label("#general", true), "Thread in #general");
}
