use chrono::{TimeZone, Utc};
use slack_core::*;
use slack_store::{
    ConversationKind, ConversationRecord, FileRecord, MessageRecord, ReactionRecord, ThumbRecord,
};

struct Names;
impl NameLookup for Names {
    fn user(&self, id: &str) -> Option<String> {
        match id {
            "U1" => Some("ann".into()),
            "U2" => Some("Bob B".into()),
            _ => None,
        }
    }
    fn channel(&self, id: &str) -> Option<String> {
        (id == "C1").then(|| "general".into())
    }
    fn avatar(&self, id: &str) -> Option<String> {
        (id == "U2").then(|| "https://avatars.slack-edge.com/bob_72.png".into())
    }
}

fn t(s: &str) -> Span {
    Span::Text {
        text: s.into(),
        style: TextStyle::default(),
    }
}
fn styled(s: &str, bold: bool, italic: bool, strike: bool, code: bool) -> Span {
    Span::Text {
        text: s.into(),
        style: TextStyle {
            bold,
            italic,
            strike,
            code,
        },
    }
}
fn p(s: &str) -> Vec<Span> {
    parse_mrkdwn(s, &Names)
}

#[test]
fn mrkdwn_bold_italic_strike() {
    assert_eq!(
        p("a *b* _c_ ~d~ *_e_*"),
        vec![
            t("a "),
            styled("b", true, false, false, false),
            t(" "),
            styled("c", false, true, false, false),
            t(" "),
            styled("d", false, false, true, false),
            t(" "),
            styled("e", true, true, false, false),
        ]
    );
    assert_eq!(
        p("snake_case_name 2 * 3 * 4"),
        vec![t("snake_case_name 2 * 3 * 4")]
    );
    assert_eq!(p("*open"), vec![t("*open")]);
}

#[test]
fn mrkdwn_code_spans_and_blocks_are_not_formatted_inside() {
    assert_eq!(
        p("x `*a* _b_` y"),
        vec![
            t("x "),
            styled("*a* _b_", false, false, false, true),
            t(" y")
        ]
    );
    assert_eq!(
        p("```\n*a* <@U1>\n```after"),
        vec![Span::CodeBlock("*a* <@U1>\n".into()), t("after")]
    );
}

#[test]
fn mrkdwn_links_with_and_without_label() {
    assert_eq!(
        p("see <https://a.b/c?d=1&amp;e=2> and <https://x.y|the site>."),
        vec![
            t("see "),
            Span::Link {
                url: "https://a.b/c?d=1&e=2".into(),
                text: "https://a.b/c?d=1&e=2".into()
            },
            t(" and "),
            Span::Link {
                url: "https://x.y".into(),
                text: "the site".into()
            },
            t("."),
        ]
    );
}

#[test]
fn mrkdwn_mentions_resolve_names() {
    assert_eq!(
        p("<@U1> <@U9> <#C1|old> <#C2|label> <#C3> <!here> <!channel>"),
        vec![
            Span::UserMention {
                id: "U1".into(),
                name: "ann".into(),
                is_self: false
            },
            t(" "),
            Span::UserMention {
                id: "U9".into(),
                name: "U9".into(),
                is_self: false
            },
            t(" "),
            Span::ChannelMention {
                id: "C1".into(),
                name: "general".into()
            },
            t(" "),
            Span::ChannelMention {
                id: "C2".into(),
                name: "label".into()
            },
            t(" "),
            Span::ChannelMention {
                id: "C3".into(),
                name: "C3".into()
            },
            t(" "),
            Span::Broadcast {
                name: "here".into()
            },
            t(" "),
            Span::Broadcast {
                name: "channel".into()
            },
        ]
    );
}

#[test]
fn mrkdwn_unescapes_entities() {
    assert_eq!(p("a &lt;b&gt; &amp; &amp;lt;"), vec![t("a <b> & &lt;")]);
}

