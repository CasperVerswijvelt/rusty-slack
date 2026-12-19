//! Generated demo workspace behind [`DemoSource`] (D27). Deterministic: same data on every run.

use crate::model::mentions;
use crate::realtime::Realtime;
use crate::source::SlackSource;
use crate::sync::Ctx;
use chrono::{TimeZone, Utc};
use slack_api::{
    AuthTest, Conversation, ConversationCounts, Counts, Event, GatewayEvent, HistoryPage, Message,
    Team,
};
use slack_store::{
    ConversationKind, ConversationRecord, FileRecord, MessageRecord, ReactionRecord, Store,
    ThumbRecord, UserRecord, WorkspaceRecord,
};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::mpsc::UnboundedSender;

/// The gap between simulated events (D23).
const TICK: Duration = Duration::from_secs(5);

pub(crate) const FIREHOSE: &str = "CDEMOFIRE";
const FIREHOSE_COUNT: usize = 10_000;
/// The newest #firehose messages carry no reactions: the first screen stays as it was.
const FIREHOSE_PLAIN_TAIL: usize = 40;
const SELF: &str = "UDEMO0";
const WORKSPACE: &str = "Demo workspace";

/// (id, handle, real name, display name)
const USERS: [(&str, &str, &str, &str); 6] = [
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
const REACTIONS: &[(&str, &[&str])] = &[
    ("+1", &["UDEMO1", "UDEMO0", "UDEMO3"]),
    ("eyes", &["UDEMO2"]),
    ("tada", &["UDEMO4", "UDEMO5"]),
    ("party_parrot", &["UDEMO1"]),
    ("white_check_mark", &["UDEMO0"]),
    ("heart", &["UDEMO3", "UDEMO0"]),
];

/// Everything the demo workspace holds.
pub(crate) struct Data {
    pub convs: Vec<ConversationRecord>,
    pub users: Vec<UserRecord>,
    /// Every message, thread replies included.
    pub messages: Vec<MessageRecord>,
}

/// xorshift64*: deterministic and dependency free.
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) % n
    }
}

