use super::*;

#[test]
fn rows_group_same_author_within_five_minutes() {
    let base = utc(2026, 5, 4, 12, 0);
    let msgs = [
        msg(base, Some("U1"), "a"),
        msg(base + 120, Some("U1"), "b"),
        msg(base + 120 + 301, Some("U1"), "c"),
        msg(base + 120 + 302, Some("U2"), "d"),
        msg(base + 120 + 303, Some("U9"), "e"),
    ];
    let rows = message_rows(
        &msgs,
        &Names,
        chrono_tz::Europe::Brussels,
        RowContext::default(),
    );
    let headers: Vec<_> = rows.iter().map(|r| r.show_header).collect();
    assert_eq!(headers, [true, false, true, true, true]);
    assert_eq!(rows[0].author, "ann");
    assert_eq!(rows[4].author, "Unknown user");
    assert_eq!(rows[0].time_label, "14:00");
}

#[test]
fn rows_group_one_bot_under_one_name_and_picture() {
    let base = utc(2026, 5, 4, 12, 0);
    let bot = |at: i64, id: &str, name: &str, emoji: &str| {
        let mut m = msg(base + at, None, "x");
        m.bot_id = Some(id.into());
        m.author_name = Some(name.into());
        m.bot = Some(slack_store::BotRecord {
            emoji: Some(emoji.into()),
            ..Default::default()
        });
        m
    };
    let msgs = [
        bot(0, "B1", "CI", ":a:"),
        bot(60, "B1", "CI", ":a:"),
        bot(120, "B2", "CI", ":a:"),
        bot(180, "B2", "Deploy", ":a:"),
        bot(240, "B2", "Deploy", ":b:"),
        bot(240 + 301, "B2", "Deploy", ":b:"),
        msg(base + 600, Some("U1"), "a person"),
        bot(620, "B2", "Deploy", ":b:"),
    ];
    let rows = message_rows(&msgs, &Names, chrono_tz::Tz::UTC, RowContext::default());
    let headers: Vec<_> = rows.iter().map(|r| r.show_header).collect();
    assert_eq!(headers, [true, false, true, true, true, true, true, true]);
}

#[test]
fn rows_open_a_day_on_local_date_change() {
    // Brussels switches to summer time on 2026-03-29 at 01:00 UTC.
    let msgs = [
        msg(utc(2026, 3, 29, 0, 10), Some("U1"), "a"), // 01:10 CET, Mar 29
        msg(utc(2026, 3, 29, 0, 12), Some("U1"), "b"), // same day, grouped
        msg(utc(2026, 3, 29, 21, 30), Some("U1"), "c"), // 23:30 CEST, Mar 29
        msg(utc(2026, 3, 29, 22, 30), Some("U1"), "d"), // 00:30 CEST, Mar 30
    ];
    let rows = message_rows(
        &msgs,
        &Names,
        chrono_tz::Europe::Brussels,
        RowContext::default(),
    );
    let seps: Vec<_> = rows.iter().map(|r| r.day).collect();
    assert_eq!(
        seps,
        [
            chrono::NaiveDate::from_ymd_opt(2026, 3, 29),
            None,
            None,
            chrono::NaiveDate::from_ymd_opt(2026, 3, 30)
        ]
    );
    assert_eq!(rows[2].time_label, "23:30");
    assert_eq!(rows[3].time_label, "00:30");
    assert!(rows[3].show_header);
}

#[test]
fn message_neighbours_skip_non_messages() {
    // Day lines and the New divider ride on rows; a pending or failed row is no message to act on.
    let msgs = [
        msg(utc(2026, 3, 29, 10, 0), Some("U1"), "a"),
        msg(utc(2026, 3, 30, 10, 0), Some("U1"), "b"),
        msg(utc(2026, 3, 30, 10, 1), Some("U1"), "c"),
        msg(utc(2026, 3, 30, 10, 2), Some("U1"), "d"),
    ];
    let mut rows = rows_for(&msgs, Some(&msgs[0].ts));
    assert!(rows[1].day.is_some() && rows[1].new_divider);
    rows[2].send_state = SendState::Pending;
    rows[3].send_state = SendState::Failed;
    let ts: Vec<_> = rows.iter().map(|r| r.ts.clone()).collect();
    assert_eq!(message_neighbours(&rows, &ts[0]), (None, Some(&*ts[1])));
    assert_eq!(message_neighbours(&rows, &ts[1]), (Some(&*ts[0]), None));
    assert_eq!(message_neighbours(&rows, &ts[2]), (None, None));
    assert_eq!(message_neighbours(&rows, "nope"), (None, None));
    assert_eq!(newest_message(&rows), Some(&*ts[1]));
    assert_eq!(newest_message::<MessageRow>(&[]), None);
}

#[test]
fn new_divider_sits_before_first_unread_message() {
    let msgs = [
        msg(1000, Some("U1"), "a"),
        msg(1010, Some("U2"), "b"),
        msg(1020, Some("U1"), "c"),
        msg(1030, Some("U2"), "d"),
    ];
    // The cursor is the last message read.
    let rows = rows_for(&msgs, Some("1010.000100"));
    assert_eq!(dividers(&rows), [false, false, true, false]);
    // Between two messages: the next one gets it.
    assert_eq!(
        dividers(&rows_for(&msgs, Some("1015.000000"))),
        [false, false, true, false]
    );
    // Caught up, or no cursor known: no divider.
    assert_eq!(dividers(&rows_for(&msgs, Some("1030.000100"))), [false; 4]);
    assert_eq!(dividers(&rows_for(&msgs, None)), [false; 4]);
    // A shorter fraction is the same ts.
    assert_eq!(
        dividers(&rows_for(&msgs, Some("1020.0001"))),
        [false, false, false, true]
    );
}

