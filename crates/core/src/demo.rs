//! Generated demo workspaces behind [`DemoSource`] (D27). Deterministic: same data on every run.
//! The main one is here; the second lives in `demo_second`.

use crate::model::mentions;
use crate::realtime::Realtime;
use crate::source::{DemoWorkspace, SlackSource};
use crate::sync::Ctx;
use chrono::{TimeZone, Utc};
use chrono_tz::Tz;
use slack_api::{
    AuthTest, Conversation, ConversationCounts, Counts, Event, GatewayEvent, GatewaySender,
    HistoryPage, Message, OutFrame, Presence, Team,
};
use slack_store::{
    ConversationKind, ConversationRecord, FileRecord, MessageRecord, ReactionRecord, Store,
    ThumbRecord, UserRecord, WorkspaceRecord,
};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

/// (id, handle, real name, display name); the first is you.
pub(crate) type DemoUser = (&'static str, &'static str, &'static str, &'static str);
/// (emoji, who reacted)
pub(crate) type DemoReaction = (&'static str, &'static [&'static str]);

/// What sets one demo workspace apart.
pub(crate) struct Profile {
    pub team_id: &'static str,
    pub name: &'static str,
    /// Everyone, you first. User `n` of this list has avatar `demo:avatar-<avatar_base + n>`.
    pub users: &'static [DemoUser],
    pub avatar_base: usize,
    /// What simulated and generated messages say.
    pub texts: &'static [&'static str],
    pub reactions: &'static [DemoReaction],
    /// The gap between simulated events (D23).
    pub tick: Duration,
    /// Seeds the simulated event sequence.
    pub sim_seed: u64,
    /// Open at start, and where events go when nothing is open.
    pub open: &'static str,
    /// Where thread replies go when the open conversation has no thread.
    pub threads: &'static str,
    /// The one draft at start: (composer key, text).
    pub draft: Option<(&'static str, &'static str)>,
    /// Muted conversations, as userBoot lists them. Kept outside the generated data, so the
    /// pinned main demo stays as it is.
    pub muted: &'static [&'static str],
    /// Pinned messages, for `has:pin`: (conversation, top-level messages back from its newest,
    /// 1 being the newest). Kept outside the generated data, so the pinned main demo stays as
    /// it is.
    pub pins: &'static [(&'static str, usize)],
}

impl Profile {
    pub fn self_id(&self) -> &'static str {
        self.users[0].0
    }

    /// The generated team icon (`demo_media`).
    pub fn icon(&self) -> String {
        format!("demo:team-{}", self.team_id)
    }
}

pub(crate) const MAIN: Profile = Profile {
    team_id: "TDEMO",
    name: "Demo workspace",
    users: &USERS,
    avatar_base: 0,
    texts: TEXTS,
    reactions: REACTIONS,
    tick: Duration::from_secs(5),
    sim_seed: 0xD3_5EED,
    open: FIREHOSE,
    threads: GENERAL,
    draft: Some(DRAFT),
    // Unread with mentions: the row is not bold and keeps its badge.
    muted: &["CDEMORND"],
    pins: &[(GENERAL, 3), ("CDEMOENG", 1)],
};

/// The data of `w`.
pub(crate) fn build_for(w: DemoWorkspace) -> Data {
    match w {
        DemoWorkspace::Main => {
            let mut d = build();
            crate::demo_channels::extend(&mut d);
            d
        }
        DemoWorkspace::Second => crate::demo_second::build(),
    }
}

pub(crate) const FIREHOSE: &str = "CDEMOFIRE";
const FIREHOSE_COUNT: usize = 10_000;
/// The newest #firehose messages carry no reactions: the first screen stays as it was.
const FIREHOSE_PLAIN_TAIL: usize = 40;
const SELF: &str = "UDEMO0";

/// (id, handle, real name, display name)
const USERS: [DemoUser; 6] = [
    ("UDEMO0", "you", "You", ""),
    ("UDEMO1", "ada", "Ada Lovelace", "ada"),
    ("UDEMO2", "grace", "Grace Hopper", ""),
    ("UDEMO3", "linus", "", ""),
    ("UDEMO4", "margaret", "Margaret Hamilton", "maggie"),
    ("UDEMO5", "ken", "Ken Thompson", ""),
];

/// Between them every span kind: styles, code, links, mentions, emoji, entities.
const TEXTS: &[&str] = &[
    "Morning all :wave:",
    "*Deploy* finished for `api-gateway` &amp; `worker`",
    "_maybe_ we should ~revert~ wait for the logs",
    "See <https://example.com/runbooks/deploy|the runbook> and <https://example.com/status>",
    "<@UDEMO2> can you take a look? cc <#CDEMOENG>",
    "```\nfn main() {\n    println!(\"hello\");\n}\n```",
    "Agreed :+1: :thumbsup: :not_a_real_emoji: :tada:",
    "x &lt; y &amp;&amp; y &gt; z",
    "<@UNOBODY1> joined from another workspace",
    "Shipping it :rocket: *bold _bold italic_ done*",
    "Plain message with nothing special in it.",
    "This is a longer message so the list has rows that wrap across several lines. \
     It covers the release plan, the open questions about the cache, and who looks \
     at the flaky test on Monday.",
    "<!here> standup in 5 minutes",
    ":thumbsup::skin-tone-3: nice one <@UDEMO4>",
    "ok",
    "Logs: `grep -n error app.log | tail`",
];

/// (emoji, who reacted). `party_parrot` is a custom name: no unicode, drawn as text.
const REACTIONS: &[DemoReaction] = &[
    ("+1", &["UDEMO1", "UDEMO0", "UDEMO3"]),
    ("eyes", &["UDEMO2"]),
    ("tada", &["UDEMO4", "UDEMO5"]),
    ("party_parrot", &["UDEMO1"]),
    ("white_check_mark", &["UDEMO0"]),
    ("heart", &["UDEMO3", "UDEMO0"]),
];

/// Everything a demo workspace holds.
pub(crate) struct Data {
    pub profile: &'static Profile,
    pub convs: Vec<ConversationRecord>,
    pub users: Vec<UserRecord>,
    /// Every message, thread replies included.
    pub messages: Vec<MessageRecord>,
}

/// xorshift64*: deterministic and dependency free.
pub(crate) struct Rng(pub u64);

impl Rng {
    pub fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) % n
    }
}

/// `count` messages ending at `end` (unix seconds), oldest first. Authors run
/// in streaks; gaps are mostly seconds, sometimes minutes, rarely hours.
pub(crate) fn messages(
    texts: &[&str],
    channel: &str,
    count: usize,
    authors: &[&str],
    seed: u64,
    end: i64,
) -> Vec<MessageRecord> {
    let mut rng = Rng(seed);
    let mut t = end;
    let mut author = authors[0];
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        if rng.below(10) >= 6 {
            author = authors[rng.below(authors.len() as u64) as usize];
        }
        out.push(MessageRecord {
            channel: channel.to_string(),
            ts: format!("{t}.000100"),
            user: Some(author.to_string()),
            text: texts[rng.below(texts.len() as u64) as usize].to_string(),
            edited: rng.below(30) == 0,
            reply_count: if rng.below(40) == 0 {
                1 + rng.below(5) as u32
            } else {
                0
            },
            subtype: None,
            author_name: None,
            thread_ts: None,
            latest_reply: None,
            reactions: Vec::new(),
            files: Vec::new(),
        });
        t -= match rng.below(100) {
            0..80 => 10 + rng.below(50),
            80..98 => 60 + rng.below(240),
            _ => 1800 + rng.below(3600),
        } as i64;
    }
    out.reverse();
    out
}