#[test]
fn mrkdwn_emoji_shortcodes_aliases_and_unknown() {
    let e = |n: &str, u: &str| {
        Span::Emoji(EmojiRef {
            name: n.into(),
            unicode: Some(u.into()),
            custom: None,
        })
    };
    assert_eq!(
        p(":smile: :+1: :thumbsup: :-1:"),
        vec![
            e("smile", "😄"),
            t(" "),
            e("+1", "👍"),
            t(" "),
            e("thumbsup", "👍"),
            t(" "),
            e("-1", "👎")
        ]
    );
    assert_eq!(p(":+1::skin-tone-3:"), vec![e("+1::skin-tone-3", "👍🏼")]);
    assert_eq!(p(":nope_zzz: 12:30:45"), vec![t(":nope_zzz: 12:30:45")]);
}

fn msg(ts: i64, user: Option<&str>, text: &str) -> MessageRecord {
    MessageRecord {
        channel: "C1".into(),
        ts: format!("{ts}.000100"),
        user: user.map(Into::into),
        text: text.into(),
        edited: false,
        reply_count: 0,
        subtype: None,
        author_name: None,
        thread_ts: None,
        latest_reply: None,
        reactions: vec![],
        files: vec![],
        attachments: Vec::new(),
        blocks: Vec::new(),
        pinned_to: Vec::new(),
        rich_text: Vec::new(),
    }
}
fn utc(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> i64 {
    Utc.with_ymd_and_hms(y, mo, d, h, mi, 0)
        .unwrap()
        .timestamp()
}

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

fn rows_for(msgs: &[MessageRecord], cursor: Option<&str>) -> Vec<MessageRow> {
    let ctx = RowContext {
        self_id: Some("U0"),
        read_cursor: cursor,
        saved: None,
    };
    message_rows(msgs, &Names, chrono_tz::Europe::Brussels, ctx)
}

fn dividers(rows: &[MessageRow]) -> Vec<bool> {
    rows.iter().map(|r| r.new_divider).collect()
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

fn conv(id: &str, name: &str, kind: ConversationKind, latest: Option<&str>) -> ConversationRecord {
    ConversationRecord {
        id: id.into(),
        name: name.into(),
        kind,
        is_private: false,
        unread: false,
        mentions: 0,
        latest_ts: latest.map(Into::into),
        dm_peer: None,
        mpim_members: vec![],
        last_read: None,
    }
}

#[test]
fn sidebar_orders_channels_alpha_and_dms_by_recency() {
    use ConversationKind::*;
    let mut mp = conv("G1", "mpdm-x", Mpim, Some("900.1"));
    mp.mpim_members = vec!["U1".into(), "U9".into()];
    let convs = [
        conv("C2", "beta", Channel, None),
        conv("C3", "Alpha", Channel, None),
        conv("D1", "", Im, Some("1000.5")),
        conv("D2", "", Im, None),
        conv("D3", "", Im, Some("9999.0")),
        mp,
    ];
    let s = sidebar(
        &convs,
        &SidebarLayout::default(),
        None,
        &Default::default(),
        &Names,
    );
    assert_eq!(s.len(), 2);
    assert_eq!(s[0].title, "Channels");
    let n: Vec<_> = s[0].rows.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(n, ["Alpha", "beta"]);
    assert_eq!(s[1].title, "Direct messages");
    let ids: Vec<_> = s[1].rows.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, ["D3", "D1", "G1", "D2"]);
    assert_eq!(s[1].rows[2].name, "ann, U9");
    assert_eq!(s[1].rows[2].kind, ChannelKind::Mpim);
    // Two others and you.
    assert_eq!(s[1].rows[2].member_count, 3);
    assert_eq!(s[1].rows[0].member_count, 0);
}

#[test]
fn rail_badge_counts_unread_and_mentions() {
    let row = |id: &str, unread: bool, mentions: u32, muted: bool| ChannelRow {
        id: id.into(),
        name: id.into(),
        kind: ChannelKind::Channel,
        unread,
        mentions,
        avatar: None,
        has_draft: false,
        member_count: 0,
        muted,
        presence: None,
        collapsed_hidden: false,
        starred: false,
        status: None,
    };
    let view = |rows: Vec<ChannelRow>| ViewState {
        sections: vec![
            SidebarSection {
                title: "Channels".into(),
                rows: rows[..1].to_vec(),
                id: "channels".into(),
                kind: SectionKind::Channels,
                collapsed: false,
                can_rename: false,
                can_delete: false,
            },
            SidebarSection {
                title: "Direct messages".into(),
                rows: rows[1..].to_vec(),
                id: "direct_messages".into(),
                kind: SectionKind::DirectMessages,
                collapsed: false,
                can_rename: false,
                can_delete: false,
            },
        ],
        ..ViewState::default()
    };
    let quiet = view(vec![row("C1", false, 0, false), row("D1", false, 0, false)]);
    assert_eq!(quiet.rail_badge(), RailBadge::default());
    // The core never draws a muted row unread (realtime test rail_badge_skips_muted_unread).
    let muted = view(vec![row("C1", false, 2, true), row("D1", false, 0, false)]);
    assert_eq!(
        muted.rail_badge(),
        RailBadge {
            unread: false,
            mentions: 2
        },
        "a muted unread leaves the dot off, its mentions count"
    );
    let both = view(vec![row("C1", false, 2, true), row("D1", true, 3, false)]);
    assert_eq!(
        both.rail_badge(),
        RailBadge {
            unread: true,
            mentions: 5
        }
    );
}

#[test]
fn dm_row_uses_display_name() {
    let mut d = conv("D1", "U2", ConversationKind::Im, None);
    d.dm_peer = Some("U2".into());
    d.unread = true;
    d.mentions = 2;
    let s = sidebar(
        &[d],
        &SidebarLayout::default(),
        None,
        &Default::default(),
        &Names,
    );
    assert_eq!(
        s[0].rows[0],
        ChannelRow {
            id: "D1".into(),
            name: "Bob B".into(),
            kind: ChannelKind::Im,
            unread: true,
            mentions: 2,
            avatar: Some(MediaKey("https://avatars.slack-edge.com/bob_72.png".into())),
            has_draft: false,
            member_count: 0,
            muted: false,
            presence: None,
            collapsed_hidden: false,
            starred: false,
            status: None,
        }
    );
}

#[test]
fn tz_from_env_then_localtime_then_utc() {
    use std::path::Path;
    let link = Path::new("/var/db/timezone/zoneinfo/Europe/Brussels");
    assert_eq!(
        tz_from(Some(":America/New_York"), Some(link)),
        chrono_tz::America::New_York
    );
    assert_eq!(tz_from(Some("Asia/Tokyo"), None), chrono_tz::Asia::Tokyo);
    assert_eq!(
        tz_from(Some("Not/AZone"), Some(link)),
        chrono_tz::Europe::Brussels
    );
    assert_eq!(tz_from(None, Some(link)), chrono_tz::Europe::Brussels);
    assert_eq!(
        tz_from(None, Some(Path::new("/etc/somewhere/else"))),
        chrono_tz::Tz::UTC
    );
    assert_eq!(tz_from(None, None), chrono_tz::Tz::UTC);
}

#[test]
fn encode_outgoing_escapes_and_trims() {
    let e = |s: &str| encode_outgoing(s);
    assert_eq!(e("  hi\n"), Some("hi".into()));
    assert_eq!(
        e("a < b && c > d"),
        Some("a &lt; b &amp;&amp; c &gt; d".into())
    );
    assert_eq!(
        e("&amp;"),
        Some("&amp;amp;".into()),
        "typed text is literal"
    );
    assert_eq!(
        e("<@U12AB> <#C1|general> <!here> <https://x.example/?a=1&b=2|docs>"),
        Some("<@U12AB> <#C1|general> <!here> <https://x.example/?a=1&b=2|docs>".into())
    );
    assert_eq!(e("<b>bold</b>"), Some("&lt;b&gt;bold&lt;/b&gt;".into()));
    assert_eq!(
        e("<@ada> <# x> <!>"),
        Some("&lt;@ada&gt; &lt;# x&gt; &lt;!&gt;".into())
    );
    assert_eq!(e("<@U1\n>"), Some("&lt;@U1\n&gt;".into()));
    assert_eq!(e("ünïcode <3"), Some("ünïcode &lt;3".into()));
    assert_eq!(e(" \n\t "), None);
    assert_eq!(e(""), None);
}

#[test]
fn edit_roundtrip_keeps_mentions_links_and_entities() {
    let raw = "<@U1> said x &lt; y &amp;&amp; <https://a.example/?q=1&amp;r=2|the link> &gt; ok &amp;amp; <!channel>";
    let edit = edit_text(raw);
    assert_eq!(
        edit,
        "<@U1> said x < y && <https://a.example/?q=1&amp;r=2|the link> > ok &amp; <!channel>"
    );
    assert_eq!(encode_outgoing(&edit).as_deref(), Some(raw));
    // A typed mention token is sent as a mention.
    assert_eq!(encode_outgoing("hi <@U2>").as_deref(), Some("hi <@U2>"));
}

#[test]
fn search_emoji_matches_shortcode_substring() {
    let names = |q: &str, n: usize| -> Vec<String> {
        search_emoji(q, n, &CustomEmoji::default())
            .into_iter()
            .map(|e| e.name)
            .collect()
    };
    let tada = search_emoji("tada", 5, &CustomEmoji::default());
    assert_eq!(tada[0].name, "tada");
    assert_eq!(tada[0].unicode.as_deref(), Some("🎉"));

    let smile = names("smile", 50);
    assert!(smile.iter().any(|n| n == "smile"));
    // Prefix matches first, each group alphabetical.
    let prefix = smile.iter().take_while(|n| n.starts_with("smile")).count();
    assert!(prefix >= 1 && prefix < smile.len(), "{smile:?}");
    assert!(
        smile[prefix..]
            .iter()
            .all(|n| n.contains("smile") && !n.starts_with("smile"))
    );
    let mut sorted = smile[..prefix].to_vec();
    sorted.sort();
    assert_eq!(smile[..prefix], sorted[..]);
    let mut sorted = smile[prefix..].to_vec();
    sorted.sort();
    assert_eq!(smile[prefix..], sorted[..]);

    assert_eq!(names(":TADA:", 1), ["tada"], "case and colons ignored");
    assert_eq!(names("smile", 3).len(), 3);
    assert!(names("zzzz_no_such", 10).is_empty());
    let first = names("", 10);
    assert_eq!(first.len(), 10);
    assert_eq!(first, names("  ", 10), "stable order");
    let mut unique = first.clone();
    unique.dedup();
    assert_eq!(unique.len(), 10);
}

#[test]
fn rows_carry_their_thread_root() {
    let parent = MessageRecord {
        thread_ts: Some("1000.000100".into()),
        reply_count: 1,
        ..msg(1000, Some("U1"), "parent")
    };
    let broadcast = MessageRecord {
        thread_ts: Some("1000.000100".into()),
        subtype: Some("thread_broadcast".into()),
        ..msg(1010, Some("U2"), "also here")
    };
    let plain = msg(1020, Some("U2"), "plain");
    let rows = rows_for(&[parent, broadcast, plain], None);
    let roots: Vec<_> = rows.iter().map(|r| r.thread_ts.as_deref()).collect();
    assert_eq!(roots, [Some("1000.000100"), Some("1000.000100"), None]);
}

#[test]
fn edit_changed_compares_what_would_be_sent() {
    let raw = "a &lt; b &amp; <@U1>";
    assert!(!edit_changed(raw, &edit_text(raw)));
    assert!(!edit_changed(raw, "  a < b & <@U1>\n"));
    assert!(edit_changed(raw, "a < b & <@U2>"));
    assert!(edit_changed(raw, "a &lt; b & <@U1>"));
    assert!(edit_changed(raw, "  "));
}

#[test]
fn row_has_avatar_key() {
    let rows = rows_for(
        &[
            msg(1000, Some("U2"), "known"),
            msg(1010, Some("U1"), "no avatar"),
            msg(1020, None, "bot"),
        ],
        None,
    );
    let keys: Vec<_> = rows.iter().map(|r| r.avatar.clone()).collect();
    assert_eq!(
        keys,
        [
            Some(MediaKey("https://avatars.slack-edge.com/bob_72.png".into())),
            None,
            None
        ]
    );
}

/// An image file of `w` x `h` px with Slack's thumbnails up to `largest` px.
fn image(id: &str, w: u32, h: u32, largest: u32) -> FileRecord {
    let thumbs = [360, 480, 720]
        .into_iter()
        .filter(|&s| s <= largest)
        .map(|s| {
            // A thumbnail fits an `s` square and is never larger than the image.
            let scale = (s as f64 / w.max(h) as f64).min(1.0);
            ThumbRecord {
                size: s,
                url: format!("https://files.slack.com/{id}_{s}.png"),
                w: Some((w as f64 * scale).round() as u32),
                h: Some((h as f64 * scale).round() as u32),
            }
        })
        .collect();
    FileRecord {
        id: id.into(),
        name: Some(format!("{id}.png")),
        title: Some(format!("{id}.png")),
        mimetype: Some("image/png".into()),
        filetype: Some("png".into()),
        size: Some(345_678),
        url_private: Some(format!("https://files.slack.com/{id}.png")),
        url_private_download: Some(format!("https://files.slack.com/download/{id}.png")),
        thumbs,
        original_w: Some(w),
        original_h: Some(h),
    }
}

fn file_rows(files: Vec<FileRecord>) -> Vec<FileRow> {
    let m = MessageRecord {
        files,
        ..msg(1000, Some("U1"), "")
    };
    rows_for(&[m], None).remove(0).files
}

fn preview(f: &FileRow) -> (String, u32, u32) {
    let p = f.preview.as_ref().expect("a preview");
    (p.key.0.clone(), p.display_w, p.display_h)
}

#[test]
fn image_file_preview_box_fits_288_design_units() {
    let rows = file_rows(vec![
        image("land", 1440, 1080, 720),
        image("tall", 1080, 1440, 720),
        image("wide", 1920, 400, 720),
        // 2x the box is 576 x 384: no thumbnail covers it, the largest is used.
        image("mid", 600, 400, 480),
    ]);
    let got: Vec<_> = rows.iter().map(preview).collect();
    assert_eq!(
        got,
        [
            ("https://files.slack.com/land_720.png".into(), 288, 216),
            ("https://files.slack.com/tall_720.png".into(), 216, 288),
            // 2x is 576 x 120: the 720 thumbnail (720 x 150) covers it.
            ("https://files.slack.com/wide_720.png".into(), 288, 60),
            ("https://files.slack.com/mid_480.png".into(), 288, 192),
        ]
    );
    assert_eq!(rows[0].id, "land");
    assert_eq!(rows[0].name, "land.png");
    assert_eq!(rows[0].kind_label, "PNG");
    assert_eq!(rows[0].size_label, "338 KB");
    assert_eq!(rows[0].info, "338 KB \u{b7} PNG");
}

#[test]
fn file_info_joins_what_is_known() {
    let file = |size: Option<u64>, filetype: Option<&str>| FileRecord {
        id: "F".into(),
        size,
        filetype: filetype.map(Into::into),
        ..FileRecord::default()
    };
    let rows = file_rows(vec![
        file(Some(1_258_291), Some("pdf")),
        file(None, Some("zip")),
        file(Some(2048), None),
        file(None, None),
    ]);
    let info: Vec<_> = rows.iter().map(|r| r.info.as_str()).collect();
    assert_eq!(
        info,
        ["1.2 MB \u{b7} PDF", "Zip", "2 KB \u{b7} File", "File"]
    );
}

#[test]
fn preview_never_upscales() {
    let rows = file_rows(vec![
        image("small", 200, 100, 360),
        // Thumbnails are never larger than the image: none covers 2x, the largest is used.
        image("half", 150, 150, 720),
    ]);
    let got: Vec<_> = rows.iter().map(preview).collect();
    assert_eq!(
        got,
        [
            ("https://files.slack.com/small_360.png".into(), 200, 100),
            ("https://files.slack.com/half_720.png".into(), 150, 150),
        ]
    );
}

#[test]
fn non_image_file_has_no_preview() {
    let pdf = FileRecord {
        id: "F1".into(),
        name: Some("report.pdf".into()),
        title: Some("Q3 report".into()),
        mimetype: Some("application/pdf".into()),
        filetype: Some("pdf".into()),
        size: Some(1_258_291),
        ..FileRecord::default()
    };
    let zip = FileRecord {
        id: "F2".into(),
        name: Some("assets.zip".into()),
        mimetype: Some("application/zip".into()),
        filetype: Some("zip".into()),
        ..FileRecord::default()
    };
    // An image without any size known cannot reserve its box: a card.
    let no_size = FileRecord {
        original_w: None,
        original_h: None,
        thumbs: vec![],
        ..image("u", 1, 1, 0)
    };
    let rows = file_rows(vec![pdf, zip, no_size]);
    assert!(rows.iter().all(|r| r.preview.is_none()));
    assert_eq!(rows[0].name, "Q3 report");
    assert_eq!(rows[0].kind_label, "PDF");
    assert_eq!(rows[0].size_label, "1.2 MB");
    assert_eq!(rows[1].name, "assets.zip");
    assert_eq!(rows[1].kind_label, "Zip");
    assert_eq!(rows[1].size_label, "");
    assert_eq!(rows[2].kind_label, "PNG");
}

#[test]
fn kind_label_from_filetype_then_mimetype() {
    let kind = |filetype: Option<&str>, mime: Option<&str>| {
        file_rows(vec![FileRecord {
            id: "F".into(),
            filetype: filetype.map(Into::into),
            mimetype: mime.map(Into::into),
            ..FileRecord::default()
        }])
        .remove(0)
        .kind_label
    };
    assert_eq!(kind(Some("docx"), None), "Word Document");
    assert_eq!(kind(Some("jpg"), Some("image/jpeg")), "JPEG");
    assert_eq!(kind(Some("weird"), Some("video/x-thing")), "Video");
    assert_eq!(kind(None, Some("audio/mpeg")), "Audio");
    assert_eq!(
        kind(Some("binary"), Some("application/octet-stream")),
        "File"
    );
    assert_eq!(kind(None, None), "File");
}

#[test]
fn size_label_formats() {
    assert_eq!(size_label(0), "0 B");
    assert_eq!(size_label(999), "999 B");
    assert_eq!(size_label(1_024), "1 KB");
    assert_eq!(size_label(348_160), "340 KB");
    assert_eq!(size_label(1_048_575), "1 MB");
    assert_eq!(size_label(1_258_291), "1.2 MB");
    assert_eq!(size_label(10_485_760), "10 MB");
    assert_eq!(size_label(15_938_355), "15 MB");
    assert_eq!(size_label(2_254_857_830), "2.1 GB");
}

struct Custom(CustomEmoji);
impl NameLookup for Custom {
    fn user(&self, _: &str) -> Option<String> {
        None
    }
    fn channel(&self, _: &str) -> Option<String> {
        None
    }
    fn custom_emoji(&self, name: &str) -> Option<CustomTarget> {
        self.0.resolve(name)
    }
}

fn custom(pairs: &[(&str, &str)]) -> CustomEmoji {
    CustomEmoji::from_pairs(pairs.iter().map(|(a, b)| (a.to_string(), b.to_string())))
}

fn emoji_of(names: &Custom, text: &str) -> Option<EmojiRef> {
    parse_mrkdwn(text, names).into_iter().find_map(|s| match s {
        Span::Emoji(e) => Some(e),
        _ => None,
    })
}

#[test]
fn custom_emoji_alias_chain_resolves() {
    let names = Custom(custom(&[
        ("a", "alias:b"),
        ("b", "alias:c"),
        ("c", "https://emoji.slack-edge.com/T/c/1.png"),
    ]));
    let e = emoji_of(&names, "hi :a:").unwrap();
    assert_eq!(e.name, "a");
    assert_eq!(e.unicode, None);
    assert_eq!(
        e.custom,
        Some(MediaKey("https://emoji.slack-edge.com/T/c/1.png".into()))
    );
    // Six hops are one too many.
    let long = Custom(custom(&[
        ("h0", "alias:h1"),
        ("h1", "alias:h2"),
        ("h2", "alias:h3"),
        ("h3", "alias:h4"),
        ("h4", "alias:h5"),
        ("h5", "alias:h6"),
        ("h6", "https://emoji.slack-edge.com/T/h/1.png"),
    ]));
    assert!(emoji_of(&long, ":h0:").is_none());
    assert!(emoji_of(&long, ":h1:").is_some());
}

#[test]
fn custom_alias_to_standard_gives_unicode() {
    let names = Custom(custom(&[
        ("like", "alias:thumbsup"),
        ("nope", "alias:no_such"),
    ]));
    let e = emoji_of(&names, ":like:").unwrap();
    assert_eq!(e.unicode.as_deref(), Some("👍"));
    assert_eq!(e.custom, None);
    assert!(emoji_of(&names, ":nope:").is_none());
}

#[test]
fn alias_cycle_stops() {
    let c = custom(&[("a", "alias:b"), ("b", "alias:a"), ("s", "alias:s")]);
    assert_eq!(c.resolve("a"), None);
    assert_eq!(c.resolve("s"), None);
}

#[test]
fn search_emoji_includes_custom() {
    let c = custom(&[
        ("demo-dance", "https://emoji.slack-edge.com/T/d/1.gif"),
        ("vibing", "alias:demo-dance"),
        ("xbroken", "alias:alias-cycle"),
    ]);
    let found = search_emoji("demo", 10, &c);
    assert_eq!(found[0].name, "demo-dance");
    assert!(found[0].custom.is_some());
    assert!(search_emoji("vib", 10, &c)[0].custom.is_some());
    assert!(search_emoji("xbroken", 10, &c).is_empty());
    // Standard first; a third of the limit is kept for custom.
    let all = search_emoji("", 3, &c);
    assert_eq!(all.len(), 3);
    assert!(all[0].custom.is_none() && all[1].custom.is_none() && all[2].custom.is_some());
}

#[test]
fn search_ranks_exact_standard_over_custom_contains() {
    let c = custom(&[("partysmile", "https://emoji.slack-edge.com/T/p/1.png")]);
    let found = search_emoji("smile", 5, &c);
    assert_eq!(found[0].name, "smile");
    assert!(found[0].custom.is_none());
    // Custom wins a tie within a tier.
    let c = custom(&[("smile", "https://emoji.slack-edge.com/T/s/1.png")]);
    assert!(search_emoji("smile", 5, &c)[0].custom.is_some());
}

#[test]
fn search_keeps_standard_with_many_custom() {
    let c = CustomEmoji::from_pairs((0..300).map(|i| {
        (
            format!("zzcat{i}"),
            "https://emoji.slack-edge.com/T/c/1.png".to_string(),
        )
    }));
    let found = search_emoji("cat", 20, &c);
    assert_eq!(found[0].name, "cat");
    assert!(found.iter().filter(|e| e.custom.is_none()).count() > 1);
    let empty = search_emoji("", 30, &c);
    assert_eq!(empty.len(), 30);
    assert_eq!(empty.iter().filter(|e| e.custom.is_some()).count(), 10);
    assert!(empty[0].custom.is_none());
}

#[test]
fn emoji_groups_include_custom_first() {
    let custom = CustomEmoji::from_pairs([
        ("zz-party".into(), "https://e/zz.gif".into()),
        ("aa-wave".into(), "https://e/aa.png".into()),
        ("grin-alias".into(), "alias:grin".into()),
    ]);
    let groups = emoji_groups(&custom);
    assert_eq!(groups[0].name, "Custom");
    let names: Vec<&str> = groups[0].emoji.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["aa-wave", "grin-alias", "zz-party"]);
    assert!(groups[0].emoji[0].custom.is_some());
    assert!(
        groups[0].emoji[1].unicode.is_some(),
        "an alias shows its target"
    );
    assert_eq!(groups[1].name, "Smileys & Emotion");
    assert!(groups[1].emoji.iter().any(|e| e.name == "smile"));
    assert!(
        groups
            .iter()
            .any(|g| g.name == "Flags" && !g.emoji.is_empty())
    );
    // No custom emoji, no Custom section.
    assert_eq!(
        emoji_groups(&CustomEmoji::default())[0].name,
        "Smileys & Emotion"
    );
}