#[test]
fn new_divider_skips_own_messages() {
    let msgs = [
        msg(1000, Some("U1"), "read"),
        msg(1010, Some("U0"), "mine"),
        msg(1020, Some("U0"), "mine too"),
        msg(1030, Some("U2"), "theirs"),
    ];
    let rows = rows_for(&msgs, Some("1000.000100"));
    assert_eq!(dividers(&rows), [false, false, false, true]);
    let own: Vec<_> = rows.iter().map(|r| r.is_own).collect();
    assert_eq!(own, [false, true, true, false]);
    // Only own messages after the cursor: nothing new.
    assert_eq!(
        dividers(&rows_for(&msgs[..3], Some("1000.000100"))),
        [false; 3]
    );
}

#[test]
fn own_rows_carry_the_text_for_the_edit_field() {
    let msgs = [
        msg(1000, Some("U0"), "a &amp; b &lt;<@U2>&gt;"),
        msg(1010, Some("U2"), "theirs"),
    ];
    let rows = rows_for(&msgs, None);
    assert_eq!(rows[0].edit_text.as_deref(), Some("a & b <<@U2>>"));
    assert_eq!(rows[1].edit_text, None);
}

#[test]
fn divider_at_top_when_cursor_older_than_loaded() {
    let msgs = [msg(2000, Some("U1"), "a"), msg(2010, Some("U2"), "b")];
    assert_eq!(dividers(&rows_for(&msgs, Some("1.000000"))), [true, false]);
}

#[test]
fn reaction_rows_mark_mine() {
    let mut m = msg(1000, Some("U1"), "hi");
    m.reactions = vec![
        ReactionRecord {
            name: "+1".into(),
            count: 3,
            users: vec!["U1".into(), "U0".into()],
        },
        ReactionRecord {
            name: "party_parrot".into(),
            count: 1,
            users: vec!["U2".into()],
        },
    ];
    let rows = rows_for(&[m], None);
    assert_eq!(
        rows[0].reactions,
        [
            ReactionRow {
                emoji: EmojiRef {
                    name: "+1".into(),
                    unicode: Some("👍".into()),
                    custom: None
                },
                count: 3,
                mine: true,
                who: "ann, you, and 1 other".into(),
                unnamed: false
            },
            ReactionRow {
                emoji: EmojiRef {
                    name: "party_parrot".into(),
                    unicode: None,
                    custom: None
                },
                count: 1,
                mine: false,
                who: "Bob B".into(),
                unnamed: false
            },
        ]
    );
    assert_eq!(rows[0].send_state, SendState::Sent);
    // Without a known self id nothing is mine.
    let ctx = RowContext::default();
    let rows = message_rows(&[msg(1, Some("U0"), "x")], &Names, chrono_tz::Tz::UTC, ctx);
    assert!(!rows[0].is_own);
}

#[test]
fn reaction_tips_name_who_reacted() {
    let tip = |count: u32, users: &[&str]| {
        let mut m = msg(1000, Some("U1"), "hi");
        m.reactions = vec![ReactionRecord {
            name: "eyes".into(),
            count,
            users: users.iter().map(|u| u.to_string()).collect(),
        }];
        let r = rows_for(&[m], None)[0].reactions[0].clone();
        (r.who, r.unnamed)
    };
    for (count, users, who, unnamed) in [
        (1, &["U0"][..], "You (click to remove)", false),
        (1, &["U1"], "ann", false),
        (2, &["U0", "U1"], "You and ann", false),
        (3, &["U1", "U2", "U0"], "ann, Bob B, and you", false),
        (9, &["U1", "U2"], "ann, Bob B, and 7 others", false),
        // Names not loaded yet.
        (1, &["U9"], "1 person", true),
        (2, &["U0", "U9"], "You and 1 other", true),
    ] {
        assert_eq!(tip(count, users), (who.to_string(), unnamed));
    }

    // 50 people have a name, and you always do.
    let mut many = vec!["U1"; 55];
    many.push("U0");
    let (who, _) = tip(56, &many);
    assert_eq!(who.matches("ann").count(), 50);
    assert!(who.ends_with("ann, you, and others"), "{who}");
}

#[test]
fn span_and_reaction_share_emoji_ref() {
    let mut m = msg(1000, Some("U1"), ":+1::skin-tone-3: :thumbsup:");
    m.reactions = ["+1::skin-tone-3", "thumbsup"]
        .iter()
        .map(|n| ReactionRecord {
            name: n.to_string(),
            count: 1,
            users: vec![],
        })
        .collect();
    let rows = rows_for(&[m], None);
    let spans: Vec<&EmojiRef> = rows[0]
        .spans
        .iter()
        .filter_map(|s| match s {
            Span::Emoji(e) => Some(e),
            _ => None,
        })
        .collect();
    let reactions: Vec<&EmojiRef> = rows[0].reactions.iter().map(|r| &r.emoji).collect();
    assert_eq!(spans, reactions);
    assert_eq!(spans[0].unicode.as_deref(), Some("👍🏼"));
    assert_eq!(emoji_ref("thumbsup"), *spans[1]);
}

#[test]
fn broadcast_rows_are_marked() {
    let mut m = msg(1000, Some("U1"), "also in channel");
    m.subtype = Some("thread_broadcast".into());
    let rows = rows_for(&[m, msg(1001, Some("U1"), "plain")], None);
    assert!(rows[0].broadcast && !rows[1].broadcast);
}