pub(crate) fn conv(id: &str, name: &str, kind: ConversationKind) -> ConversationRecord {
    ConversationRecord {
        id: id.into(),
        name: name.into(),
        kind,
        is_private: kind != ConversationKind::Channel,
        unread: false,
        mentions: 0,
        latest_ts: None,
        dm_peer: None,
        mpim_members: Vec::new(),
        last_read: None,
    }
}

pub(crate) fn build() -> Data {
    use ConversationKind::*;
    let end = Utc
        .with_ymd_and_hms(2026, 12, 14, 16, 30, 0)
        .unwrap()
        .timestamp();
    let all: Vec<&str> = USERS.iter().map(|u| u.0).collect();

    let mut random = conv("CDEMORND", "random", Channel);
    random.unread = true;
    random.mentions = 3;
    let mut firehose = conv(FIREHOSE, "firehose", Channel);
    firehose.unread = true;
    let mut engineering = conv("CDEMOENG", "engineering", Channel);
    engineering.is_private = true;
    engineering.unread = true;
    let mut ada = conv("DDEMO1", "", Im);
    ada.dm_peer = Some("UDEMO1".into());
    ada.unread = true;
    ada.mentions = 1;
    let mut grace = conv("DDEMO2", "", Im);
    grace.dm_peer = Some("UDEMO2".into());
    let mut group = conv("GDEMO1", "mpdm-ada--linus--maggie-1", Mpim);
    group.mpim_members = vec!["UDEMO1".into(), "UDEMO3".into(), "UDEMO4".into()];

    // (conversation, message count, authors, seed, minutes before `end`)
    let plan: Vec<(ConversationRecord, usize, Vec<&str>, u64, i64)> = vec![
        (
            conv("CDEMOGEN", "general", Channel),
            GENERAL_COUNT,
            all.clone(),
            1,
            90,
        ),
        (random, 25, all.clone(), 2, 30),
        (
            conv(DESIGN, "design", Channel),
            DESIGN_COUNT,
            all.clone(),
            8,
            120,
        ),
        (firehose, FIREHOSE_COUNT, all.clone(), 3, 0),
        (engineering, 30, all.clone(), 4, 240),
        (ada, 12, vec!["UDEMO0", "UDEMO1"], 5, 5),
        (grace, 8, vec!["UDEMO2", "UDEMO0"], 6, 600),
        (
            group,
            15,
            vec!["UDEMO0", "UDEMO1", "UDEMO3", "UDEMO4"],
            7,
            60,
        ),
    ];
    let mut convs = Vec::with_capacity(plan.len());
    let mut all_msgs = Vec::new();
    for (mut c, count, authors, seed, before) in plan {
        let mut top = messages(TEXTS, &c.id, count, &authors, seed, end - before * 60);
        let plain_tail = if c.id == FIREHOSE {
            FIREHOSE_PLAIN_TAIL
        } else {
            0
        };
        let mut broadcast_in = None;
        if c.id == "CDEMOGEN" {
            // A thread with a reply also sent to the channel, and reactions in view.
            let n = top.len();
            top[n - 6].reply_count = 3;
            broadcast_in = Some(n - 6);
            top[n - 3].reactions = vec![
                reaction("+1", &["UDEMO1", SELF]),
                reaction("party_parrot", &["UDEMO2"]),
            ];
        }
        if c.id == FIREHOSE {
            // The default view shows a mention of you and a broadcast, beside the others'.
            let n = top.len();
            top[n - 4].text = format!("<@{SELF}> the deploy is waiting on your review");
            top[n - 2].text = "<!here> standup moved to 10:30".into();
        }
        if c.id == DESIGN {
            attach_files(&mut top);
            add_custom_emoji(&mut top);
        }
        let replies = decorate(&MAIN, &mut top, &authors, seed, plain_tail, broadcast_in);
        let back = match c.id.as_str() {
            FIREHOSE => 300,
            "CDEMOENG" => 6,
            "DDEMO1" => 3,
            _ => 4,
        };
        place(&mut c, &top, &replies, back, SELF);
        all_msgs.extend(top);
        all_msgs.extend(replies);
        convs.push(c);
    }
    Data {
        profile: &MAIN,
        convs,
        users: user_records(&MAIN),
        messages: all_msgs,
    }
}

/// Sets the read cursor of an unread `c` (`back` messages from the end, so the "New" divider
/// shows) and its latest ts.
pub(crate) fn place(
    c: &mut ConversationRecord,
    top: &[MessageRecord],
    replies: &[MessageRecord],
    back: usize,
    self_id: &str,
) {
    if c.unread {
        // The first unread message is someone else's: your own never shows the divider.
        let mut first = top.len() + 1 - back;
        while first > 1 && top[first].user.as_deref() == Some(self_id) {
            first -= 1;
        }
        c.last_read = Some(top[first - 1].ts.clone());
    }
    let shown = top.iter().chain(
        replies
            .iter()
            .filter(|r| r.subtype.as_deref() == Some(BROADCAST)),
    );
    c.latest_ts = shown
        .map(|m| m.ts.clone())
        .max_by_key(|ts| crate::view::ts_num(ts));
}

pub(crate) fn user_records(p: &Profile) -> Vec<UserRecord> {
    p.users
        .iter()
        .enumerate()
        .map(|(n, &(id, name, real, display))| UserRecord {
            id: id.into(),
            name: name.into(),
            real_name: real.into(),
            display_name: display.into(),
            avatar_url: Some(format!("demo:avatar-{}", p.avatar_base + n)),
            is_bot: false,
            deleted: false,
        })
        .collect()
}

pub(crate) const BROADCAST: &str = "thread_broadcast";
/// #design: image-heavy, for previews, file cards and the scroll bench (ruling 16).
const DESIGN: &str = "CDEMODSN";
const DESIGN_COUNT: usize = 300;
/// Demo images (`demo_media`): name and size in px.
const IMAGES: [(&str, u32, u32); 4] = [
    ("landscape", 720, 540),
    ("wide", 720, 405),
    ("portrait", 480, 640),
    ("square", 600, 600),
];

/// An image on every third message (cycling through [`IMAGES`]) and a PDF or zip on every
/// tenth. Downloads save generated bytes (`demo_media`).
fn attach_files(top: &mut [MessageRecord]) {
    for (i, m) in top.iter_mut().enumerate() {
        if i % 3 == 0 {
            let (kind, w, h) = IMAGES[(i / 3) % IMAGES.len()];
            let key = format!("demo:image-{kind}");
            let name = format!("{kind}-{i}.png");
            m.files.push(FileRecord {
                id: format!("FDEMO{i}I"),
                name: Some(name.clone()),
                title: Some(name),
                mimetype: Some("image/png".into()),
                filetype: Some("png".into()),
                size: Some(180_000 + 937 * i as u64),
                url_private: Some(key.clone()),
                url_private_download: Some(key.clone()),
                thumbs: vec![ThumbRecord {
                    size: 720,
                    url: key,
                    w: Some(w),
                    h: Some(h),
                }],
                original_w: Some(w),
                original_h: Some(h),
            });
        }
        if i % 10 == 0 {
            let (name, mime, filetype) = if (i / 10) % 2 == 0 {
                (
                    format!("Design spec v{}.pdf", i / 10),
                    "application/pdf",
                    "pdf",
                )
            } else {
                (format!("icons-{i}.zip"), "application/zip", "zip")
            };
            m.files.push(FileRecord {
                id: format!("FDEMO{i}F"),
                name: Some(name.clone()),
                title: Some(name.clone()),
                mimetype: Some(mime.into()),
                filetype: Some(filetype.into()),
                size: Some(1_250_000 + 40_000 * i as u64),
                url_private: Some(format!("demo:file-{name}")),
                url_private_download: Some(format!("demo:file-{name}")),
                ..FileRecord::default()
            });
        }
    }
}
/// The demo's custom emoji as `emoji.list` gives them: two images and an alias.
const EMOJI: [(&str, &str); 3] = [
    ("demo-dance", "demo:emoji-demo-dance"),
    ("demo-ship", "demo:emoji-demo-ship"),
    ("vibing", "alias:demo-dance"),
];

