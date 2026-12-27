//! The main demo's channel browser and people (D13, D14): three more joined channels so the
//! Channels section has rows, five public channels to join, and twelve more people (one bot,
//! one deactivated). Added after `demo::build`, so the pinned main demo stays as it is. Joins,
//! leaves, creates and opened DMs change the demo store only.

use crate::demo::{Data, MAIN, Rng, conv, messages, place};
use slack_api::ChannelInfo;
use slack_store::{ConversationKind, ConversationRecord, MessageRecord, Store, UserRecord};
use std::collections::{BTreeSet, HashMap};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

/// (id, name, topic, members) of the joined channels added to the sidebar.
const JOINED: [(&str, &str, &str, u32); 3] = [
    (
        "CDEMOANN",
        "announcements",
        "Company news. Read only for most.",
        64,
    ),
    ("CDEMOHLP", "help-desk", "Ask IT anything", 41),
    (
        "CDEMOREL",
        "releases",
        "Release notes and rollout status",
        23,
    ),
];

/// The channel whose past is people joining and leaving, and where a simulated event is one
/// more joining.
pub(super) const ANNOUNCEMENTS: &str = "CDEMOANN";

/// The people who join #announcements as the demo runs, in turn.
pub(super) const ARRIVING: [&str; 3] = ["UDEMO9", "UDEMO12", "UDEMO14"];

/// The newest message of #releases holds a theme to apply.
const THEME_MESSAGE: &str = "A greener look for our board, try it: #14342B,#F2C744,#FF8C42,#3D5AFE";

/// The newest message of #help-desk mentions a user group.
const GROUP_MESSAGE: &str =
    "<!subteam^SDEMOONC|@oncall> the printer on the second floor is out of toner again";

/// (id, name, topic, members) of public channels you are not in.
const OTHERS: [(&str, &str, &str, u32); 5] = [
    (
        "CDEMOBOOK",
        "book-club",
        "This month: The Soul of a New Machine",
        12,
    ),
    (
        "CDEMOGHT",
        "office-ghent",
        "Lunch, parking and the coffee machine",
        18,
    ),
    ("CDEMOMUS", "music", "What are you listening to?", 30),
    (
        "CDEMOPET",
        "pets",
        "Photos of colleagues' pets, mostly cats",
        45,
    ),
    ("CDEMORUN", "running", "Weekly runs, Thursdays 18:00", 9),
];

/// People who paused their notifications: (id, hours until the pause ends, 0 without an end).
const PAUSED: [(&str, i64); 2] = [("UDEMO13", 3), ("UDEMO14", 0)];

/// `dnd.info` of `user`: the end is on a whole hour, two to three hours from now.
pub(super) fn pause_of(user: &str) -> slack_api::DndInfo {
    let hour = crate::saved::now_secs() / 3600;
    PAUSED
        .iter()
        .find(|p| p.0 == user)
        .map(|&(_, hours)| slack_api::DndInfo {
            snooze_enabled: true,
            snooze_end: (hours > 0).then_some((hour + hours) * 3600),
            ..Default::default()
        })
        .unwrap_or_default()
}

/// Topics and member counts of the main demo's own public channels.
const TOPICS: [(&str, &str, u32); 4] = [
    ("CDEMOGEN", "Everyone, everything", 64),
    ("CDEMORND", "Off topic", 58),
    ("CDEMODSN", "Mockups and reviews", 14),
    ("CDEMOFIRE", "Everything, all the time", 7),
];

/// (id, handle, real name, display name, bot, deleted). Avatars follow the second demo's.
const PEOPLE: [(&str, &str, &str, &str, bool, bool); 12] = [
    (
        "UDEMO6",
        "barbara",
        "Barbara Liskov",
        "barbara",
        false,
        false,
    ),
    ("UDEMO7", "dennis", "Dennis Ritchie", "", false, false),
    (
        "UDEMO8",
        "edsger",
        "Edsger Dijkstra",
        "edsger",
        false,
        false,
    ),
    ("UDEMO9", "frances", "Frances Allen", "fran", false, false),
    ("UDEMO10", "hedy", "Hedy Lamarr", "", false, false),
    ("UDEMO11", "john", "John Backus", "", false, false),
    (
        "UDEMO12",
        "katherine",
        "Katherine Johnson",
        "kj",
        false,
        false,
    ),
    ("UDEMO13", "radia", "Radia Perlman", "radia", false, false),
    ("UDEMO14", "tim", "Tim Berners-Lee", "timbl", false, false),
    ("UDEMO15", "alan", "Alan Turing", "", false, false),
    ("UDEMO16", "deploybot", "Deploy Bot", "", true, false),
    ("UDEMO17", "former", "Former Colleague", "", false, true),
];
const AVATAR_BASE: usize = 13;

