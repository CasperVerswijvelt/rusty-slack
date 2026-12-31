use crate::custom_emoji::CustomEmoji;
use crate::model::{Model, Names, Removed, Thread, insert_sorted, local_rows};
use crate::mrkdwn::Span;
use crate::sync::toggle;
use crate::view::RowContext;
use crate::view_rows::rows_with_local;
use slack_store::{ConversationKind, ConversationRecord, MessageRecord, UserRecord};

mod one_user;
mod previews;
mod runs;
mod views;

const CH: &str = "C1";
const ME: &str = "U0";
const USERS: [&str; 3] = [ME, "U1", "U2"];
const TEXTS: [&str; 6] = [
    "hello",
    "*bold* <@U1>",
    "see <#C2>",
    ":smile: ok",
    "<@U0> ping",
    "`code` and _it_",
];
/// Seconds between messages: grouped, ungrouped, another day.
const GAPS: [i64; 6] = [1, 30, 200, 400, 3_600, 90_000];

/// xorshift64: deterministic per seed.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn pick<'a>(&mut self, of: &[&'a str]) -> &'a str {
        of[self.below(of.len())]
    }
}

fn conv(id: &str, name: &str) -> ConversationRecord {
    ConversationRecord {
        id: id.into(),
        name: name.into(),
        kind: ConversationKind::Channel,
        is_private: false,
        unread: false,
        mentions: 0,
        latest_ts: None,
        dm_peer: None,
        mpim_members: Vec::new(),
        last_read: None,
    }
}

fn user(id: &str, display: &str) -> UserRecord {
    UserRecord {
        id: id.into(),
        name: id.to_lowercase(),
        real_name: String::new(),
        display_name: display.into(),
        avatar_url: None,
        is_bot: false,
        deleted: false,
        ..Default::default()
    }
}

fn rec(secs: i64, user: &str, text: &str) -> MessageRecord {
    MessageRecord {
        root: None,
        channel: CH.into(),
        ts: format!("{secs}.000100"),
        user: Some(user.into()),
        text: text.into(),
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
        reactions: Vec::new(),
        files: vec![],
        files_deleted: false,
        attachments: Vec::new(),
        blocks: Vec::new(),
        pinned_to: Vec::new(),
        rich_text: Vec::new(),
    }
}

fn secs(ts: &str) -> i64 {
    ts.split('.').next().unwrap().parse().unwrap()
}

/// Newest second among loaded and local messages.
fn newest(m: &Model) -> i64 {
    let loaded = m.open.messages.iter().map(|r| secs(&r.ts));
    let local = m.local.iter().map(|l| secs(&l.rec.ts));
    loaded.chain(local).max().unwrap_or(1_700_000_000)
}

fn random_rec(rng: &mut Rng, secs: i64) -> MessageRecord {
    rec(secs, rng.pick(&USERS), rng.pick(&TEXTS))
}

fn random_ts(rng: &mut Rng, m: &Model) -> Option<String> {
    (!m.open.messages.is_empty())
        .then(|| m.open.messages[rng.below(m.open.messages.len())].ts.clone())
}

