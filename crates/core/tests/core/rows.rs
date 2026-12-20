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
    assert_eq!(rows[4].author, "U9");
    assert_eq!(rows[0].time_label, "14:00");
}

#[test]
fn rows_insert_day_separator_on_local_date_change() {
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
    let seps: Vec<_> = rows.iter().map(|r| r.day_separator.as_deref()).collect();
    assert_eq!(
        seps,
        [
            Some("Sunday, March 29, 2026"),
            None,
            None,
            Some("Monday, March 30, 2026")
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
    assert!(rows[1].day_separator.is_some() && rows[1].new_divider);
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
                mine: true
            },
            ReactionRow {
                emoji: EmojiRef {
                    name: "party_parrot".into(),
                    unicode: None,
                    custom: None
                },
                count: 1,
                mine: false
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