/// (id, title, zone, status) of people with a profile: none of them writes in #firehose, so its
/// first view is as it was. A status is (emoji, text, seconds from the app's start until it
/// ends, 0 never).
type Profile = (
    &'static str,
    &'static str,
    &'static str,
    Option<(&'static str, &'static str, i64)>,
);
const PROFILES: [Profile; 6] = [
    // Ends five minutes into the live demo.
    (
        "UDEMO6",
        "Staff Engineer",
        "America/New_York",
        Some((":calendar:", "In a meeting", 300)),
    ),
    // Far from most: a day ahead of the Americas.
    (
        "UDEMO7",
        "Principal Engineer",
        "Pacific/Auckland",
        Some((":palm_tree:", "Vacationing", 0)),
    ),
    (
        "UDEMO8",
        "Research Scientist",
        "Europe/Amsterdam",
        Some((":house_with_garden:", "Working remotely", 6 * 3600)),
    ),
    ("UDEMO9", "Engineering Manager", "America/Chicago", None),
    ("UDEMO10", "Product Designer", "Asia/Tokyo", None),
    (
        "UDEMO11",
        "Compiler Engineer",
        "America/Los_Angeles",
        Some((":face_with_thermometer:", "Out sick", 2 * 24 * 3600)),
    ),
];

/// (id, peer, seed, minutes before the newest message) of the direct messages with people of
/// [`PROFILES`] and [`PAUSED`]: the oldest, so their sidebar rows come last.
const DMS: [(&str, &str, u64, i64); 5] = [
    ("DDEMO3", "UDEMO6", 50, 3 * 24 * 60),
    ("DDEMO4", "UDEMO7", 51, 4 * 24 * 60),
    ("DDEMO5", "UDEMO11", 52, 5 * 24 * 60),
    ("DDEMO6", "UDEMO13", 53, 6 * 24 * 60),
    ("DDEMO7", "UDEMO14", 54, 7 * 24 * 60),
];

/// Adds the joined channels (with a few read messages each) and the people to the main demo.
pub(crate) fn extend(data: &mut Data) {
    use chrono::TimeZone;
    // As `demo::build`: the newest messages end here.
    let end = chrono::Utc
        .with_ymd_and_hms(2026, 12, 14, 16, 30, 0)
        .unwrap()
        .timestamp();
    let authors: Vec<&str> = MAIN.users.iter().map(|u| u.0).collect();
    for (i, (id, name, _, _)) in JOINED.into_iter().enumerate() {
        let mut c = conv(id, name, ConversationKind::Channel);
        c.is_private = false;
        let seed = 40 + i as u64;
        let count = 6 + Rng(seed).below(6) as usize;
        let before = 600 * (i as i64 + 1);
        let mut top = messages(MAIN.texts, id, count, &authors, seed, end - before * 60);
        // The newest messages of three channels are by people with a profile.
        if let Some(last) = top.last_mut() {
            last.user = Some(["UDEMO6", "UDEMO7", "UDEMO8"][i].into());
        }
        if id == "CDEMOREL"
            && let Some(last) = top.last_mut()
        {
            last.text = THEME_MESSAGE.into();
        }
        if id == ANNOUNCEMENTS {
            top.splice(0..0, joined_and_left(&top[0]));
        }
        if id == "CDEMOHLP"
            && let Some(last) = top.last_mut()
        {
            last.text = GROUP_MESSAGE.into();
        }
        place(&mut c, &top, &[], 0, MAIN.self_id());
        data.messages.extend(top);
        data.convs.push(c);
    }
    data.users
        .extend(PEOPLE.iter().enumerate().map(|(n, p)| UserRecord {
            id: p.0.into(),
            name: p.1.into(),
            real_name: p.2.into(),
            display_name: p.3.into(),
            avatar_url: Some(format!("demo:avatar-{}", AVATAR_BASE + n)),
            is_bot: p.4,
            deleted: p.5,
            ..Default::default()
        }));
    let start = chrono::Utc::now().timestamp();
    for (id, title, tz, status) in PROFILES {
        let Some(u) = data.users.iter_mut().find(|u| u.id == id) else {
            continue;
        };
        u.title = Some(title.into());
        u.tz = Some(tz.into());
        if let Some((emoji, text, after)) = status {
            u.status_emoji = Some(emoji.into());
            u.status_text = Some(text.into());
            u.status_expiration = Some(if after == 0 { 0 } else { start + after });
        }
    }
    // The author of a pinned message in #general has a status that does not end.
    if let Some(u) = data.users.iter_mut().find(|u| u.id == "UDEMO2") {
        u.status_emoji = Some(":books:".into());
        u.status_text = Some("Reading week".into());
        u.status_expiration = Some(0);
    }
    for (id, peer, seed, before) in DMS {
        let mut c = conv(id, "", ConversationKind::Im);
        c.dm_peer = Some(peer.into());
        let top = messages(
            MAIN.texts,
            id,
            6,
            &[peer, MAIN.self_id()],
            seed,
            end - before * 60,
        );
        place(&mut c, &top, &[], 0, MAIN.self_id());
        data.messages.extend(top);
        data.convs.push(c);
    }
}