/// One random change of the kinds the model sees.
fn step(rng: &mut Rng, m: &mut Model, removed: &mut Vec<Removed>) {
    match rng.below(16) {
        0 | 1 => {
            let at = newest(m) + GAPS[rng.below(GAPS.len())];
            let r = random_rec(rng, at);
            insert_sorted(&mut m.open.messages, r);
        }
        2 => {
            if let Some(ts) = random_ts(rng, m) {
                let text = rng.pick(&TEXTS);
                m.update(CH, &ts, |r| {
                    r.text = format!("{text} (edited)");
                    r.edited = true;
                });
            }
        }
        3 => {
            if let Some(ts) = random_ts(rng, m)
                && let Some(r) = m.remove(CH, &ts)
            {
                removed.push(r);
            }
        }
        4 => {
            if let Some(r) = removed.pop() {
                m.restore(r);
            }
        }
        5 => {
            if let Some(ts) = random_ts(rng, m) {
                let who = rng.pick(&USERS);
                let name = rng.pick(&["+1", "smile", "tada"]);
                let add = rng.below(2) == 0;
                m.update(CH, &ts, |r| toggle(&mut r.reactions, name, who, add));
            }
        }
        6 => {
            let Some(first) = m.open.messages.first().map(|r| r.ts.clone()) else {
                return;
            };
            let mut at = secs(&first);
            let mut page = Vec::new();
            for _ in 0..1 + rng.below(5) {
                at -= GAPS[rng.below(GAPS.len())];
                page.push(random_rec(rng, at));
            }
            page.reverse();
            m.prepend(&first, page);
        }
        7 => {
            let at = newest(m) + GAPS[rng.below(3)];
            m.add_local(
                CH.into(),
                None,
                rng.pick(&TEXTS).into(),
                false,
                format!("{at}.000100"),
                Some(0),
                None,
            );
        }
        8 => {
            if let Some(l) = m.local.iter_mut().find(|l| l.echo.is_none()) {
                l.failed = !l.failed;
            }
        }
        9 => {
            let Some((id, text)) = m.local.first().map(|l| (l.id, l.rec.text.clone())) else {
                return;
            };
            let at = newest(m) + 1;
            m.posted(id, rec(at, ME, &text));
        }
        10 => {
            // The own echo before Slack answered (D33).
            let Some(text) = m.local.first().map(|l| l.rec.text.clone()) else {
                return;
            };
            let r = rec(newest(m) + 1, ME, &text);
            m.echoed(&r, None);
            insert_sorted(&mut m.open.messages, r);
        }
        11 => {
            m.open.divider_cursor = match rng.below(3) {
                0 => None,
                1 => Some("1600000000.000000".into()),
                _ => random_ts(rng, m),
            };
        }
        12 => {
            // A refetched latest page that reaches the shown rows, one message changed.
            let n = m.open.messages.len();
            if n < 2 {
                return;
            }
            let k = 1 + rng.below(n.min(6));
            let mut page = m.open.messages[n - k..].to_vec();
            page[0].text = rng.pick(&TEXTS).into();
            if rng.below(2) == 0 {
                page.pop();
            }
            m.merge_latest(page, true, false, Vec::new());
        }
        13 => {
            let id = rng.pick(&USERS);
            let name = format!("{id} {}", rng.below(3));
            m.users.insert(id.into(), user(id, &name));
        }
        14 => {
            let name = rng.pick(&["news", "updates"]);
            m.convs[1].name = name.into();
        }
        _ => {
            // Open a thread on a message, or reply in the open one.
            let open = m.open.thread.as_ref().map(|t| t.root_ts.clone());
            match (open, random_ts(rng, m)) {
                (None, Some(root)) => {
                    let parent = m.find(CH, &root).cloned().unwrap();
                    m.open.thread = Some(Thread {
                        channel: CH.into(),
                        root_ts: root,
                        messages: vec![parent].into(),
                        complete: true,
                        counted: Default::default(),
                    });
                }
                (Some(root), _) => {
                    let at = newest(m) + GAPS[rng.below(3)];
                    let mut r = random_rec(rng, at);
                    r.thread_ts = Some(root.clone());
                    if let Some(t) = m.open.thread.as_mut() {
                        insert_sorted(&mut t.messages, r.clone());
                    }
                    m.reply_added(CH, &root, &r.ts, r.user.as_deref());
                }
                _ => {}
            }
        }
    }
}