struct Me;
impl NameLookup for Me {
    fn user(&self, _: &str) -> Option<String> {
        None
    }
    fn channel(&self, _: &str) -> Option<String> {
        None
    }
    fn me(&self) -> Option<&str> {
        Some("U1")
    }
}

#[test]
fn mention_of_other_user_is_not_self() {
    let spans = parse_mrkdwn("<@U1> <@U2> <!here>", &Me);
    let selfs: Vec<_> = spans
        .iter()
        .filter_map(|s| match s {
            Span::UserMention { id, is_self, .. } => Some((id.as_str(), *is_self)),
            _ => None,
        })
        .collect();
    assert_eq!(selfs, vec![("U1", true), ("U2", false)]);
}

#[test]
fn broadcast_mentions_styled_as_self() {
    let spans = parse_mrkdwn("<!here> <!channel|channel> <!everyone>", &Me);
    let names: Vec<_> = spans
        .iter()
        .filter_map(|s| match s {
            Span::Broadcast { name } => Some(name.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(names, vec!["here", "channel", "everyone"]);
}

#[test]
fn mrkdwn_unmatched_markers_linear() {
    fn time(chars: usize) -> std::time::Duration {
        // Every marker opens (a word follows) and none closes (a space precedes).
        let text = "*a _a ~a ".repeat(chars / 9);
        let start = std::time::Instant::now();
        let spans = parse_mrkdwn(&text, &Names);
        let took = start.elapsed();
        assert!(!spans.is_empty());
        took
    }
    // Warm up, then compare 100k against 25k: linear is about 4x, quadratic 16x.
    time(25_000);
    let small = time(25_000).max(std::time::Duration::from_micros(50));
    let big = time(100_000);
    assert!(big <= small * 8, "{big:?} vs {small:?}");
}

#[test]
fn mrkdwn_unmatched_backtick_and_angle_linear() {
    fn time(unit: &str, chars: usize) -> std::time::Duration {
        let text = unit.repeat(chars / unit.len());
        let start = std::time::Instant::now();
        let spans = parse_mrkdwn(&text, &Names);
        let took = start.elapsed();
        assert!(!spans.is_empty());
        took
    }
    // `<` never closes; fences and ticks pair up or stay adjacent, all must stay linear.
    for unit in ["``` a ", "< a ", "`` "] {
        // Best of five: a loaded runner only ever slows a run down, never speeds it up.
        let best = |chars| (0..5).map(|_| time(unit, chars)).min().unwrap();
        let small = best(25_000).max(std::time::Duration::from_micros(50));
        let big = best(100_000);
        assert!(big <= small * 8, "{unit:?}: {big:?} vs {small:?}");
    }
}