/// The line of `user` joining or leaving `channel` at `ts`.
pub(super) fn membership_line(
    channel: &str,
    ts: String,
    user: &str,
    joined: bool,
) -> MessageRecord {
    let (subtype, did) = match joined {
        true => ("channel_join", "joined"),
        false => ("channel_leave", "left"),
    };
    let mut m = messages(&[""], channel, 1, &[user], 1, 0).remove(0);
    m.ts = ts;
    m.text = format!("<@{user}> has {did} the channel");
    m.subtype = Some(subtype.into());
    (m.edited, m.reply_count) = (false, 0);
    m
}

/// The past of #announcements before message `first`: a run across a day line, one join alone,
/// five joins, and a run of joins and leaves.
fn joined_and_left(first: &MessageRecord) -> Vec<MessageRecord> {
    let secs: i64 = (first.ts.split('.').next())
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let today = secs - 3600;
    let yesterday = today - 24 * 3600;
    let mut out = Vec::new();
    let mut add = |at: i64, user: &str, joined: bool| {
        let ts = format!("{at}.000100");
        out.push(membership_line(ANNOUNCEMENTS, ts, user, joined));
    };
    add(yesterday, "UDEMO15", true);
    add(yesterday + 60, "UDEMO8", true);
    add(today, "UDEMO11", true);
    add(today + 60, "UDEMO13", true);
    add(today + 120, "UDEMO7", true);
    add(today + 400, "UDEMO4", true);
    for (i, user) in ["UDEMO6", "UDEMO9", "UDEMO10", "UDEMO12", "UDEMO14"]
        .into_iter()
        .enumerate()
    {
        add(today + 800 + 60 * i as i64, user, true);
    }
    let mixed = [
        ("UDEMO1", true),
        ("UDEMO3", true),
        ("UDEMO2", false),
        ("UDEMO5", true),
        ("UDEMO5", false),
    ];
    for (i, (user, joined)) in mixed.into_iter().enumerate() {
        add(today + 1500 + 60 * i as i64, user, joined);
    }
    // A message between the runs keeps them apart.
    for (at, text) in [
        (
            today + 200,
            "Welcome, the onboarding notes are in the files tab",
        ),
        (today + 600, "Town hall moves to Thursday"),
        (
            today + 1200,
            "New badges can be picked up at the front desk",
        ),
    ] {
        let mut m = messages(&[text], ANNOUNCEMENTS, 1, &["UDEMO15"], 1, at).remove(0);
        (m.edited, m.reply_count) = (false, 0);
        out.push(m);
    }
    out.sort_by_key(|m| crate::view::ts_num(&m.ts));
    out
}

/// The presence of the people of [`DMS`] at the start, as the demo's own users have theirs: only
/// the first is active.
pub(super) fn dm_peers_presence() -> impl Iterator<Item = (&'static str, slack_api::Presence)> {
    DMS.iter().enumerate().map(|(i, dm)| match i {
        0 => (dm.1, slack_api::Presence::Active),
        _ => (dm.1, slack_api::Presence::Away),
    })
}