#[test]
fn incremental_rows_match_full_rebuild() {
    for seed in 1..=5u64 {
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15 ^ seed);
        let mut m = Model {
            self_id: Some(ME.into()),
            convs: vec![conv(CH, "general"), conv("C2", "news")],
            ..Model::default()
        };
        for id in USERS {
            m.users.insert(id.into(), user(id, &format!("{id} name")));
        }
        let mut at = 1_700_000_000;
        let first: Vec<_> = (0..30)
            .map(|_| {
                at += GAPS[rng.below(GAPS.len())];
                random_rec(&mut rng, at)
            })
            .collect();
        m.open(CH.into(), first, false);
        m.open.divider_cursor = Some(m.open.messages[10].ts.clone());
        let mut removed = Vec::new();
        for i in 0..300 {
            step(&mut rng, &mut m, &mut removed);
            let tz = if i % 50 == 49 {
                chrono_tz::America::New_York
            } else {
                chrono_tz::Europe::Brussels
            };
            let v = m.view(tz);
            let names = Names::new(
                &m.users,
                &m.convs,
                &m.groups,
                &m.emoji,
                m.self_id.as_deref(),
                Default::default(),
            );
            let ctx = RowContext {
                self_id: m.self_id.as_deref(),
                read_cursor: m.open.divider_cursor.as_deref(),
                saved: Some(m.views.saved.open()),
                uses: None,
                texts: None,
                hidden_files: None,
            };
            let full = rows_with_local(
                &m.open.messages,
                &local_rows(&m.local, CH, None),
                &names,
                tz,
                ctx,
            );
            let got: Vec<_> = v.messages.iter().map(|r| (**r).clone()).collect();
            assert_eq!(got, full, "seed {seed}, step {i}");
            if let Some(t) = &m.open.thread {
                let ctx = RowContext {
                    read_cursor: None,
                    ..ctx
                };
                let local = local_rows(&m.local, CH, Some(&t.root_ts));
                let full = rows_with_local(&t.messages, &local, &names, tz, ctx);
                let got: Vec<_> = v
                    .open
                    .thread
                    .unwrap()
                    .rows
                    .iter()
                    .map(|r| (**r).clone())
                    .collect();
                assert_eq!(got, full, "thread, seed {seed}, step {i}");
            }
        }
    }
}

#[test]
fn unchanged_rows_are_shared_between_views() {
    let mut m = Model {
        self_id: Some(ME.into()),
        convs: vec![conv(CH, "general")],
        ..Model::default()
    };
    let msgs = (0..5)
        .map(|i| rec(1_700_000_000 + i * 1000, "U1", "hi"))
        .collect();
    m.open(CH.into(), msgs, false);
    let tz = chrono_tz::UTC;
    let before = m.view(tz).open.messages;
    insert_sorted(&mut m.open.messages, rec(1_700_010_000, "U1", "new"));
    let after = m.view(tz).open.messages;
    assert_eq!(after.len(), 6);
    for i in 0..5 {
        assert!(
            std::sync::Arc::ptr_eq(&before[i], &after[i]),
            "row {i} rebuilt"
        );
    }
}

#[test]
fn rows_rebuild_when_emoji_list_arrives() {
    let mut m = Model {
        self_id: Some(ME.into()),
        convs: vec![conv(CH, "general")],
        ..Model::default()
    };
    m.open(
        CH.into(),
        vec![rec(1_700_000_000, "U1", "go :demo-dance:")],
        false,
    );
    let tz = chrono_tz::Europe::Brussels;
    let custom = |m: &mut Model| {
        let v = m.view(tz);
        v.messages[0]
            .spans
            .iter()
            .any(|s| matches!(s, Span::Emoji(e) if e.custom.is_some()))
    };
    assert!(!custom(&mut m), "unknown emoji stays text");
    // The same list again changes nothing.
    m.set_emoji(CustomEmoji::default());
    assert_eq!(m.emoji_gen, 0);
    m.set_emoji(CustomEmoji::from_pairs([(
        "demo-dance".to_string(),
        "https://emoji.slack-edge.com/T/demo-dance/x.gif".to_string(),
    )]));
    assert!(custom(&mut m), "the row was built again with the list");
}

