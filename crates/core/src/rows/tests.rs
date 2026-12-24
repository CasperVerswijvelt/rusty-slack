use crate::custom_emoji::CustomEmoji;
use crate::model::{Model, Names, Thread, insert_sorted, local_rows};
use crate::mrkdwn::Span;
use crate::sync::toggle;
use crate::view::RowContext;
use crate::view_rows::rows_with_local;
use slack_store::{ConversationKind, ConversationRecord, MessageRecord, UserRecord};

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
        reactions: Vec::new(),
        files: vec![],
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
    let loaded = m.messages.iter().map(|r| secs(&r.ts));
    let local = m.local.iter().map(|l| secs(&l.rec.ts));
    loaded.chain(local).max().unwrap_or(1_700_000_000)
}

fn random_rec(rng: &mut Rng, secs: i64) -> MessageRecord {
    rec(secs, rng.pick(&USERS), rng.pick(&TEXTS))
}

fn random_ts(rng: &mut Rng, m: &Model) -> Option<String> {
    (!m.messages.is_empty()).then(|| m.messages[rng.below(m.messages.len())].ts.clone())
}

/// One random change of the kinds the model sees.
fn step(rng: &mut Rng, m: &mut Model, removed: &mut Vec<MessageRecord>) {
    match rng.below(16) {
        0 | 1 => {
            let at = newest(m) + GAPS[rng.below(GAPS.len())];
            let r = random_rec(rng, at);
            insert_sorted(&mut m.messages, r);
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
                && let Some((r, _, _)) = m.remove(CH, &ts)
            {
                removed.push(r);
            }
        }
        4 => {
            if let Some(r) = removed.pop() {
                m.restore(r, true, false);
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
            let Some(first) = m.messages.first().map(|r| r.ts.clone()) else {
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
            insert_sorted(&mut m.messages, r);
        }
        11 => {
            m.divider_cursor = match rng.below(3) {
                0 => None,
                1 => Some("1600000000.000000".into()),
                _ => random_ts(rng, m),
            };
        }
        12 => {
            // A refetched latest page that reaches the shown rows, one message changed.
            let n = m.messages.len();
            if n < 2 {
                return;
            }
            let k = 1 + rng.below(n.min(6));
            let mut page = m.messages[n - k..].to_vec();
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
            let open = m.thread.as_ref().map(|t| t.root_ts.clone());
            match (open, random_ts(rng, m)) {
                (None, Some(root)) => {
                    let parent = m.find(CH, &root).cloned().unwrap();
                    m.thread = Some(Thread {
                        channel: CH.into(),
                        root_ts: root,
                        messages: vec![parent].into(),
                    });
                }
                (Some(root), _) => {
                    let at = newest(m) + GAPS[rng.below(3)];
                    let mut r = random_rec(rng, at);
                    r.thread_ts = Some(root.clone());
                    if let Some(t) = m.thread.as_mut() {
                        insert_sorted(&mut t.messages, r.clone());
                    }
                    m.reply_added(CH, &root, &r.ts);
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
        m.divider_cursor = Some(m.messages[10].ts.clone());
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
                &m.emoji,
                m.self_id.as_deref(),
                Default::default(),
            );
            let ctx = RowContext {
                self_id: m.self_id.as_deref(),
                read_cursor: m.divider_cursor.as_deref(),
                saved: Some(m.views.saved.open()),
                uses: None,
            };
            let full = rows_with_local(
                &m.messages,
                &local_rows(&m.local, CH, None),
                &names,
                tz,
                ctx,
            );
            let got: Vec<_> = v.messages.iter().map(|r| (**r).clone()).collect();
            assert_eq!(got, full, "seed {seed}, step {i}");
            if let Some(t) = &m.thread {
                let ctx = RowContext {
                    read_cursor: None,
                    ..ctx
                };
                let local = local_rows(&m.local, CH, Some(&t.root_ts));
                let full = rows_with_local(&t.messages, &local, &names, tz, ctx);
                let got: Vec<_> = v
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
    let before = m.view(tz).messages;
    insert_sorted(&mut m.messages, rec(1_700_010_000, "U1", "new"));
    let after = m.view(tz).messages;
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

// Later and Activity rows (#33).

use crate::activity::{ActivityKind, Entry as FeedEntry, Feed};
use crate::saved::new_entry;
use crate::view::{MessageRow, build_row};
use crate::views::{ActivityFilter, LaterTab, ViewKind};
use std::sync::Arc;

const TZ: chrono_tz::Tz = chrono_tz::UTC;

fn later_model(texts: &[&str]) -> Model {
    let mut m = Model {
        self_id: Some(ME.into()),
        convs: vec![conv(CH, "general")],
        ..Model::default()
    };
    for id in USERS {
        m.users.insert(id.into(), user(id, &format!("{id} name")));
    }
    let recs: Vec<_> = texts
        .iter()
        .enumerate()
        .map(|(i, t)| rec(1_700_000_000 + i as i64 * 1000, "U1", t))
        .collect();
    let entries = recs
        .iter()
        .map(|r| new_entry(CH, &r.ts, 10, None))
        .collect();
    m.views.saved.set_all(LaterTab::InProgress, entries, false);
    for r in recs {
        m.views
            .saved
            .bodies
            .insert((r.channel.clone(), r.ts.clone()), r);
    }
    m.views.shown = Some(ViewKind::Later(LaterTab::InProgress));
    m
}

fn later(m: &mut Model) -> Vec<crate::saved::SavedItem> {
    m.views.touch();
    m.view_data(TZ).unwrap().later().unwrap().to_vec()
}

fn feed_entry(key: &str, msg: Option<MessageRecord>) -> FeedEntry {
    FeedEntry {
        item: slack_api::ActivityItem {
            key: key.into(),
            feed_ts: "1700000000.000000".into(),
            is_unread: true,
            item_type: "at_user".into(),
            kind: slack_api::ActivityKind::Mention,
            channel: Some(CH.into()),
            ts: msg.as_ref().map(|m| m.ts.clone()),
            thread_ts: None,
            author: Some("U1".into()),
            reaction: None,
            reactor: None,
            unread_replies: 0,
        },
        kind: ActivityKind::Mention,
        msg,
    }
}

fn activity_model(texts: &[&str]) -> Model {
    let mut m = later_model(&[]);
    let entries = texts
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let r = rec(1_700_000_000 + i as i64 * 1000, "U1", t);
            feed_entry(&format!("k{i}"), Some(r))
        })
        .collect();
    let feed = Feed {
        entries,
        ..Feed::default()
    };
    m.views.activity.feeds.insert(ActivityFilter::All, feed);
    m.views.shown = Some(ViewKind::Activity(ActivityFilter::All));
    m
}

fn activity(m: &mut Model) -> Vec<crate::activity::ActivityItem> {
    m.views.touch();
    m.view_data(TZ).unwrap().activity().unwrap().items.clone()
}

type Row = Option<Arc<MessageRow>>;

fn same(a: &Row, b: &Row) -> bool {
    Arc::ptr_eq(a.as_ref().unwrap(), b.as_ref().unwrap())
}

#[test]
fn later_rows_are_shared_between_views() {
    let mut m = later_model(&["a", "b", "c"]);
    let (one, two) = (later(&mut m), later(&mut m));
    assert_eq!(one.len(), 3);
    for (a, b) in one.iter().zip(&two) {
        assert!(same(&a.message, &b.message), "{} rebuilt", a.ts);
    }
}

#[test]
fn later_row_rebuilds_when_its_message_changes() {
    let mut m = later_model(&["a", "b", "c"]);
    let before = later(&mut m);
    let ts = before[0].ts.clone();
    m.views
        .saved
        .bodies
        .get_mut(&(CH.to_string(), ts.clone()))
        .unwrap()
        .text = "edited".into();
    let after = later(&mut m);
    assert!(!same(&before[0].message, &after[0].message));
    assert_eq!(after[0].preview, "edited");
    for (b, a) in before.iter().zip(&after).skip(1) {
        assert!(same(&b.message, &a.message), "{} rebuilt", b.ts);
    }
    // An entry no longer listed leaves the cache.
    m.views.saved.place(CH, &ts, None);
    later(&mut m);
    assert_eq!(m.views.saved.rows.len(), 2);
}

#[test]
fn activity_rows_rebuild_when_row_key_changes() {
    let mut m = activity_model(&["a", "b"]);
    let one = activity(&mut m);
    let two = activity(&mut m);
    for (a, b) in one.iter().zip(&two) {
        assert!(same(&a.message, &b.message));
    }
    // A name change is part of the key: every row is built again.
    m.users.insert("U1".into(), user("U1", "Renamed"));
    let three = activity(&mut m);
    for (a, b) in two.iter().zip(&three) {
        assert!(!same(&a.message, &b.message));
    }
    assert_eq!(three[0].message.as_ref().unwrap().author, "Renamed");
}

#[test]
fn cached_view_rows_match_full_rebuild() {
    let mut rng = Rng(0xC0FF_EE11);
    let mut m = activity_model(&["a", "b", "c", "d"]);
    m.views.saved = std::mem::take(&mut later_model(&["a", "b", "c", "d"]).views.saved);
    for i in 0..200 {
        match rng.below(5) {
            0 => {
                let feed = m
                    .views
                    .activity
                    .feeds
                    .get_mut(&ActivityFilter::All)
                    .unwrap();
                let n = rng.below(feed.entries.len());
                if let Some(r) = feed.entries[n].msg.as_mut() {
                    r.text = rng.pick(&TEXTS).into();
                }
            }
            1 => {
                let keys: Vec<_> = m.views.saved.bodies.keys().cloned().collect();
                let k = keys[rng.below(keys.len())].clone();
                m.views.saved.bodies.get_mut(&k).unwrap().text = rng.pick(&TEXTS).into();
            }
            2 => {
                let id = rng.pick(&USERS);
                m.users
                    .insert(id.into(), user(id, &format!("{id} {}", rng.below(4))));
            }
            3 => {
                let ts = format!("{}.000100", 1_700_000_000 + 1000 * rng.below(4) as i64);
                let on = rng.below(2) == 0;
                m.views
                    .saved
                    .place(CH, &ts, on.then(|| new_entry(CH, &ts, 10, None)));
            }
            _ => {}
        }
        let names = Names::new(
            &m.users,
            &m.convs,
            &m.emoji,
            m.self_id.as_deref(),
            Default::default(),
        );
        let ctx = RowContext {
            self_id: m.self_id.as_deref(),
            read_cursor: None,
            saved: Some(m.views.saved.open()),
            uses: None,
        };
        let full = |r: &MessageRecord| Some(build_row(r, None, &names, TZ, ctx, false, None));
        let want_later: Vec<_> = m
            .views
            .saved
            .listed(LaterTab::InProgress)
            .iter()
            .map(|e| m.saved_body(&e.channel, &e.ts).and_then(full))
            .collect();
        let want_activity: Vec<_> = m.views.activity.feeds[&ActivityFilter::All]
            .entries
            .iter()
            .map(|e| e.msg.as_ref().and_then(full))
            .collect();
        let rows = |v: Vec<Row>| -> Vec<_> {
            v.iter()
                .map(|r| r.as_ref().map(|r| (**r).clone()))
                .collect()
        };
        m.views.shown = Some(ViewKind::Later(LaterTab::InProgress));
        let got_later = rows(later(&mut m).into_iter().map(|i| i.message).collect());
        m.views.shown = Some(ViewKind::Activity(ActivityFilter::All));
        let got_activity = rows(activity(&mut m).into_iter().map(|i| i.message).collect());
        assert_eq!(got_later, want_later, "later, step {i}");
        assert_eq!(got_activity, want_activity, "activity, step {i}");
    }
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
    let before = m.view(tz).messages;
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
    let after = m.view(tz).messages;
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
        emoji: 0,
        self_id: None,
        tz,
        saved: 0,
        status: (0, 0),
        pins: 0,
        keywords: vec![],
    };
    let names = Names2;
    let mut plain = rec(1_700_000_000, "U1", "x");
    entries.start(&key);
    let one = entries.row("k".into(), &plain, &names, tz, RowContext::default());
    entries.finish();
    attach(&mut plain);
    entries.start(&key);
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