fn emoji_pairs() -> Vec<(String, String)> {
    EMOJI
        .iter()
        .map(|&(n, v)| (n.to_string(), v.to_string()))
        .collect()
}

/// Custom emoji in #design: text on every second message, reactions on every seventh.
fn add_custom_emoji(top: &mut [MessageRecord]) {
    for (i, m) in top.iter_mut().enumerate() {
        match i % 8 {
            1 | 5 => m.text = format!("{} :demo-dance:", m.text),
            3 => m.text = "shipped :demo-ship: and feeling :vibing:".into(),
            _ => {}
        }
        if i % 7 == 2 {
            m.reactions = vec![
                reaction("demo-dance", &["UDEMO1", SELF]),
                reaction("vibing", &["UDEMO2"]),
            ];
        }
    }
}

const GENERAL: &str = "CDEMOGEN";
/// The demo's one draft, so the sidebar shows its pencil: (composer key, text).
const DRAFT: (&str, &str) = (
    GENERAL,
    "Notes for Friday's demo: start with the scroll bench",
);
/// #general holds a few pages of history, so older pages load in the demo.
const GENERAL_COUNT: usize = 260;

pub(crate) fn reaction(name: &str, users: &[&str]) -> ReactionRecord {
    ReactionRecord {
        name: name.into(),
        count: users.len() as u32,
        users: users.iter().map(|u| u.to_string()).collect(),
    }
}

/// Adds reactions (none on the last `plain_tail` messages) and the replies of every message
/// with a reply count. The reply of thread `broadcast_in` numbered 2 is also sent to the
/// channel. Uses its own generator, so the messages stay as they were. Returns the replies.
pub(crate) fn decorate(
    p: &Profile,
    top: &mut [MessageRecord],
    authors: &[&str],
    seed: u64,
    plain_tail: usize,
    broadcast_in: Option<usize>,
) -> Vec<MessageRecord> {
    let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let decorated = top.len().saturating_sub(plain_tail);
    let mut replies = Vec::new();
    for (i, m) in top.iter_mut().enumerate() {
        if i < decorated && m.reactions.is_empty() && rng.below(6) == 0 {
            let first = rng.below(p.reactions.len() as u64) as usize;
            let n = 1 + rng.below(2) as usize;
            m.reactions = (0..n)
                .map(|k| p.reactions[(first + k) % p.reactions.len()])
                .map(|(name, users)| reaction(name, users))
                .collect();
        }
        if m.reply_count == 0 {
            continue;
        }
        m.thread_ts = Some(m.ts.clone());
        let secs: i64 = m.ts.split('.').next().unwrap().parse().unwrap();
        for k in 1..=m.reply_count as i64 {
            // Every second reply is yours.
            let author = if k % 2 == 0 {
                p.self_id()
            } else {
                authors[rng.below(authors.len() as u64) as usize]
            };
            let broadcast = broadcast_in == Some(i) && k == 2;
            replies.push(MessageRecord {
                channel: m.channel.clone(),
                // `.0001xx`: never the ts of a top-level message (`.000100`) or another reply.
                ts: format!("{}.{:06}", secs + 20 * k, 100 + k),
                user: Some(author.into()),
                text: p.texts[rng.below(p.texts.len() as u64) as usize].to_string(),
                edited: false,
                reply_count: 0,
                subtype: broadcast.then(|| BROADCAST.into()),
                author_name: None,
                thread_ts: Some(m.ts.clone()),
                latest_reply: None,
                reactions: Vec::new(),
                files: Vec::new(),
            });
        }
        m.latest_reply = replies.last().map(|r| r.ts.clone());
    }
    replies
}

/// Writes `data` into `store`, as a sync would have.
pub(crate) fn fill(store: &Store, data: &Data) -> slack_store::Result<()> {
    let p = data.profile;
    store.put_workspace(&WorkspaceRecord {
        team_id: p.team_id.into(),
        team_name: p.name.into(),
        team_url: format!("https://{}.slack.com/", p.team_id.to_lowercase()),
        self_user_id: p.self_id().into(),
        icon_url: Some(p.icon()),
    })?;
    store.replace_conversations(&data.convs)?;
    store.put_users(&data.users)?;
    store.replace_custom_emoji(&emoji_pairs())?;
    let mut by_channel: BTreeMap<&str, Vec<MessageRecord>> = BTreeMap::new();
    for m in &data.messages {
        by_channel.entry(&m.channel).or_default().push(m.clone());
    }
    for (channel, msgs) in by_channel {
        store.put_messages(channel, &msgs)?;
    }
    Ok(())
}

/// The demo's Slack: answers from its own in-memory store. Never touches the network.
pub(crate) struct DemoSource {
    p: &'static Profile,
    store: Mutex<Store>,
    /// The ts of the last message written here: each new one is later.
    last_ts: Mutex<(i64, u32)>,
    /// Simulated events every [`Profile::tick`] (D23).
    live: bool,
    sim: Mutex<Sim>,
    /// Reads search dates.
    tz: Tz,
    /// Pinned messages as (conversation, ts).
    pins: HashSet<(String, String)>,
    /// What search scans, built at the first search; every store write drops it.
    search_index: Mutex<Option<Arc<crate::demo_search::Index>>>,
    /// Range calls answer the `limit` messages closest to `latest` (or now) even when only
    /// `oldest` is set: the other order Slack may use, for tests.
    newest_first: bool,
    sections: crate::demo_sections::DemoSections,
    views: crate::demo_views::DemoViews,
    activity: crate::demo_activity::DemoActivity,
    saved: crate::demo_saved::DemoSaved,
    channels: crate::demo_channels::DemoChannels,
}

/// The simulated event sequence: seeded, so every run emits the same one.
struct Sim {
    /// Where events go: the realtime stream the core asked for.
    tx: Option<UnboundedSender<GatewayEvent>>,
    rng: Rng,
    step: usize,
    /// Messages in other conversations so far: every third mentions you or is in a DM.
    elsewhere: usize,
    /// Thread replies so far: every fourth is also sent to the channel.
    replies: usize,
    /// What the core sent over the "gateway"; drained at each tick.
    frames: Option<UnboundedReceiver<OutFrame>>,
    /// Each user's presence, by index in [`Profile::users`].
    presence: Vec<Presence>,
    /// The (conversation, user) announced as typing, who writes the next message there.
    planned: Option<(String, String)>,
}

/// How long before a message in the open conversation its author is shown typing.
const TYPING_LEAD: Duration = Duration::from_secs(2);