#[test]
fn custom_reaction_row_carries_the_image() {
    let mut m = Model {
        self_id: Some(ME.into()),
        convs: vec![conv(CH, "general")],
        ..Model::default()
    };
    m.set_emoji(CustomEmoji::from_pairs([
        ("a".to_string(), "alias:b".to_string()),
        (
            "b".to_string(),
            "https://emoji.slack-edge.com/T/b/1.png".to_string(),
        ),
    ]));
    let mut r = rec(1_700_000_000, "U1", "hi");
    r.reactions = vec![
        slack_store::ReactionRecord {
            name: "a".into(),
            count: 1,
            users: vec![],
        },
        slack_store::ReactionRecord {
            name: "thumbsup".into(),
            count: 1,
            users: vec![],
        },
    ];
    m.open(CH.into(), vec![r], false);
    let v = m.view(chrono_tz::Europe::Brussels);
    let reactions = &v.messages[0].reactions;
    assert_eq!(
        reactions[0].emoji.custom,
        Some(crate::media::MediaKey(
            "https://emoji.slack-edge.com/T/b/1.png".into()
        ))
    );
    assert!(reactions[1].emoji.custom.is_none() && reactions[1].emoji.unicode.is_some());
}

/// A message whose attachments or blocks change (an unfurl arrives, one is hidden) is built
/// again in the channel pane, and in Later (its entry compares the whole record); the rows of
/// the other messages stay shared.
#[test]
fn row_key_changes_when_attachments_change() {
    let mut m = Model {
        self_id: Some(ME.into()),
        convs: vec![conv(CH, "general")],
        ..Model::default()
    };
    let msgs = (0..3)
        .map(|i| rec(1_700_000_000 + i * 1000, "U1", "see https://example.com"))
        .collect();
    m.open(CH.into(), msgs, false);
    let tz = chrono_tz::UTC;
    let before = m.view(tz).open.messages;
    assert!(before[1].attachments.is_empty());
    let ts = before[1].ts.clone();
    let attach = |r: &mut MessageRecord| {
        r.attachments = vec![slack_store::AttachmentRecord {
            id: Some(1),
            title: Some("Example".into()),
            from_url: Some("https://example.com".into()),
            ..slack_store::AttachmentRecord::default()
        }];
        r.blocks = vec![slack_store::BlockRecord::Divider];
    };
    assert!(m.update(CH, &ts, attach));
    let after = m.view(tz).open.messages;
    assert_eq!(after[1].attachments.len(), 1);
    assert_eq!(after[1].blocks.len(), 1);
    assert!(!std::sync::Arc::ptr_eq(&before[1], &after[1]));
    assert!(std::sync::Arc::ptr_eq(&before[0], &after[0]));
    // The attachment goes again (hidden): rebuilt without it.
    assert!(m.update(CH, &ts, |r| r.attachments.clear()));
    assert!(m.view(tz).messages[1].attachments.is_empty());

    // Entry rows (Later, Activity) compare the record.
    let mut entries = super::EntryRows::<String>::default();
    let key = super::RowKey {
        display: 0,
        names: (0, 0),
        groups: 0,
        emoji: 0,
        self_id: None,
        tz,
        saved: 0,
        status: (0, 0),
        pins: 0,
        keywords: vec![],
        hidden_files: 0,
    };
    let names = Names2;
    let mut plain = rec(1_700_000_000, "U1", "x");
    entries.start(&key, &names);
    let one = entries.row("k".into(), &plain, &names, tz, RowContext::default());
    entries.finish();
    attach(&mut plain);
    entries.start(&key, &names);
    let two = entries.row("k".into(), &plain, &names, tz, RowContext::default());
    assert!(two.attachments.len() == 1 && one.attachments.is_empty());
}

struct Names2;
impl crate::mrkdwn::NameLookup for Names2 {
    fn user(&self, _: &str) -> Option<String> {
        None
    }
    fn channel(&self, _: &str) -> Option<String> {
        None
    }
}