/// One of the conversations [`extend`] adds.
pub(crate) fn added(id: &str) -> bool {
    JOINED.iter().any(|c| c.0 == id)
        || DMS.iter().any(|c| c.0 == id)
        || [super::links::LINKS, super::apps::APPS].contains(&id)
        || super::large::added(id)
}

/// A channel the demo's user is not in, so it can only be visited.
pub(crate) fn unjoined(id: &str) -> bool {
    OTHERS.iter().any(|c| c.0 == id) || starts_archived(id)
}

/// The name of channel `id` the demo's user is not in, and whether it is private.
pub(super) fn outside(id: &str) -> (&'static str, bool) {
    let other = OTHERS.iter().find(|c| c.0 == id).map(|c| (c.1, false));
    let archived = || ARCHIVED.iter().find(|c| c.0 == id).map(|c| (c.1, c.4));
    other.or_else(archived).unwrap_or(("", false))
}

/// What the demo's members wrote in a channel of [`OTHERS`], oldest first.
const VISITED: [(&str, &str); 4] = [
    ("UDEMO1", "Welcome in. Everyone is free to read along."),
    ("UDEMO2", "Shall we meet on Thursday over lunch?"),
    ("UDEMO3", "Thursday works for me. I'll book the small room."),
    ("UDEMO1", "Great, see you there."),
];

/// `conversations.history` of a visited channel: written at its first visit.
pub(super) fn visit(store: &Store, channel: &str) -> slack_api::Result<()> {
    if !store
        .latest_messages(channel, 1)
        .map_err(store_err)?
        .is_empty()
    {
        return Ok(());
    }
    // 2026-12-14 15:00 UTC, before the demo's newest messages.
    let end = 1_797_260_400;
    let written: Vec<_> = VISITED
        .iter()
        .zip((0..VISITED.len() as i64).rev())
        .flat_map(|((user, text), back)| {
            messages(&[text], channel, 1, &[user], 1, end - back * 300)
        })
        .collect();
    store.put_messages(channel, &written).map_err(store_err)
}

pub(super) fn info(id: &str, name: &str, private: bool, joined: bool) -> ChannelInfo {
    let archived = ARCHIVED.iter().find(|c| c.0 == id);
    let archived = archived.map(|c| (c.0, c.1, c.2, c.3));
    let tables = JOINED.iter().chain(&OTHERS).copied();
    let known = tables.chain(archived).find(|c| c.0 == id);
    let own = TOPICS.iter().find(|c| c.0 == id);
    let made = MADE.iter().find(|c| c.0 == id);
    ChannelInfo {
        id: id.into(),
        name: name.into(),
        is_private: private,
        is_archived: false,
        is_member: joined,
        num_members: known
            .map(|c| c.3)
            .or(own.map(|c| c.2))
            .or(made.and_then(|c| c.2))
            .or(Some(1)),
        topic: known.map(|c| c.2).or(own.map(|c| c.1)).map(Into::into),
        purpose: None,
        created: made.and_then(|c| noon(c.1)),
    }
}

/// (id, name, topic, members, private) of archived channels, none of them in the sidebar.
const ARCHIVED: [(&str, &str, &str, u32, bool); 4] = [
    (
        "CDEMOA23",
        "hiring-2023",
        "Interview rounds and notes",
        5,
        true,
    ),
    (
        "CDEMOMOV",
        "office-move",
        "Boxes, desks and the new keys",
        41,
        false,
    ),
    (
        "CDEMOPTY",
        "summer-party",
        "Planning the party in June",
        23,
        false,
    ),
    ("CDEMOWEB", "website-relaunch", "Done and dusted", 11, false),
];

/// (id, day made, members) for the browser's sorts. `None` keeps the count of the tables above.
const MADE: [(&str, &str, Option<u32>); 19] = [
    ("CDEMOGEN", "2019-03-04", None),
    ("CDEMORND", "2019-03-05", None),
    ("CDEMOENG", "2019-06-17", Some(4)),
    ("CDEMODSN", "2021-09-01", None),
    ("CDEMOFIRE", "2023-01-09", None),
    ("CDEMOANN", "2019-03-06", None),
    ("CDEMOHLP", "2020-02-11", None),
    ("CDEMOREL", "2022-05-23", None),
    ("CDEMOLINKS", "2026-10-02", Some(16)),
    ("CDEMOAPPS", "2026-11-18", Some(3)),
    ("CDEMOBOOK", "2025-04-14", None),
    ("CDEMOGHT", "2024-08-27", None),
    ("CDEMOMUS", "2020-11-30", None),
    ("CDEMOPET", "2021-02-15", None),
    ("CDEMORUN", "2026-03-19", None),
    ("CDEMOA23", "2023-02-06", None),
    ("CDEMOMOV", "2022-10-10", None),
    ("CDEMOPTY", "2024-04-02", None),
    ("CDEMOWEB", "2025-07-21", None),
];