/// `count` messages ending at `end` (unix seconds), oldest first. Authors run
/// in streaks; gaps are mostly seconds, sometimes minutes, rarely hours.
fn messages(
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
            text: TEXTS[rng.below(TEXTS.len() as u64) as usize].to_string(),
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

fn conv(id: &str, name: &str, kind: ConversationKind) -> ConversationRecord {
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
        let mut top = messages(&c.id, count, &authors, seed, end - before * 60);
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
        if c.id == DESIGN {
            attach_files(&mut top);
            add_custom_emoji(&mut top);
        }
        let replies = decorate(&mut top, &authors, seed, plain_tail, broadcast_in);
        if c.unread {
            // The read cursor: unread messages follow it, so the "New" divider shows.
            let back = match c.id.as_str() {
                FIREHOSE => 300,
                "CDEMOENG" => 6,
                "DDEMO1" => 3,
                _ => 4,
            };
            // The first unread message is someone else's: your own never shows the divider.
            let mut first = top.len() + 1 - back;
            while first > 1 && top[first].user.as_deref() == Some(SELF) {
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
        all_msgs.extend(top);
        all_msgs.extend(replies);
        convs.push(c);
    }
    let users = USERS
        .iter()
        .enumerate()
        .map(|(n, &(id, name, real, display))| UserRecord {
            id: id.into(),
            name: name.into(),
            real_name: real.into(),
            display_name: display.into(),
            avatar_url: Some(format!("demo:avatar-{n}")),
        })
        .collect();
    Data {
        convs,
        users,
        messages: all_msgs,
    }
}

const BROADCAST: &str = "thread_broadcast";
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
pub(crate) const DRAFT: (&str, &str) = (
    GENERAL,
    "Notes for Friday's demo: start with the scroll bench",
);
/// #general holds a few pages of history, so older pages load in the demo.
const GENERAL_COUNT: usize = 260;

fn reaction(name: &str, users: &[&str]) -> ReactionRecord {
    ReactionRecord {
        name: name.into(),
        count: users.len() as u32,
        users: users.iter().map(|u| u.to_string()).collect(),
    }
}

/// Adds reactions (none on the last `plain_tail` messages) and the replies of every message
/// with a reply count. The reply of thread `broadcast_in` numbered 2 is also sent to the
/// channel. Uses its own generator, so the messages stay as they were. Returns the replies.
fn decorate(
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
            let first = rng.below(REACTIONS.len() as u64) as usize;
            let n = 1 + rng.below(2) as usize;
            m.reactions = (0..n)
                .map(|k| REACTIONS[(first + k) % REACTIONS.len()])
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
                SELF
            } else {
                authors[rng.below(authors.len() as u64) as usize]
            };
            let broadcast = broadcast_in == Some(i) && k == 2;
            replies.push(MessageRecord {
                channel: m.channel.clone(),
                // `.0001xx`: never the ts of a top-level message (`.000100`) or another reply.
                ts: format!("{}.{:06}", secs + 20 * k, 100 + k),
                user: Some(author.into()),
                text: TEXTS[rng.below(TEXTS.len() as u64) as usize].to_string(),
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
    store.put_workspace(&WorkspaceRecord {
        team_id: "TDEMO".into(),
        team_name: WORKSPACE.into(),
        team_url: String::new(),
        self_user_id: SELF.into(),
        icon_url: None,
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
    store: Mutex<Store>,
    /// The ts of the last message written here: each new one is later.
    last_ts: Mutex<(i64, u32)>,
    /// Simulated events every [`TICK`] (D23).
    live: bool,
    sim: Mutex<Sim>,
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
}

impl DemoSource {
    pub fn new(data: &Data, live: bool) -> Self {
        let store = Store::open_in_memory().expect("in-memory SQLite");
        fill(&store, data).expect("demo data");
        DemoSource {
            store: Mutex::new(store),
            last_ts: Mutex::new((0, 0)),
            live,
            sim: Mutex::new(Sim {
                tx: None,
                rng: Rng(0xD3_5EED),
                step: 0,
                elsewhere: 0,
                replies: 0,
            }),
        }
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
        self.read(|s| s.put_messages(channel, &[m]))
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
        let convs = self.convs().unwrap_or_default();
        let open = open
            .filter(|o| convs.iter().any(|c| c.id == *o))
            .unwrap_or(FIREHOSE);
        let step = sim.step;
        sim.step += 1;
        let event = match step % 5 {
            0 => self.elsewhere(&mut sim, &convs, open),
            2 => self.reaction(&mut sim, open),
            3 => self.edit(&mut sim, open),
            4 => self.thread_reply(&mut sim, &convs, open),
            _ => None,
        };
        // A step with nothing to act on (no message to edit) falls back to a plain message.
        let event = event.or_else(|| {
            let conv = convs.iter().find(|c| c.id == open)?;
            self.new_message(&mut sim, conv, None, None)
        });
        if let Some(e) = event {
            let _ = tx.send(GatewayEvent::Event(e));
        }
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
        let text = pool_text(&mut sim.rng);
        let text = if mention {
            format!("<@{SELF}> {text}")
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
        let user = other_user(&mut sim.rng, conv);
        let rec = MessageRecord {
            channel: conv.id.clone(),
            ts: self.next_ts(),
            user: Some(user),
            text: text.unwrap_or_else(|| pool_text(&mut sim.rng)),
            edited: false,
            reply_count: 0,
            subtype: thread.filter(|t| t.1).map(|_| BROADCAST.into()),
            author_name: None,
            thread_ts: thread.map(|t| t.0.into()),
            latest_reply: None,
            reactions: Vec::new(),
            files: Vec::new(),
        };
        self.read(|s| s.put_messages(&conv.id, std::slice::from_ref(&rec)))
            .ok()?;
        if let Some((root, _)) = thread {
            self.add_reply(&conv.id, root, &rec.ts).ok()?;
        }
        // The sidebar counts it as the core does (D8), unless it is only in a thread.
        if thread.is_none_or(|t| t.1) {
            let mut c = conv.clone();
            c.latest_ts = Some(rec.ts.clone());
            c.unread = true;
            if c.kind != ConversationKind::Channel || mentions(&rec.text, SELF) {
                c.mentions += 1;
            }
            self.read(|s| s.put_conversations(&[c])).ok()?;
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
        let name = REACTIONS[sim.rng.below(REACTIONS.len() as u64) as usize].0;
        let had: &[String] = m
            .reactions
            .iter()
            .find(|r| r.name == name)
            .map_or(&[], |r| &r.users);
        let others = USERS.len() - 1;
        let first = sim.rng.below(others as u64) as usize;
        let user = (0..others)
            .map(|k| USERS[1 + (first + k) % others].0)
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
            .filter(|m| m.user.as_deref().is_some_and(|u| u != SELF))
            .collect();
        let mut m = theirs
            .get(sim.rng.below(theirs.len().max(1) as u64) as usize)?
            .clone();
        let old = m.text.clone();
        while m.text == old {
            m.text = pool_text(&mut sim.rng);
        }
        m.edited = true;
        self.read(|s| s.put_messages(open, std::slice::from_ref(&m)))
            .ok()?;
        Some(Event::MessageChanged {
            channel: open.into(),
            message: api_message(m),
        })
    }

    /// A reply by someone else in a demo thread, of the open conversation or else #general.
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
            channel = GENERAL;
            found = parents(channel);
        }
        let root = found.get(sim.rng.below(found.len().max(1) as u64) as usize)?;
        let conv = convs.iter().find(|c| c.id == channel)?;
        let broadcast = sim.replies % 4 == 3;
        sim.replies += 1;
        self.new_message(sim, conv, None, Some((&root.ts, broadcast)))
    }
}

/// A text from the demo's pool.
fn pool_text(rng: &mut Rng) -> String {
    TEXTS[rng.below(TEXTS.len() as u64) as usize].to_string()
}

/// A demo user other than you who can write in `conv`.
fn other_user(rng: &mut Rng, conv: &ConversationRecord) -> String {
    let who: Vec<&str> = match (&conv.dm_peer, conv.kind) {
        (Some(peer), _) => vec![peer.as_str()],
        (None, ConversationKind::Mpim) => conv.mpim_members.iter().map(String::as_str).collect(),
        _ => USERS[1..].iter().map(|u| u.0).collect(),
    };
    who[rng.below(who.len() as u64) as usize].to_string()
}

/// Emits a simulated event every [`TICK`] until the user signs out.
pub(crate) async fn ticker<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>) {
    let mut stop = ctx.stop.subscribe();
    loop {
        tokio::select! {
            _ = tokio::time::sleep(TICK) => {}
            _ = stop.wait_for(|s| *s) => return,
        }
        let open = ctx.model.lock().unwrap().selected.clone();
        ctx.source.demo_tick(open.as_deref());
    }
}

fn api_message(m: MessageRecord) -> Message {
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

fn api_file(f: FileRecord) -> slack_api::File {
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
        is_bot: false,
        deleted: false,
        avatar_url: u.avatar_url,
    }
}

fn api_conv(c: ConversationRecord) -> Conversation {
    let kind = match c.kind {
        ConversationKind::Channel => slack_api::ConversationKind::Channel,
        ConversationKind::Im => slack_api::ConversationKind::Im,
        ConversationKind::Mpim => slack_api::ConversationKind::Mpim,
    };
    let mut members = c.mpim_members;
    if kind == slack_api::ConversationKind::Mpim {
        members.push(SELF.into());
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
        self.sim.lock().unwrap().tx = Some(tx);
        Some(Realtime::from_channel(rx))
    }

    fn demo_live(&self) -> bool {
        self.live
    }

    fn demo_tick(&self, open: Option<&str>) {
        self.tick(open);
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
            user: Some(SELF.into()),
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
        self.read(|s| s.put_messages(channel, std::slice::from_ref(&rec)))?;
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
        self.read(|s| s.delete_message(channel, ts))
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
        self.read(|s| s.put_conversations(&[c]))
    }

    async fn add_reaction(&self, channel: &str, ts: &str, name: &str) -> slack_api::Result<()> {
        self.change(channel, ts, |m| {
            match m.reactions.iter_mut().find(|r| r.name == name) {
                Some(r) if r.users.iter().any(|u| u == SELF) => {}
                Some(r) => {
                    r.users.push(SELF.into());
                    r.count += 1;
                }
                None => m.reactions.push(reaction(name, &[SELF])),
            }
        })
    }

    async fn remove_reaction(&self, channel: &str, ts: &str, name: &str) -> slack_api::Result<()> {
        self.change(channel, ts, |m| {
            if let Some(r) = m.reactions.iter_mut().find(|r| r.name == name)
                && let Some(i) = r.users.iter().position(|u| u == SELF)
            {
                r.users.remove(i);
                r.count = r.count.saturating_sub(1);
            }
            m.reactions.retain(|r| r.count > 0);
        })
    }

    async fn auth_test(&self) -> slack_api::Result<AuthTest> {
        Ok(AuthTest {
            user_id: SELF.into(),
            team_id: "TDEMO".into(),
            team: WORKSPACE.into(),
            // Not a Slack host: sync keeps no API base for it.
            url: "https://demo.invalid/".parse().expect("demo url"),
            user: Some("you".into()),
        })
    }

    async fn user_boot(&self) -> slack_api::Result<slack_api::UserBoot> {
        let me = self.read(|s| s.users(&[SELF.to_string()]))?;
        let me = me
            .into_iter()
            .next()
            .map(api_user)
            .ok_or(slack_api::Error::InvalidAuth)?;
        let mut boot = slack_api::UserBoot {
            self_user: me,
            team: Team {
                id: "TDEMO".into(),
                name: WORKSPACE.into(),
                domain: None,
                url: None,
                icon: None,
            },
            channels: Vec::new(),
            ims: Vec::new(),
            mpims: Vec::new(),
            is_open: Vec::new(),
            muted: Vec::new(),
        };
        for c in self.convs()?.into_iter().map(api_conv) {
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

    async fn history_before(
        &self,
        channel: &str,
        latest: &str,
        limit: u32,
    ) -> slack_api::Result<HistoryPage> {
        self.page(channel, Some(latest), limit)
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

#[cfg(test)]
mod tests {
    use super::*;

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