#[test]
fn day_label_is_ordinal_without_current_year() {
    use crate::search_state::day_label;
    use chrono::{TimeZone, Utc};
    let d = |y, m, day| Utc.with_ymd_and_hms(y, m, day, 12, 0, 0).unwrap();
    assert_eq!(day_label(&d(2026, 11, 30), Some(2026)), "Nov 30th");
    assert_eq!(day_label(&d(2025, 11, 30), Some(2026)), "Nov 30th, 2025");
    let days = [(1, "1st"), (2, "2nd"), (3, "3rd"), (4, "4th"), (11, "11th")];
    let days = days
        .iter()
        .chain(&[(12, "12th"), (13, "13th"), (21, "21st"), (22, "22nd")]);
    for (n, want) in days {
        assert_eq!(
            day_label(&d(2026, 1, *n), Some(2026)),
            format!("Jan {want}")
        );
    }
}

#[test]
fn a_time_is_written_out_in_full_in_the_users_zone_and_clock() {
    use crate::display::HourClock;
    use crate::search_state::full_stamp;
    use chrono::{TimeZone, Utc};
    let t = Utc
        .with_ymd_and_hms(2026, 12, 14, 15, 28, 5)
        .unwrap()
        .with_timezone(&chrono_tz::Europe::Brussels);
    for (clock, want) in [
        (HourClock::TwentyFour, "16:28:05"),
        (HourClock::Twelve, "4:28:05 PM"),
    ] {
        assert_eq!(
            full_stamp(&t, clock),
            format!("Monday, 14 December 2026 at {want}")
        );
    }
}

#[test]
fn the_avatar_column_time_has_no_half_of_the_day() {
    let mut row = row_of(rec(1_700_000_000, ME, "a"));
    for (label, want) in [
        ("10:42 AM", "10:42"),
        ("1:05 PM", "1:05"),
        ("16:28", "16:28"),
    ] {
        row.time_label = label.into();
        assert_eq!(row.lead_time(), want);
    }
}

/// The row of `m` alone.
fn row_of(m: MessageRecord) -> crate::view::MessageRow {
    let model = Model {
        self_id: Some(ME.into()),
        ..Model::default()
    };
    let names = model.names();
    let ctx = RowContext {
        self_id: Some(ME),
        ..RowContext::default()
    };
    rows_with_local(&[m], &[], &names, chrono_tz::Tz::UTC, ctx).remove(0)
}

#[test]
fn a_row_offers_only_the_actions_that_apply() {
    let names = |m: &crate::view::MessageRow, in_thread, live| -> Vec<String> {
        let actions = crate::row_actions(m, in_thread, live, "Pin", false);
        actions.into_iter().map(|(_, l)| l.to_string()).collect()
    };
    let mut m = row_of(rec(100, ME, "hi"));
    m.saved = true;
    let all = names(&m, false, true);
    for want in [
        "Reply in thread",
        "Remove from Later",
        "Pin",
        "Edit message",
        "Delete message",
    ] {
        assert!(all.iter().any(|n| n == want), "{want}: {all:?}");
    }
    let thread = names(&m, true, true);
    assert!(
        !thread
            .iter()
            .any(|n| n == "Reply in thread" || n == "Mark unread")
    );
    let archived = names(&m, false, false);
    let changes = ["Add reaction", "Pin", "Edit message", "Delete message"];
    assert!(!archived.iter().any(|n| changes.contains(&n.as_str())));
    m.is_own = false;
    assert!(
        !names(&m, false, true)
            .iter()
            .any(|n| n.ends_with("message") && n != "Forward message")
    );
}

#[test]
fn only_emoji_messages_of_one_to_23() {
    let many = |n| ":smile: ".repeat(n);
    let table = [
        (":smile:".to_string(), true),
        (":smile: :+1::skin-tone-3:\n:heart:".to_string(), true),
        (many(23), true),
        (many(24), false),
        (":smile: ok".to_string(), false),
        (":no_such_emoji:".to_string(), false),
        ("`:smile:`".to_string(), false),
        ("> :smile:".to_string(), false),
        ("   ".to_string(), false),
    ];
    for (text, large) in table {
        assert_eq!(row_of(rec(1, "U1", &text)).only_emoji, large, "{text:?}");
    }
}