/// Whether channel `id` is archived from the start.
pub(super) fn starts_archived(id: &str) -> bool {
    ARCHIVED.iter().any(|c| c.0 == id)
}

/// Noon UTC of day `day`, in Unix seconds.
fn noon(day: &str) -> Option<i64> {
    let day = chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").ok()?;
    Some(day.and_hms_opt(12, 0, 0)?.and_utc().timestamp())
}

/// (id, name) of the channels of a large team, for timing and tests:
/// `RUSTY_SLACK_DEMO_CHANNELS=<n>` adds n (joined ones: `RUSTY_SLACK_DEMO_SIZE`, in large.rs).
fn extra() -> impl Iterator<Item = (String, String)> {
    let n = std::env::var("RUSTY_SLACK_DEMO_CHANNELS")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(0usize);
    (0..n).map(|n| (format!("CDEMOX{n:05}"), format!("project-{n:05}")))
}

fn store_err(_: slack_store::Error) -> slack_api::Error {
    slack_api::Error::Slack {
        code: "demo_store".into(),
    }
}

pub(super) fn slack(code: &str) -> slack_api::Error {
    slack_api::Error::Slack { code: code.into() }
}

/// The demo's `conversations.*` writes and the channel list, over its store.
#[derive(Default)]
pub(crate) struct DemoChannels {
    created: AtomicUsize,
    /// Closed DMs, with the latest message ts then: a newer one opens it again.
    closed: Mutex<HashMap<String, Option<String>>>,
}

impl DemoChannels {
    /// Every public channel, and your private ones when asked: the joined ones from the store,
    /// then the others not joined.
    pub fn list(&self, store: &Store, private: bool) -> slack_api::Result<Vec<ChannelInfo>> {
        let convs = store.conversations().map_err(store_err)?;
        let mut out: Vec<ChannelInfo> = convs
            .iter()
            .filter(|c| c.kind == ConversationKind::Channel && (private || !c.is_private))
            .map(|c| info(&c.id, &c.name, c.is_private, true))
            .collect();
        for (id, name, _, _) in OTHERS {
            if !convs.iter().any(|c| c.id == id) {
                out.push(info(id, name, false, false));
            }
        }
        let joined: BTreeSet<&str> = convs.iter().map(|c| c.id.as_str()).collect();
        out.extend(
            extra()
                .filter(|(id, _)| !joined.contains(id.as_str()))
                .map(|(id, name)| info(&id, &name, false, false)),
        );
        Ok(out)
    }

    /// The archived channels that are not in the sidebar, the private ones only when asked.
    pub fn archived(&self, store: &Store, private: bool) -> slack_api::Result<Vec<ChannelInfo>> {
        let convs = store.conversations().map_err(store_err)?;
        Ok(ARCHIVED
            .iter()
            .filter(|c| private || !c.4)
            .filter(|c| !convs.iter().any(|mine| mine.id == c.0))
            .map(|c| info(c.0, c.1, c.4, false))
            .collect())
    }

    pub fn join(&self, store: &Store, channel: &str) -> slack_api::Result<ChannelInfo> {
        let convs = store.conversations().map_err(store_err)?;
        if let Some(c) = convs.iter().find(|c| c.id == channel) {
            return Ok(info(&c.id, &c.name, c.is_private, true));
        }
        let (id, name) = OTHERS
            .into_iter()
            .chain(JOINED)
            .map(|c| (c.0.to_string(), c.1.to_string()))
            .chain(ARCHIVED.map(|c| (c.0.to_string(), c.1.to_string())))
            .chain(extra())
            .find(|c| c.0 == channel)
            .ok_or_else(|| slack("channel_not_found"))?;
        let mut rec = conv(&id, &name, ConversationKind::Channel);
        rec.is_private = outside(&id).1;
        let private = rec.is_private;
        store.put_conversations(&[rec]).map_err(store_err)?;
        Ok(info(&id, &name, private, true))
    }

