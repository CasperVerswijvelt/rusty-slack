//! The second demo workspace, "Northwind Labs": a few days of a small team, one unread channel
//! and one with a mention, slower simulated events. Deterministic, like the main one.

use crate::demo::{
    Data, DemoReaction, DemoUser, Profile, conv, decorate, messages, place, user_records,
};
use chrono::{TimeZone, Utc};
use slack_store::{ConversationKind, ConversationRecord, FileRecord, MessageRecord, ThumbRecord};
use std::time::Duration;

const SELF: &str = "UNWL0";
const GENERAL: &str = "CNWLGEN";
const LAB: &str = "CNWLLAB";
const RELEASES: &str = "CNWLREL";
const HARDWARE: &str = "CNWLHW";
/// Days of history, each ending a day before the next.
const DAYS: i64 = 4;

const USERS: [DemoUser; 7] = [
    ("UNWL0", "sam", "Sam Rivera", ""),
    ("UNWL1", "priya", "Priya Natarajan", "priya"),
    ("UNWL2", "tom", "Tom Becker", ""),
    ("UNWL3", "lena", "Lena Vogel", "lena"),
    ("UNWL4", "omar", "Omar Haddad", ""),
    ("UNWL5", "jun", "Jun Park", "jun"),
    ("UNWL6", "noor", "Noor Saleh", ""),
];

const TEXTS: &[&str] = &[
    "Morning! Coffee machine on 2 is fixed :coffee:",
    "Sensor batch 14 calibrated, results in <https://example.com/lab/batch-14|the lab log>",
    "Can someone review the firmware PR? cc <#CNWLHW>",
    "<@UNWL3> the oscilloscope is free after lunch",
    "*Reminder:* release notes freeze tomorrow at noon",
    "Build `fw-2.4.0-rc1` is up for testing",
    "Lunch at the usual place? :taco:",
    "Customer reports the dashboard is slow on Mondays, looking into it",
    "_I think_ it is the cache warmup again",
    "Thanks all :raised_hands:",
    "Docs updated: <https://example.com/docs/setup>",
    "ok",
];

const REACTIONS: &[DemoReaction] = &[
    ("+1", &["UNWL1", "UNWL0"]),
    ("eyes", &["UNWL4"]),
    ("tada", &["UNWL2", "UNWL5", "UNWL6"]),
    ("heart", &["UNWL3"]),
    ("white_check_mark", &["UNWL0"]),
];

pub(crate) const SECOND: Profile = Profile {
    team_id: "TDEMO2",
    name: "Northwind Labs",
    users: &USERS,
    // After the main workspace's six: every demo avatar differs.
    avatar_base: 6,
    texts: TEXTS,
    reactions: REACTIONS,
    tick: Duration::from_secs(9),
    sim_seed: 0x0E07_11D5,
    open: GENERAL,
    threads: GENERAL,
    draft: None,
    muted: &[LAB],
    pins: &[(GENERAL, 2)],
};

/// `count` messages a day for [`DAYS`] days, oldest first.
fn days(id: &str, count: usize, authors: &[&str], seed: u64, end: i64) -> Vec<MessageRecord> {
    (0..DAYS)
        .rev()
        .flat_map(|d| {
            messages(
                TEXTS,
                id,
                count,
                authors,
                seed * 10 + d as u64,
                end - d * 86_400,
            )
        })
        .collect()
}

fn file(id: &str, name: &str, mime: &str, filetype: &str) -> FileRecord {
    FileRecord {
        id: id.into(),
        name: Some(name.into()),
        title: Some(name.into()),
        mimetype: Some(mime.into()),
        filetype: Some(filetype.into()),
        size: Some(842_000),
        url_private: Some(format!("demo:file-{name}")),
        url_private_download: Some(format!("demo:file-{name}")),
        ..FileRecord::default()
    }
}