/// The demo's starting presence: you active, every second other user away. Kept outside the
/// generated data, so the pinned main demo stays as it is.
fn start_presence(p: &Profile) -> Vec<Presence> {
    (0..p.users.len())
        .map(|n| {
            if n > 0 && n % 2 == 0 {
                Presence::Away
            } else {
                Presence::Active
            }
        })
        .collect()
}

impl DemoSource {
    pub fn new(data: &Data, live: bool, tz: Tz) -> Self {
        let store = Store::open_in_memory().expect("in-memory SQLite");
        fill(&store, data).expect("demo data");
        DemoSource {
            p: data.profile,
            store: Mutex::new(store),
            last_ts: Mutex::new((0, 0)),
            live,
            sim: Mutex::new(Sim {
                tx: None,
                rng: Rng(data.profile.sim_seed),
                step: 0,
                elsewhere: 0,
                replies: 0,
                frames: None,
                presence: start_presence(data.profile),
                planned: None,
            }),
            tz,
            pins: crate::demo_search::pinned(data),
            search_index: Mutex::default(),
            newest_first: false,
            sections: crate::demo_sections::DemoSections::new(data.profile.team_id),
            views: Default::default(),
            activity: Default::default(),
            saved: Default::default(),
            channels: Default::default(),
        }
    }

    /// [`DemoSource::read`] for a call that changes the store.
    fn write<T>(&self, f: impl FnOnce(&Store) -> slack_store::Result<T>) -> slack_api::Result<T> {
        let r = self.read(f);
        *self.search_index.lock().unwrap() = None;
        r
    }

    fn read<T>(&self, f: impl FnOnce(&Store) -> slack_store::Result<T>) -> slack_api::Result<T> {
        f(&self.store.lock().unwrap()).map_err(|_| slack_api::Error::Slack {
            code: "demo_store".into(),
        })
    }

    /// Up to `limit` top-level messages before `before` (or the latest), newest first.
    fn page(
        &self,
        channel: &str,
        before: Option<&str>,
        limit: u32,
    ) -> slack_api::Result<HistoryPage> {
        self.read(|s| {
            let msgs = match before {
                Some(ts) => s.messages_before(channel, ts, limit as usize)?,
                None => s.latest_messages(channel, limit as usize)?,
            };
            let oldest = msgs.first().map(|m| m.ts.clone());
            let has_more = match &oldest {
                Some(ts) => !s.messages_before(channel, ts, 1)?.is_empty(),
                None => false,
            };
            Ok(HistoryPage {
                messages: msgs.into_iter().rev().map(api_message).collect(),
                has_more,
                next_cursor: oldest.filter(|_| has_more),
            })
        })
    }

    /// [`SlackSource::history_range`] over every top-level message of `channel`.
    fn range(
        &self,
        channel: &str,
        oldest: Option<&str>,
        latest: Option<&str>,
        inclusive: bool,
        limit: u32,
    ) -> slack_api::Result<HistoryPage> {
        let all = self.read(|s| s.latest_messages(channel, usize::MAX))?;
        let page = range_page(
            all,
            oldest,
            latest,
            inclusive,
            limit as usize,
            self.newest_first,
        );
        Ok(HistoryPage {
            messages: page.0.into_iter().rev().map(api_message).collect(),
            has_more: page.1,
            next_cursor: None,
        })
    }

    fn convs(&self) -> slack_api::Result<Vec<ConversationRecord>> {
        self.read(Store::conversations)
    }

    /// A ts for a new message: now, and later than any message written before.
    fn next_ts(&self) -> String {
        let now = Utc::now();
        let mut last = self.last_ts.lock().unwrap();
        let now = (now.timestamp(), now.timestamp_subsec_micros());
        *last = if now > *last {
            now
        } else if last.1 < 999_999 {
            (last.0, last.1 + 1)
        } else {
            (last.0 + 1, 0)
        };
        format!("{}.{:06}", last.0, last.1)
    }

    /// Changes message `ts` of `channel` in the demo store.
    fn change(
        &self,
        channel: &str,
        ts: &str,
        f: impl FnOnce(&mut MessageRecord),
    ) -> slack_api::Result<()> {
        let found = self.read(|s| s.thread_messages(channel, ts))?;
        let mut m =
            found
                .into_iter()
                .find(|m| m.ts == ts)
                .ok_or_else(|| slack_api::Error::Slack {
                    code: "message_not_found".into(),
                })?;
        f(&mut m);
        self.write(|s| s.put_messages(channel, &[m]))
    }
}

impl DemoSource {
    /// A reply `ts` joins the thread of `root`.
    fn add_reply(&self, channel: &str, root: &str, ts: &str) -> slack_api::Result<()> {
        self.change(channel, root, |p| {
            p.reply_count += 1;
            p.thread_ts = Some(root.into());
            p.latest_reply = Some(ts.into());
        })
    }

    /// Emits the next simulated event, `open` being the open conversation. The event goes to
    /// the realtime stream, the same way a gateway event does; the demo store takes it too, so
    /// a refetch agrees. Nothing happens before the core asked for the stream.
    fn tick(&self, open: Option<&str>) {
        let mut sim = self.sim.lock().unwrap();
        let Some(tx) = sim.tx.clone() else { return };
        if let Some(frames) = sim.frames.as_mut() {
            while frames.try_recv().is_ok() {}
        }
        let all = self.convs().unwrap_or_default();
        let open = open
            .filter(|o| all.iter().any(|c| c.id == *o))
            .unwrap_or(self.p.open);
        // The channels `demo_channels` adds stay out of the pools: the sequence stays as it was.
        let convs: Vec<ConversationRecord> = all
            .iter()
            .filter(|c| !crate::demo_channels::added(&c.id))
            .cloned()
            .collect();
        let step = sim.step;
        sim.step += 1;
        // Someone's presence flips, each other user in turn.
        let who = 1 + step % (self.p.users.len() - 1);
        let flipped = match sim.presence[who] {
            Presence::Active => Presence::Away,
            Presence::Away => Presence::Active,
        };
        sim.presence[who] = flipped;
        let _ = tx.send(GatewayEvent::Event(Event::PresenceChange {
            users: vec![self.p.users[who].0.into()],
            presence: flipped,
        }));
        let event = match step % 5 {
            0 => self.elsewhere(&mut sim, &convs, open),
            2 => self.reaction(&mut sim, open),
            3 => self.edit(&mut sim, open),
            4 => self.thread_reply(&mut sim, &convs, open),
            _ => None,
        };
        // A step with nothing to act on (no message to edit) falls back to a plain message, in
        // the conversation its author was shown typing in, even when another opened since.
        let target = sim
            .planned
            .as_ref()
            .map_or(open, |p| p.0.as_str())
            .to_owned();
        let event = event.or_else(|| {
            let conv = all.iter().find(|c| c.id == target)?;
            self.new_message(&mut sim, conv, None, None)
        });
        sim.planned = None;
        if let Some(e) = event {
            let _ = tx.send(GatewayEvent::Event(e));
        }
    }

    /// Live only, [`TYPING_LEAD`] before a tick: when that tick writes a message in the open
    /// conversation, its author starts typing there now.
    fn typing_ahead(&self, open: Option<&str>) {
        let mut sim = self.sim.lock().unwrap();
        sim.planned = None;
        let Some(tx) = sim.tx.clone() else { return };
        // The step whose event is a plain message in the open conversation.
        if sim.step % 5 != 1 {
            return;
        }
        let convs = self.convs().unwrap_or_default();
        let open = open
            .filter(|o| convs.iter().any(|c| c.id == *o))
            .unwrap_or(self.p.open);
        let Some(conv) = convs.iter().find(|c| c.id == open) else {
            return;
        };
        let user = self.other_user(&mut sim.rng, conv);
        sim.planned = Some((conv.id.clone(), user.clone()));
        let _ = tx.send(GatewayEvent::Event(Event::UserTyping {
            channel: conv.id.clone(),
            user,
            thread_ts: None,
        }));
    }