    pub fn leave(&self, store: &Store, channel: &str) -> slack_api::Result<()> {
        if channel == "CDEMOGEN" {
            return Err(slack("cant_leave_general"));
        }
        let mut convs = store.conversations().map_err(store_err)?;
        convs.retain(|c| c.id != channel);
        store.replace_conversations(&convs).map_err(store_err)
    }

    pub fn close(&self, store: &Store, channel: &str) -> slack_api::Result<()> {
        let convs = store.conversations().map_err(store_err)?;
        let dm = convs
            .into_iter()
            .find(|c| c.id == channel && c.kind != ConversationKind::Channel)
            .ok_or_else(|| slack("channel_not_found"))?;
        self.closed.lock().unwrap().insert(dm.id, dm.latest_ts);
        Ok(())
    }

    pub fn resume(&self, channel: &str) {
        self.closed.lock().unwrap().remove(channel);
    }

    /// DM or group DM `c` was not closed since its latest message.
    pub fn is_open(&self, c: &ConversationRecord) -> bool {
        self.closed.lock().unwrap().get(&c.id) != Some(&c.latest_ts)
    }

    pub fn create(
        &self,
        store: &Store,
        name: &str,
        private: bool,
    ) -> slack_api::Result<ChannelInfo> {
        let convs = store.conversations().map_err(store_err)?;
        let taken = convs.iter().any(|c| c.name == name)
            || OTHERS.iter().any(|c| c.1 == name)
            || MAIN.users.iter().any(|u| u.1 == name);
        if taken {
            return Err(slack("name_taken"));
        }
        let id = format!(
            "CDEMONEW{}",
            self.created.fetch_add(1, Ordering::Relaxed) + 1
        );
        let mut rec = conv(&id, name, ConversationKind::Channel);
        rec.is_private = private;
        store.put_conversations(&[rec]).map_err(store_err)?;
        Ok(info(&id, name, private, true))
    }

    /// The DM with one user or group DM with several, made when new.
    pub fn open(&self, store: &Store, users: &[String]) -> slack_api::Result<String> {
        let me = MAIN.self_id();
        let others: BTreeSet<&str> = users
            .iter()
            .map(String::as_str)
            .filter(|u| *u != me)
            .collect();
        if others.is_empty() {
            return Err(slack("not_enough_users"));
        }
        let convs = store.conversations().map_err(store_err)?;
        let single = others.len() == 1;
        let same = |c: &ConversationRecord| match c.kind {
            ConversationKind::Im => single && others.contains(c.dm_peer.as_deref().unwrap_or("")),
            ConversationKind::Mpim => {
                !single
                    && c.mpim_members
                        .iter()
                        .map(String::as_str)
                        .collect::<BTreeSet<_>>()
                        == others
            }
            ConversationKind::Channel => false,
        };
        if let Some(c) = convs.iter().find(|c| same(c)) {
            self.closed.lock().unwrap().remove(&c.id);
            return Ok(c.id.clone());
        }
        let n = self.created.fetch_add(1, Ordering::Relaxed) + 1;
        let rec = if single {
            let mut rec = conv(&format!("DDEMONEW{n}"), "", ConversationKind::Im);
            rec.dm_peer = others.first().map(|u| u.to_string());
            rec
        } else {
            let mut rec = conv(&format!("GDEMONEW{n}"), "", ConversationKind::Mpim);
            rec.mpim_members = others.iter().map(|u| u.to_string()).collect();
            rec
        };
        let id = rec.id.clone();
        store.put_conversations(&[rec]).map_err(store_err)?;
        Ok(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The browser has 14 channels (with #links and #app-controls), 5 to join; 15 people to
    /// message.
    #[test]
    fn main_demo_has_browsable_channels_and_people() {
        let data = crate::demo::build_for(crate::DemoWorkspace::Main);
        let store = Store::open_in_memory().unwrap();
        crate::demo::fill(&store, &data).unwrap();
        let list = DemoChannels::default().list(&store, false).unwrap();
        assert_eq!(list.len(), 14);
        assert_eq!(list.iter().filter(|c| !c.is_member).count(), 5);
        let people = data
            .users
            .iter()
            .filter(|u| !u.is_bot && !u.deleted && u.id != MAIN.self_id())
            .count();
        assert!(people >= 15, "{people}");
    }
}
