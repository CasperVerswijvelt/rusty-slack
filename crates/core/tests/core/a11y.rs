use super::*;
use slack_store::ReactionRecord;

fn channel(name: &str, kind: ChannelKind) -> ChannelRow {
    ChannelRow {
        id: "C1".into(),
        name: name.into(),
        kind,
        unread: false,
        mentions: 0,
        avatar: None,
        has_draft: false,
        member_count: 0,
        muted: false,
        presence: None,
        collapsed_hidden: false,
        starred: false,
        status: None,
    }
}

#[test]
fn sidebar_row_a11y_label_reads_unread_and_mentions() {
    let mut r = channel("general", ChannelKind::Channel);
    assert_eq!(r.a11y_label(), "general");
    r.unread = true;
    assert_eq!(r.a11y_label(), "general, unread");
    r.mentions = 1;
    assert_eq!(r.a11y_label(), "general, unread, 1 mention");
    r.mentions = 3;
    r.muted = true;
    assert_eq!(r.a11y_label(), "general, unread, 3 mentions, muted");

    let mut dm = channel("Ana", ChannelKind::Im);
    dm.presence = Some(Presence::Active);
    assert_eq!(dm.a11y_label(), "Ana, active");
    dm.presence = Some(Presence::Away);
    dm.unread = true;
    assert_eq!(dm.a11y_label(), "Ana, away, unread");
    // Presence is only for a person.
    let mut group = channel("Ana, Bob", ChannelKind::Mpim);
    group.presence = Some(Presence::Active);
    assert_eq!(group.a11y_label(), "Ana, Bob");
}

#[test]
fn rail_tile_a11y_label_reads_unread() {
    assert_eq!(rail_tile_label("Acme", false, 0, false), "Acme");
    assert_eq!(
        rail_tile_label("Acme", true, 0, false),
        "Acme, has unread messages"
    );
    // A count wins over the dot.
    assert_eq!(rail_tile_label("Acme", true, 2, false), "Acme, 2 mentions");
    assert_eq!(rail_tile_label("Acme", false, 1, false), "Acme, 1 mention");
    assert_eq!(rail_tile_label("Acme", false, 0, true), "Acme, signed out");
}

fn row_of(m: &MessageRecord) -> MessageRow {
    let ctx = RowContext {
        self_id: Some("U0"),
        read_cursor: None,
        saved: None,
    };
    message_rows(std::slice::from_ref(m), &Names, chrono_tz::UTC, ctx).remove(0)
}

#[test]
fn message_row_a11y_label_reads_author_time_and_replies() {
    let mut m = msg(utc(2023, 11, 14, 10, 42), Some("U1"), "Shipping *today*.");
    let plain = row_of(&m);
    assert_eq!(
        plain.a11y_label,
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
        r.a11y_label,
        format!(
            "ann, {}, Shipping today. 2 reactions. 3 replies",
            r.time_label
        )
    );

    m.reply_count = 1;
    m.reactions.truncate(1);
    assert!(
        row_of(&m)
            .a11y_label
            .ends_with("Shipping today. 1 reaction. 1 reply")
    );

    // Long text is cut.
    m.text = "word ".repeat(200);
    let long = row_of(&m).a11y_label;
    assert!(long.contains('…') && long.chars().count() < 400, "{long}");
}