    /// A message in a conversation that is not open: every third mentions you or is in a DM.
    fn elsewhere(&self, sim: &mut Sim, convs: &[ConversationRecord], open: &str) -> Option<Event> {
        let n = sim.elsewhere;
        sim.elsewhere += 1;
        let others = || convs.iter().filter(|c| c.id != open);
        let (kind, mention) = match (n % 3, (n / 3) % 2) {
            (2, 1) => (ConversationKind::Im, false),
            (2, _) => (ConversationKind::Channel, true),
            _ => (ConversationKind::Channel, false),
        };
        let pool: Vec<_> = others().filter(|c| c.kind == kind).collect();
        let pool = if pool.is_empty() {
            others().collect()
        } else {
            pool
        };
        let conv = *pool.get(sim.rng.below(pool.len().max(1) as u64) as usize)?;
        let text = self.pool_text(&mut sim.rng);
        let text = if mention {
            format!("<@{}> {text}", self.p.self_id())
        } else {
            text
        };
        self.new_message(sim, conv, Some(text), None)
    }

    /// A message by someone else in `conv`, or a reply when `thread` is `(root, broadcast)`.
    fn new_message(
        &self,
        sim: &mut Sim,
        conv: &ConversationRecord,
        text: Option<String>,
        thread: Option<(&str, bool)>,
    ) -> Option<Event> {
        let user = match sim.planned.take() {
            Some((c, u)) if c == conv.id && thread.is_none() => u,
            _ => self.other_user(&mut sim.rng, conv),
        };
        let rec = MessageRecord {
            channel: conv.id.clone(),
            ts: self.next_ts(),
            user: Some(user),
            text: text.unwrap_or_else(|| self.pool_text(&mut sim.rng)),
            edited: false,
            reply_count: 0,
            subtype: thread.filter(|t| t.1).map(|_| BROADCAST.into()),
            author_name: None,
            thread_ts: thread.map(|t| t.0.into()),
            latest_reply: None,
            reactions: Vec::new(),
            files: Vec::new(),
        };
        self.write(|s| s.put_messages(&conv.id, std::slice::from_ref(&rec)))
            .ok()?;
        if let Some((root, _)) = thread {
            self.add_reply(&conv.id, root, &rec.ts).ok()?;
        }
        // The sidebar counts it as the core does (D8), unless it is only in a thread.
        if thread.is_none_or(|t| t.1) {
            let mut c = conv.clone();
            c.latest_ts = Some(rec.ts.clone());
            c.unread = true;
            if c.kind != ConversationKind::Channel || mentions(&rec.text, self.p.self_id()) {
                c.mentions += 1;
            }
            self.write(|s| s.put_conversations(&[c])).ok()?;
        }
        Some(Event::Message {
            channel: conv.id.clone(),
            message: api_message(rec),
        })
    }

    /// Some of the newest top-level messages of `channel`.
    fn recent(&self, channel: &str) -> Vec<MessageRecord> {
        self.read(|s| s.latest_messages(channel, 8))
            .unwrap_or_default()
    }

    /// A reaction by another user on a recent message of the open conversation.
    fn reaction(&self, sim: &mut Sim, open: &str) -> Option<Event> {
        let recent = self.recent(open);
        let m = recent.get(sim.rng.below(recent.len().max(1) as u64) as usize)?;
        let reactions = self.p.reactions;
        let name = reactions[sim.rng.below(reactions.len() as u64) as usize].0;
        let had: &[String] = m
            .reactions
            .iter()
            .find(|r| r.name == name)
            .map_or(&[], |r| &r.users);
        let users = self.p.users;
        let others = users.len() - 1;
        let first = sim.rng.below(others as u64) as usize;
        let user = (0..others)
            .map(|k| users[1 + (first + k) % others].0)
            .find(|u| !had.iter().any(|h| h == u))?;
        self.change(open, &m.ts, |m| {
            match m.reactions.iter_mut().find(|r| r.name == name) {
                Some(r) => {
                    r.users.push(user.into());
                    r.count += 1;
                }
                None => m.reactions.push(reaction(name, &[user])),
            }
        })
        .ok()?;
        Some(Event::ReactionAdded {
            channel: open.into(),
            ts: m.ts.clone(),
            name: name.into(),
            user: user.into(),
        })
    }

    /// Someone else edits their message in the open conversation.
    fn edit(&self, sim: &mut Sim, open: &str) -> Option<Event> {
        let theirs: Vec<_> = self
            .recent(open)
            .into_iter()
            .filter(|m| m.user.as_deref().is_some_and(|u| u != self.p.self_id()))
            .collect();
        let mut m = theirs
            .get(sim.rng.below(theirs.len().max(1) as u64) as usize)?
            .clone();
        let old = m.text.clone();
        while m.text == old {
            m.text = self.pool_text(&mut sim.rng);
        }
        m.edited = true;
        self.write(|s| s.put_messages(open, std::slice::from_ref(&m)))
            .ok()?;
        Some(Event::MessageChanged {
            channel: open.into(),
            message: api_message(m),
        })
    }

    /// A reply by someone else in a demo thread, of the open conversation or else
    /// [`Profile::threads`].
    /// Every fourth is also sent to the channel.
    fn thread_reply(
        &self,
        sim: &mut Sim,
        convs: &[ConversationRecord],
        open: &str,
    ) -> Option<Event> {
        let parents = |channel: &str| -> Vec<MessageRecord> {
            self.read(|s| s.latest_messages(channel, 400))
                .unwrap_or_default()
                .into_iter()
                .filter(|m| m.reply_count > 0)
                .collect()
        };
        let mut channel = open;
        let mut found = parents(channel);
        if found.is_empty() {
            channel = self.p.threads;
            found = parents(channel);
        }
        let root = found.get(sim.rng.below(found.len().max(1) as u64) as usize)?;
        let conv = convs.iter().find(|c| c.id == channel)?;
        let broadcast = sim.replies % 4 == 3;
        sim.replies += 1;
        self.new_message(sim, conv, None, Some((&root.ts, broadcast)))
    }

    /// A text from the workspace's pool.
    fn pool_text(&self, rng: &mut Rng) -> String {
        self.p.texts[rng.below(self.p.texts.len() as u64) as usize].to_string()
    }

    /// A demo user other than you who can write in `conv`.
    fn other_user(&self, rng: &mut Rng, conv: &ConversationRecord) -> String {
        let who: Vec<&str> = match (&conv.dm_peer, conv.kind) {
            (Some(peer), _) => vec![peer.as_str()],
            (None, ConversationKind::Mpim) => {
                conv.mpim_members.iter().map(String::as_str).collect()
            }
            _ => self.p.users[1..].iter().map(|u| u.0).collect(),
        };
        who[rng.below(who.len() as u64) as usize].to_string()
    }
}