pub(crate) fn build() -> Data {
    use ConversationKind::*;
    let end = Utc
        .with_ymd_and_hms(2026, 12, 14, 15, 0, 0)
        .unwrap()
        .timestamp();
    let all: Vec<&str> = USERS.iter().map(|u| u.0).collect();

    let mut lab = conv(LAB, "lab-notes", Channel);
    lab.unread = true;
    let mut releases = conv(RELEASES, "releases", Channel);
    releases.unread = true;
    releases.mentions = 1;
    let mut priya = conv("DNWL1", "", Im);
    priya.dm_peer = Some("UNWL1".into());
    let mut tom = conv("DNWL2", "", Im);
    tom.dm_peer = Some("UNWL2".into());

    // (conversation, messages a day, authors, seed, minutes before `end`)
    let plan: Vec<(ConversationRecord, usize, Vec<&str>, u64, i64)> = vec![
        (conv(GENERAL, "general", Channel), 12, all.clone(), 1, 20),
        (lab, 8, all.clone(), 2, 45),
        (releases, 5, all.clone(), 3, 10),
        (conv("CNWLSUP", "support", Channel), 6, all.clone(), 4, 180),
        (conv(HARDWARE, "hardware", Channel), 6, all.clone(), 5, 300),
        (conv("CNWLSOC", "social", Channel), 4, all.clone(), 6, 400),
        (priya, 4, vec![SELF, "UNWL1"], 7, 90),
        (tom, 3, vec!["UNWL2", SELF], 8, 1_500),
    ];
    let mut convs = Vec::with_capacity(plan.len());
    let mut all_msgs = Vec::new();
    for (mut c, count, authors, seed, before) in plan {
        let mut top = days(&c.id, count, &authors, seed, end - before * 60);
        let n = top.len();
        match c.id.as_str() {
            GENERAL => top[n - 5].reply_count = 3,
            RELEASES => {
                top[n - 1].user = Some("UNWL1".into());
                top[n - 1].text = format!("<@{SELF}> can you sign off on the 2.4 notes?");
            }
            HARDWARE => {
                top[n - 4]
                    .files
                    .push(file("FNWL1F", "Board rev C.pdf", "application/pdf", "pdf"));
                top[n - 2].files.push(FileRecord {
                    thumbs: vec![ThumbRecord {
                        size: 720,
                        url: "demo:image-landscape".into(),
                        w: Some(720),
                        h: Some(540),
                    }],
                    original_w: Some(720),
                    original_h: Some(540),
                    url_private: Some("demo:image-landscape".into()),
                    url_private_download: Some("demo:image-landscape".into()),
                    ..file("FNWL2I", "bench-setup.png", "image/png", "png")
                });
            }
            _ => {}
        }
        let replies = decorate(&SECOND, &mut top, &authors, seed, 0, None);
        let back = if c.id == RELEASES { 2 } else { 3 };
        place(&mut c, &top, &replies, back, SELF);
        all_msgs.extend(top);
        all_msgs.extend(replies);
        convs.push(c);
    }
    Data {
        profile: &SECOND,
        convs,
        users: user_records(&SECOND),
        messages: all_msgs,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo::MAIN;
    use std::collections::HashSet;

    #[test]
    fn second_demo_data_is_its_own() {
        let main = crate::demo::build();
        let d = build();
        assert_ne!(SECOND.self_id(), MAIN.self_id());
        let ids = |d: &Data| -> HashSet<String> {
            let users = d.users.iter().map(|u| u.id.clone());
            users.chain(d.convs.iter().map(|c| c.id.clone())).collect()
        };
        assert!(ids(&main).is_disjoint(&ids(&d)));
        let avatars = |d: &Data| -> HashSet<String> {
            d.users
                .iter()
                .filter_map(|u| u.avatar_url.clone())
                .collect()
        };
        assert!(avatars(&main).is_disjoint(&avatars(&d)));
        let channels = d
            .convs
            .iter()
            .filter(|c| c.kind == ConversationKind::Channel);
        assert_eq!(channels.count(), 6);
        let dms = d.convs.iter().filter(|c| c.kind == ConversationKind::Im);
        assert_eq!(dms.count(), 2);
        let keys: HashSet<_> = d.messages.iter().map(|m| (&m.channel, &m.ts)).collect();
        assert_eq!(keys.len(), d.messages.len());
        let secs = d.messages.iter().map(|m| crate::view::ts_num(&m.ts).0);
        let span = secs.clone().max().unwrap() - secs.min().unwrap();
        assert!(span > 2 * 86_400, "a few days: {span}");
    }

    /// Each search modifier finds some messages and not all. has:pin is left out: messages get
    /// a pin field in T6a, which adds pinned demo data.
    #[test]
    fn second_demo_data_covers_search_modifiers() {
        use crate::search::{LocalMsg, matches_local, parse_at};
        let d = build();
        let name = |id: &str| {
            let u = d.users.iter().find(|u| u.id == id);
            u.map_or("", |u| u.name.as_str())
        };
        let msgs: Vec<LocalMsg> = d
            .messages
            .iter()
            .map(|m| {
                let c = d.convs.iter().find(|c| c.id == m.channel).unwrap();
                let author = m.user.as_deref().unwrap_or("");
                LocalMsg {
                    text: &m.text,
                    channel_name: &c.name,
                    dm_partner: c.dm_peer.as_deref().map(name),
                    author_name: name(author),
                    author_id: author,
                    ts: &m.ts,
                    in_thread: m.thread_ts.is_some(),
                    has_reaction: !m.reactions.is_empty(),
                    has_file: !m.files.is_empty(),
                    has_link: m.text.contains("<http"),
                    pinned: false,
                }
            })
            .collect();
        let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 14).unwrap();
        for q in [
            "from:@priya",
            "in:#hardware",
            "in:@tom",
            "before:2026-12-13",
            "after:2026-12-12",
            "has:link",
            "has:file",
            "has:reaction",
            "is:thread",
        ] {
            let query = parse_at(q, today);
            let hits = msgs
                .iter()
                .filter(|m| matches_local(&query, m, chrono_tz::UTC))
                .count();
            assert!(
                hits > 0 && hits < msgs.len(),
                "{q}: {hits} of {}",
                msgs.len()
            );
        }
    }
}