#[test]
fn only_emoji_is_off_beside_a_file_or_an_attachment() {
    let file = slack_store::FileRecord {
        id: "F1".into(),
        name: Some("notes.txt".into()),
        ..Default::default()
    };
    let with_file = MessageRecord {
        files: vec![file],
        ..rec(1, "U1", ":smile:")
    };
    assert!(!row_of(with_file).only_emoji);
    let attachment = slack_store::AttachmentRecord {
        text: Some("A card".into()),
        ..Default::default()
    };
    let with_card = MessageRecord {
        attachments: vec![attachment],
        ..rec(1, "U1", ":smile:")
    };
    assert!(!row_of(with_card).only_emoji);
}

#[test]
fn a_reaction_in_another_tone_is_yours() {
    let mut m = rec(1, "U1", "hi");
    toggle(&mut m.reactions, "+1::skin-tone-2", ME, true);
    toggle(&mut m.reactions, "+1", "U2", true);
    toggle(&mut m.reactions, "tada", "U2", true);
    let row = row_of(m);
    assert_eq!(row.own_reaction("+1::skin-tone-5"), Some("+1::skin-tone-2"));
    assert_eq!(row.own_reaction("+1"), Some("+1::skin-tone-2"));
    assert_eq!(row.own_reaction("tada"), None);
}

/// Around New Year the year of a label goes by the day in your zone, not in UTC.
#[test]
fn a_date_label_leaves_out_the_year_it_is_in_your_zone() {
    let label = |tz, sent: &str, now: &str| {
        let at = |s: &str| chrono::DateTime::parse_from_rfc3339(s).unwrap().to_utc();
        let ts = format!("{}.000100", at(sent).timestamp());
        crate::rows::content::date_label_at(&ts, tz, at(now))
    };
    let west = chrono_tz::America::New_York;
    let got = label(west, "2026-12-30T12:00:00Z", "2027-01-01T02:00:00Z");
    assert_eq!(got.as_deref(), Some("Dec 30th"));
    let east = chrono_tz::Asia::Tokyo;
    let got = label(east, "2026-12-30T03:00:00Z", "2026-12-31T23:30:00Z");
    assert_eq!(got.as_deref(), Some("Dec 30th, 2026"));
}

/// A message not sent stays at the bottom, so its day must not come back under a later one.
#[test]
fn a_failed_message_of_an_earlier_day_gets_no_day_line_below_a_newer_one() {
    const DAY: i64 = 86_400;
    let now = 1_700_000_000;
    let local = |id: u64, secs: i64, failed: bool| crate::model::Local {
        id,
        rec: rec(secs, ME, "mine"),
        broadcast: false,
        failed,
        lost: false,
        draft: None,
        stored: None,
        unkept: None,
        out: None,
        echo: None,
        echo_by_text: false,
        unnamed: false,
        rich: None,
    };
    let mut m = Model {
        self_id: Some(ME.into()),
        ..Model::default()
    };
    m.open(CH.into(), vec![rec(now, "U1", "today")], false);
    m.local = vec![local(1, now - DAY, true), local(2, now + 60, false)];
    let rows = m.view(chrono_tz::Tz::UTC).open.messages;

    let days: Vec<bool> = rows.iter().map(|r| r.day.is_some()).collect();
    assert_eq!(days, [true, false, false]);
    let failed = &rows[1];
    assert!(failed.show_header, "not under the other author's name");
    let dated = format!("{} at 22:13", failed.date_label);
    assert_eq!(failed.header_time(), dated);
    assert_eq!(failed.time_label, "22:13", "what the compact column holds");
    assert!(rows[2].show_header);
    assert_eq!(rows[2].time_label, "22:14");

    // A newer day than the last sent message still gets its line.
    m.local = vec![local(3, now + DAY, true)];
    let rows = m.view(chrono_tz::Tz::UTC).open.messages;
    assert!(rows[1].day.is_some());
}