/// Emits a simulated event every [`SlackSource::demo_tick_every`] until the user signs out.
pub(crate) async fn ticker<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>) {
    let mut stop = ctx.stop.subscribe();
    let every = ctx.source.demo_tick_every();
    let lead = TYPING_LEAD.min(every / 2);
    loop {
        tokio::select! {
            _ = tokio::time::sleep(every - lead) => {}
            _ = stop.wait_for(|s| *s) => return,
        }
        let open = ctx.model.lock().unwrap().selected.clone();
        ctx.source.demo_typing(open.as_deref());
        tokio::select! {
            _ = tokio::time::sleep(lead) => {}
            _ = stop.wait_for(|s| *s) => return,
        }
        let open = ctx.model.lock().unwrap().selected.clone();
        ctx.source.demo_tick(open.as_deref());
    }
}

pub(crate) fn api_message(m: MessageRecord) -> Message {
    Message {
        ts: m.ts,
        user: m.user,
        text: m.text,
        edited: m.edited,
        reply_count: m.reply_count,
        thread_ts: m.thread_ts,
        latest_reply: m.latest_reply,
        subtype: m.subtype,
        bot_id: None,
        username: m.author_name,
        reactions: m
            .reactions
            .into_iter()
            .map(|r| slack_api::Reaction {
                name: r.name,
                count: r.count,
                users: r.users,
            })
            .collect(),
        files: Some(m.files.into_iter().map(api_file).collect()),
    }
}

pub(crate) fn api_file(f: FileRecord) -> slack_api::File {
    let thumb = |size: u32| f.thumbs.iter().find(|t| t.size == size).cloned();
    let (t360, t480, t720) = (thumb(360), thumb(480), thumb(720));
    slack_api::File {
        thumb_360_w: t360.as_ref().and_then(|t| t.w),
        thumb_360_h: t360.as_ref().and_then(|t| t.h),
        thumb_360: t360.map(|t| t.url),
        thumb_480_w: t480.as_ref().and_then(|t| t.w),
        thumb_480_h: t480.as_ref().and_then(|t| t.h),
        thumb_480: t480.map(|t| t.url),
        thumb_720_w: t720.as_ref().and_then(|t| t.w),
        thumb_720_h: t720.as_ref().and_then(|t| t.h),
        thumb_720: t720.map(|t| t.url),
        id: f.id,
        name: f.name,
        title: f.title,
        mimetype: f.mimetype,
        filetype: f.filetype,
        size: f.size,
        url_private: f.url_private,
        url_private_download: f.url_private_download,
        original_w: f.original_w,
        original_h: f.original_h,
    }
}

fn api_user(u: UserRecord) -> slack_api::User {
    let some = |s: String| Some(s).filter(|s| !s.is_empty());
    slack_api::User {
        id: u.id,
        name: u.name,
        real_name: some(u.real_name),
        display_name: some(u.display_name),
        is_bot: u.is_bot,
        deleted: u.deleted,
        avatar_url: u.avatar_url,
    }
}

fn api_conv(c: ConversationRecord, self_id: &str) -> Conversation {
    let kind = match c.kind {
        ConversationKind::Channel => slack_api::ConversationKind::Channel,
        ConversationKind::Im => slack_api::ConversationKind::Im,
        ConversationKind::Mpim => slack_api::ConversationKind::Mpim,
    };
    let mut members = c.mpim_members;
    if kind == slack_api::ConversationKind::Mpim {
        members.push(self_id.into());
    }
    Conversation {
        id: c.id,
        name: c.name,
        kind,
        is_private: c.is_private,
        is_archived: false,
        is_member: true,
        is_open: Some(true),
        user: c.dm_peer,
        members,
        latest: c.latest_ts,
        last_read: c.last_read,
    }
}

/// Writes apply to the demo store only (D23): nothing leaves the process.
impl SlackSource for DemoSource {
    fn realtime(&self, _team_id: &str) -> Option<Realtime> {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        // Connected at once: no "Connecting" banner.
        let _ = tx.send(GatewayEvent::Connected);
        let (sender, frames) = GatewaySender::recording();
        let mut sim = self.sim.lock().unwrap();
        // Everyone's presence, sent up front as Slack answers the `presence_query` (the demo
        // drops outgoing frames, so it cannot wait for the query).
        for p in [Presence::Active, Presence::Away] {
            let users = self
                .p
                .users
                .iter()
                .zip(&sim.presence)
                .filter(|(_, q)| **q == p)
                .map(|(u, _)| u.0.to_string())
                .collect();
            let _ = tx.send(GatewayEvent::Event(Event::PresenceChange {
                users,
                presence: p,
            }));
        }
        sim.tx = Some(tx);
        sim.frames = Some(frames);
        Some(Realtime::from_channel(rx).with_sender(sender))
    }

    fn demo_live(&self) -> bool {
        self.live
    }

    fn demo_tick(&self, open: Option<&str>) {
        self.tick(open);
    }

    fn demo_typing(&self, open: Option<&str>) {
        self.typing_ahead(open);
    }

    fn demo_tick_every(&self) -> Duration {
        self.p.tick
    }

    async fn channel_sections(
        &self,
        _: Option<&str>,
    ) -> slack_api::Result<slack_api::SectionsPage> {
        Ok(self.sections.page())
    }
    async fn create_section(&self, name: &str) -> slack_api::Result<String> {
        Ok(self.sections.create(name))
    }
    async fn rename_section(&self, id: &str, name: &str, _: &str) -> slack_api::Result<()> {
        self.sections.rename(id, name);
        Ok(())
    }
    async fn delete_section(&self, id: &str) -> slack_api::Result<()> {
        self.sections.delete(id);
        Ok(())
    }
    async fn move_channels(
        &self,
        insert: &[(String, Vec<String>)],
        remove: &[(String, Vec<String>)],
    ) -> slack_api::Result<()> {
        self.sections.move_channels(insert, remove);
        Ok(())
    }
    async fn prefs_set(&self, _: &str, _: &str) -> slack_api::Result<()> {
        Ok(())
    }
    async fn threads_view(
        &self,
        current_ts: Option<&str>,
        _: u32,
    ) -> slack_api::Result<slack_api::ThreadsView> {
        self.read(|s| self.views.threads(s, current_ts))
    }
    async fn thread_mark(
        &self,
        _: &str,
        thread_ts: &str,
        _: &str,
        read: bool,
    ) -> slack_api::Result<()> {
        self.views.mark(thread_ts, read);
        Ok(())
    }
    async fn activity_feed(
        &self,
        types: &[&str],
        cursor: Option<&str>,
        _: u32,
    ) -> slack_api::Result<slack_api::ActivityPage> {
        let u = self.p.users;
        let people = crate::demo_activity::People {
            me: self.p.self_id(),
            reactors: [u[1 % u.len()].0, u[2 % u.len()].0],
        };
        self.read(|s| self.activity.feed(s, &people, types, cursor))
    }
    async fn activity_mark(
        &self,
        entries: &[slack_api::ActivityEntry],
        read: bool,
    ) -> slack_api::Result<()> {
        self.activity.mark(entries, read);
        Ok(())
    }
    async fn messages_list(
        &self,
        ids: &[(String, Vec<String>)],
    ) -> slack_api::Result<HashMap<String, Vec<Message>>> {
        self.read(|s| crate::demo_activity::messages(s, ids, api_message))
    }
    async fn saved_list(&self, _: Option<&str>) -> slack_api::Result<slack_api::SavedPage> {
        self.read(|s| self.saved.list(s, self.p.self_id(), self.tz))
    }
    async fn saved_add(
        &self,
        channel: &str,
        ts: &str,
        due: Option<i64>,
    ) -> slack_api::Result<slack_api::SavedItem> {
        let me = self.p.self_id();
        self.read(|s| self.saved.add(s, me, self.tz, channel, ts, due))
    }
    async fn saved_update(
        &self,
        channel: &str,
        ts: &str,
        update: slack_api::SavedUpdate,
    ) -> slack_api::Result<()> {
        let me = self.p.self_id();
        self.read(|s| self.saved.update(s, me, self.tz, channel, ts, Some(update)))
    }
    async fn saved_delete(&self, channel: &str, ts: &str) -> slack_api::Result<()> {
        let me = self.p.self_id();
        self.read(|s| self.saved.update(s, me, self.tz, channel, ts, None))
    }
    async fn conversations_list(
        &self,
        _: Option<&str>,
        _: u32,
    ) -> slack_api::Result<slack_api::ChannelsPage> {
        let channels = self.channels.list(&self.store.lock().unwrap())?;
        Ok(slack_api::ChannelsPage {
            channels,
            next_cursor: None,
        })
    }
    async fn join(&self, channel: &str) -> slack_api::Result<slack_api::ChannelInfo> {
        self.channels.join(&self.store.lock().unwrap(), channel)
    }
    async fn leave(&self, channel: &str) -> slack_api::Result<()> {
        self.channels.leave(&self.store.lock().unwrap(), channel)
    }
    async fn create_channel(
        &self,
        name: &str,
        private: bool,
    ) -> slack_api::Result<slack_api::ChannelInfo> {
        self.channels
            .create(&self.store.lock().unwrap(), name, private)
    }
    async fn open_conversation(&self, users: &[String]) -> slack_api::Result<String> {
        self.channels.open(&self.store.lock().unwrap(), users)
    }
    async fn files_list(&self, _: u32, _: u32) -> slack_api::Result<slack_api::FilesPage> {
        self.read(|s| crate::demo_saved::files(s, api_file))
    }

    async fn search(&self, api_query: &str, page: u32) -> slack_api::Result<slack_api::SearchPage> {
        let cached = self.search_index.lock().unwrap().clone();
        let index = match cached {
            Some(index) => index,
            None => {
                let index = Arc::new(self.read(|s| crate::demo_search::Index::build(s, self.p))?);
                *self.search_index.lock().unwrap() = Some(index.clone());
                index
            }
        };
        Ok(crate::demo_search::search(
            &index, &self.pins, api_query, page, self.tz,
        ))
    }

    async fn emoji_list(&self) -> slack_api::Result<slack_api::EmojiList> {
        Ok(slack_api::EmojiList {
            emoji: emoji_pairs()
                .into_iter()
                .map(|(n, v)| (n, v.into()))
                .collect(),
        })
    }

    async fn get_media(
        &self,
        url: &str,
        _max_bytes: usize,
    ) -> Result<slack_api::Media, slack_api::MediaError> {
        let (bytes, content_type) =
            crate::demo_media::generate(url).ok_or(slack_api::MediaError::Status(404))?;
        Ok(slack_api::Media {
            bytes,
            content_type: Some(content_type.into()),
        })
    }

    async fn post_message(
        &self,
        channel: &str,
        text: &str,
        thread_ts: Option<&str>,
        reply_broadcast: bool,
    ) -> slack_api::Result<Message> {
        let rec = MessageRecord {
            channel: channel.into(),
            ts: self.next_ts(),
            user: Some(self.p.self_id().into()),
            text: text.into(),
            edited: false,
            reply_count: 0,
            subtype: (thread_ts.is_some() && reply_broadcast).then(|| BROADCAST.into()),
            author_name: None,
            thread_ts: thread_ts.map(Into::into),
            latest_reply: None,
            reactions: Vec::new(),
            files: Vec::new(),
        };
        self.write(|s| s.put_messages(channel, std::slice::from_ref(&rec)))?;
        if let Some(root) = thread_ts {
            self.add_reply(channel, root, &rec.ts)?;
        }
        Ok(api_message(rec))
    }

    async fn update_message(&self, channel: &str, ts: &str, text: &str) -> slack_api::Result<()> {
        self.change(channel, ts, |m| {
            m.text = text.into();
            m.edited = true;
        })
    }

    async fn delete_message(&self, channel: &str, ts: &str) -> slack_api::Result<()> {
        self.write(|s| s.delete_message(channel, ts))
    }

    async fn mark(&self, channel: &str, ts: &str) -> slack_api::Result<()> {
        let Some(mut c) = self.convs()?.into_iter().find(|c| c.id == channel) else {
            return Err(slack_api::Error::Slack {
                code: "channel_not_found".into(),
            });
        };
        c.unread = false;
        c.mentions = 0;
        c.last_read = Some(ts.into());
        self.write(|s| s.put_conversations(&[c]))
    }

    async fn add_reaction(&self, channel: &str, ts: &str, name: &str) -> slack_api::Result<()> {
        let me = self.p.self_id();
        self.change(channel, ts, |m| {
            match m.reactions.iter_mut().find(|r| r.name == name) {
                Some(r) if r.users.iter().any(|u| u == me) => {}
                Some(r) => {
                    r.users.push(me.into());
                    r.count += 1;
                }
                None => m.reactions.push(reaction(name, &[me])),
            }
        })
    }

    async fn remove_reaction(&self, channel: &str, ts: &str, name: &str) -> slack_api::Result<()> {
        let me = self.p.self_id();
        self.change(channel, ts, |m| {
            if let Some(r) = m.reactions.iter_mut().find(|r| r.name == name)
                && let Some(i) = r.users.iter().position(|u| u == me)
            {
                r.users.remove(i);
                r.count = r.count.saturating_sub(1);
            }
            m.reactions.retain(|r| r.count > 0);
        })
    }

    async fn auth_test(&self) -> slack_api::Result<AuthTest> {
        Ok(AuthTest {
            user_id: self.p.self_id().into(),
            team_id: self.p.team_id.into(),
            team: self.p.name.into(),
            // Not a Slack host: sync keeps no API base for it.
            url: "https://demo.invalid/".parse().expect("demo url"),
            user: Some("you".into()),
        })
    }

    async fn user_boot(&self) -> slack_api::Result<slack_api::UserBoot> {
        let me = self.read(|s| s.users(&[self.p.self_id().to_string()]))?;
        let me = me
            .into_iter()
            .next()
            .map(api_user)
            .ok_or(slack_api::Error::InvalidAuth)?;
        let mut boot = slack_api::UserBoot {
            self_user: me,
            team: Team {
                id: self.p.team_id.into(),
                name: self.p.name.into(),
                domain: None,
                url: None,
                icon: Some(self.p.icon()),
            },
            channels: Vec::new(),
            ims: Vec::new(),
            mpims: Vec::new(),
            is_open: Vec::new(),
            muted: [(
                "muted_channels".to_string(),
                self.p.muted.iter().map(|id| id.to_string()).collect(),
            )]
            .into(),
            channel_sort: None,
        };
        for c in self
            .convs()?
            .into_iter()
            .map(|c| api_conv(c, self.p.self_id()))
        {
            match c.kind {
                slack_api::ConversationKind::Channel => boot.channels.push(c),
                slack_api::ConversationKind::Im => {
                    boot.is_open.push(c.id.clone());
                    boot.ims.push(c)
                }
                slack_api::ConversationKind::Mpim => {
                    boot.is_open.push(c.id.clone());
                    boot.mpims.push(c)
                }
            }
        }
        Ok(boot)
    }

    async fn counts(&self) -> slack_api::Result<Counts> {
        let mut counts = Counts {
            channels: Vec::new(),
            mpims: Vec::new(),
            ims: Vec::new(),
            threads: Default::default(),
        };
        for c in self.convs()? {
            let n = ConversationCounts {
                id: c.id,
                has_unreads: c.unread,
                mention_count: c.mentions,
                latest: c.latest_ts,
                last_read: c.last_read,
            };
            match c.kind {
                ConversationKind::Channel => counts.channels.push(n),
                ConversationKind::Im => counts.ims.push(n),
                ConversationKind::Mpim => counts.mpims.push(n),
            }
        }
        Ok(counts)
    }

    async fn conversation_history(
        &self,
        channel: &str,
        limit: u32,
        cursor: Option<&str>,
    ) -> slack_api::Result<HistoryPage> {
        // The cursor is the oldest ts of the page before.
        self.page(channel, cursor, limit)
    }

    async fn user_info(&self, user: &str) -> slack_api::Result<slack_api::User> {
        let found = self.read(|s| s.users(&[user.to_string()]))?;
        found
            .into_iter()
            .next()
            .map(api_user)
            .ok_or_else(|| slack_api::Error::Slack {
                code: "user_not_found".into(),
            })
    }

    async fn history_range(
        &self,
        channel: &str,
        oldest: Option<&str>,
        latest: Option<&str>,
        inclusive: bool,
        limit: u32,
    ) -> slack_api::Result<HistoryPage> {
        match (oldest, latest, inclusive) {
            // Older pages, the common case: no full scan.
            (None, Some(latest), false) => self.page(channel, Some(latest), limit),
            _ => self.range(channel, oldest, latest, inclusive, limit),
        }
    }

    async fn replies(
        &self,
        channel: &str,
        ts: &str,
        limit: u32,
        cursor: Option<&str>,
    ) -> slack_api::Result<HistoryPage> {
        let mut all = self.read(|s| s.thread_messages(channel, ts))?;
        let Some(at) = all.iter().position(|m| m.ts == ts) else {
            return Err(slack_api::Error::Slack {
                code: "thread_not_found".into(),
            });
        };
        let parent = all.remove(at);
        // The cursor is the index of the first reply of the page.
        let from: usize = cursor
            .and_then(|c| c.parse().ok())
            .unwrap_or(0)
            .min(all.len());
        let to = (from + limit.max(1) as usize).min(all.len());
        let has_more = to < all.len();
        let page = all.drain(from..to);
        Ok(HistoryPage {
            messages: std::iter::once(parent)
                .chain(page)
                .map(api_message)
                .collect(),
            has_more,
            next_cursor: has_more.then(|| to.to_string()),
        })
    }
}

/// The part of `all` (oldest first) a `conversations.history` range call returns, oldest
/// first, and whether more lie beyond it: the `limit` closest to `latest` when it is set, else
/// the `limit` closest to `oldest`. `newest_first`: always the `limit` closest to `latest` (or
/// the newest).
fn range_page(
    all: Vec<MessageRecord>,
    oldest: Option<&str>,
    latest: Option<&str>,
    inclusive: bool,
    limit: usize,
    newest_first: bool,
) -> (Vec<MessageRecord>, bool) {
    use crate::view::ts_num;
    let after = |m: &MessageRecord, b: &str| {
        let (m, b) = (ts_num(&m.ts), ts_num(b));
        m > b || (inclusive && m == b)
    };
    let before = |m: &MessageRecord, b: &str| {
        let (m, b) = (ts_num(&m.ts), ts_num(b));
        m < b || (inclusive && m == b)
    };
    let mut inside: Vec<MessageRecord> = all
        .into_iter()
        .filter(|m| oldest.is_none_or(|o| after(m, o)) && latest.is_none_or(|l| before(m, l)))
        .collect();
    let more = inside.len() > limit;
    if newest_first || latest.is_some() || oldest.is_none() {
        inside.drain(..inside.len().saturating_sub(limit));
    } else {
        inside.truncate(limit);
    }
    (inside, more)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// FNV-1a: a stable digest of the generated data.
    fn digest(s: &str) -> u64 {
        s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
            (h ^ b as u64).wrapping_mul(0x0100_0000_01b3)
        })
    }

    /// Snaps and the scroll bench depend on the main demo's data and ids staying as they are.
    /// Phase 5 channels and people come after `build` (`demo_channels`).
    /// (T8 gave #firehose one mention of you, near its end and one `@here`, so the default view shows every mention kind.)
    #[test]
    fn main_demo_unchanged() {
        let d = build();
        assert_eq!(d.convs.len(), 8);
        assert_eq!(d.users.len(), 6);
        assert_eq!(d.messages.len(), 11_454);
        let all = format!("{:?}{:?}{:?}", d.convs, d.users, d.messages);
        // Phase 5 T7 added `is_bot` and `deleted` to users: the data itself did not change.
        assert_eq!(digest(&all), 17_229_001_692_883_006_014);
    }

    /// Each demo workspace mutes a conversation with unreads, and its sidebar row shows it.
    #[tokio::test(start_paused = true)]
    async fn demo_has_a_muted_channel() {
        for w in [DemoWorkspace::Main, DemoWorkspace::Second] {
            let d = build_for(w);
            assert!(!d.profile.muted.is_empty());
            for id in d.profile.muted {
                let c = d
                    .convs
                    .iter()
                    .find(|c| c.id == *id)
                    .expect("muted conversation");
                assert!(c.unread, "{id} has unreads");
            }
            let core = crate::Core::start_demo_in_runtime(false, w, chrono_tz::UTC, || {});
            tokio::time::sleep(Duration::from_millis(50)).await;
            let v = core.view();
            let muted: Vec<_> = v
                .sections
                .iter()
                .flat_map(|s| &s.rows)
                .filter(|r| r.muted)
                .map(|r| r.id.as_str())
                .collect();
            assert_eq!(muted, d.profile.muted);
        }
    }

    /// The messages after a ts come back as one run whichever end of a range Slack answers.
    #[tokio::test]
    async fn after_is_contiguous_in_both_orders() {
        let data = build();
        for newest_first in [false, true] {
            let src = DemoSource {
                newest_first,
                ..DemoSource::new(&data, false, chrono_tz::UTC)
            };
            let all = src
                .read(|s| s.latest_messages(GENERAL, usize::MAX))
                .unwrap();
            assert!(all.len() > 120);
            let (msgs, newer) = crate::window::after(&src, GENERAL, &all[10].ts, 25)
                .await
                .unwrap()
                .unwrap();
            assert!(!msgs.is_empty() && newer, "{newest_first}");
            let got: Vec<_> = msgs.iter().map(|m| m.ts.as_str()).collect();
            let want: Vec<_> = all[11..11 + got.len()]
                .iter()
                .map(|m| m.ts.as_str())
                .collect();
            assert_eq!(got, want, "{newest_first}");
        }
    }

    /// `api_file` is the inverse of `sync::file_record` for every demo file.
    #[test]
    fn demo_files_round_trip() {
        let files: Vec<FileRecord> = build().messages.into_iter().flat_map(|m| m.files).collect();
        assert!(files.iter().any(|f| !f.thumbs.is_empty()));
        for f in files {
            assert_eq!(crate::sync::file_record(api_file(f.clone())), f);
        }
    }
}
