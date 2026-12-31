//! Generated demo workspaces behind [`DemoSource`] (D27). Deterministic: same data on every run.
//! The main one is here; the second lives in `demo_second`.

mod ac;
mod activity;
mod apps;
mod cards;
mod channels;
pub(crate) mod cleanup;
mod clips;
mod decorate;
mod details;
mod dialogs;
mod emoji;
mod format;
mod large;
mod links;
mod media;
mod notify;
mod pdf;
mod people;
mod pins;
mod quiet;
mod saved;
mod scheduled;
mod search;
mod second;
mod sections;
mod share;
mod slack;
mod slash;
mod source;
mod tables;
#[cfg(test)]
mod tests;
mod texts;
mod uploads;
mod views;

pub(crate) use channels::unjoined;
pub(crate) use clips::remove_dead_media;
pub use clips::{media_dir, remove_media, video};
pub(crate) use decorate::{BROADCAST, decorate, drafts, fill, reaction, saved_drafts};
use decorate::{
    DESIGN, DESIGN_COUNT, DRAFTS, DemoDraft, GENERAL, GENERAL_COUNT, SAVED_DRAFTS,
    add_custom_emoji, attach_files,
};
use decorate::{MANY_REPLIES, join};
pub(crate) use dialogs::open as open_dialog;
#[cfg(feature = "test-support")]
pub use dialogs::submits as dialog_submits;
pub(crate) use quiet::end;
pub(crate) use slack::api_message;
/// What "Recently viewed" holds in the demo app, the last one on top: a picture, a PDF,
/// snippets and a post.
pub const LOOKED_FILES: [&str; 5] = ["FDEMOX5", "FDEMOX2", "FDEMOPDF1", "FDEMOX10", "FDEMOTEXT1"];
pub(crate) use source::{DemoSource, ticker};

/// How long the demo takes to answer the loads that follow a launch or an open (channel facts,
/// pins, bookmarks, scheduled, activity), in ms. Zero outside tests.
#[cfg(feature = "test-support")]
static LATENCY_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Makes those loads answer after `d`, so a test can see a screen before they land.
#[cfg(feature = "test-support")]
pub fn set_latency(d: Duration) {
    LATENCY_MS.store(d.as_millis() as u64, std::sync::atomic::Ordering::SeqCst);
}

/// While set, those loads stay unanswered.
#[cfg(feature = "test-support")]
static HELD: std::sync::LazyLock<tokio::sync::watch::Sender<bool>> =
    std::sync::LazyLock::new(Default::default);

/// Keeps those loads back until released, so a test's setup races no clock.
#[cfg(feature = "test-support")]
pub fn set_hold(held: bool) {
    HELD.send_replace(held);
}

/// Older Activity pages the demo has after its first. Zero outside tests.
#[cfg(feature = "test-support")]
static OLDER_ACTIVITY: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Gives the demo's Activity `pages` older pages. The last one ends with an unread item.
#[cfg(feature = "test-support")]
pub fn set_older_activity(pages: usize) {
    OLDER_ACTIVITY.store(pages, std::sync::atomic::Ordering::SeqCst);
}

fn older_activity() -> usize {
    #[cfg(feature = "test-support")]
    return OLDER_ACTIVITY.load(std::sync::atomic::Ordering::SeqCst);
    #[cfg(not(feature = "test-support"))]
    0
}

/// Waits the test latency and hold; nothing without `test-support`.
async fn lag() {
    #[cfg(feature = "test-support")]
    {
        let ms = LATENCY_MS.load(std::sync::atomic::Ordering::SeqCst);
        if ms > 0 {
            tokio::time::sleep(Duration::from_millis(ms)).await;
        }
        let _ = HELD.subscribe().wait_for(|held| !held).await;
    }
}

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
use std::sync::atomic::{AtomicBool, Ordering};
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
    /// The drafts at start.
    pub drafts: &'static [DemoDraft],
    pub saved_drafts: &'static [DemoDraft],
    /// Muted conversations, as userBoot lists them. Kept outside the generated data, so the
    /// pinned main demo stays as it is.
    pub muted: &'static [&'static str],
    /// The `vip_users` pref at start.
    pub vips: &'static [&'static str],
    /// Pinned messages, for `has:pin`: (conversation, top-level messages back from its newest,
    /// 1 being the newest). Kept outside the generated data, so the pinned main demo stays as
    /// it is.
    pub pins: &'static [(&'static str, usize)],
}

impl Profile {
    pub fn self_id(&self) -> &'static str {
        self.users[0].0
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
    drafts: &DRAFTS,
    saved_drafts: &SAVED_DRAFTS,
    // Unread with mentions: the row is not bold and keeps its badge.
    muted: &["CDEMORND"],
    // Neither has an unread DM at start, so the opening sidebar has no "VIP unreads".
    vips: &["UDEMO2", "UDEMO4"],
    pins: &[(GENERAL, 3), ("CDEMOENG", 1)],
};

/// The statuses the main demo used before, under "Recent" in the status dialog.
pub(crate) fn recent_statuses() -> Vec<slack_store::StatusRecentRecord> {
    [
        (":headphones:", "Focus time", "1h"),
        (":coffee:", "Coffee break", "30m"),
        (":books:", "Reading up on the new design", "today"),
    ]
    .map(|(emoji, text, clear)| slack_store::StatusRecentRecord {
        emoji: emoji.into(),
        text: text.into(),
        clear: clear.into(),
    })
    .into()
}

/// The data of `w`.
pub(crate) fn build_for(w: DemoWorkspace) -> Data {
    match w {
        DemoWorkspace::Main => {
            let mut d = build();
            channels::extend(&mut d);
            format::extend(&mut d);
            links::extend(&mut d);
            apps::extend(&mut d);
            clips::extend(&mut d);
            pdf::extend(&mut d);
            texts::extend(&mut d);
            quiet::extend(&mut d, quiet::MAIN_QUIET);
            if let Some(size) = large::from_env() {
                large::extend(&mut d, size);
            }
            d
        }
        DemoWorkspace::Second => {
            let mut d = second::build();
            quiet::extend(&mut d, quiet::SECOND_QUIET);
            d
        }
    }
}

pub(crate) const FIREHOSE: &str = "CDEMOFIRE";
const FIREHOSE_COUNT: usize = 10_000;
/// The newest messages per channel the Activity, Later and Threads feeds look at. All three load
/// at start, and reading #firehose whole for them added about 18 MB to the peak memory.
const FEED_SCAN: usize = 500;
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
            root: None,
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
            bot_id: None,
            app_id: None,
            bot: None,
            thread_ts: None,
            latest_reply: None,
            reply_users: Vec::new(),
            reactions: Vec::new(),
            files: Vec::new(),
            files_deleted: false,
            attachments: Vec::new(),
            blocks: Vec::new(),
            pinned_to: Vec::new(),
            rich_text: Vec::new(),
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
            // A `/me` message, in view.
            let n = top.len();
            top[n - 2].subtype = Some("me_message".into());
            top[n - 2].text = "is heading out for coffee, back in ten :coffee:".into();
            // A thread with a reply also sent to the channel, and reactions in view.
            let n = top.len();
            top[n - 6].reply_count = 3;
            broadcast_in = Some(n - 6);
            top[n - 3].reactions = vec![
                reaction("+1", &["UDEMO1", SELF]),
                reaction("party_parrot", &["UDEMO2"]),
            ];
        }
        if c.id == "CDEMOENG" {
            // Threads of one and of more repliers than a bar pictures, in view beside each
            // other with one of three, above the unread rows.
            let n = top.len();
            top[n - 11].reply_count = MANY_REPLIES;
            top[n - 9].reply_count = 3;
            top[n - 7].reply_count = 1;
        }
        if c.id == FIREHOSE {
            // The default view shows a mention of you and a broadcast, beside the others'.
            let n = top.len();
            top[n - 4].text = format!("<@{SELF}> the deploy is waiting on your review");
            top[n - 2].text = "<!here> standup moved to 10:30".into();
            // Your keyword ("release", demo/notify.rs) is in view, highlighted.
            top[n - 3].text = "Release notes are ready, the release goes out at noon".into();
        }
        if c.id == DESIGN {
            attach_files(&mut top);
            add_custom_emoji(&mut top);
        }
        let mut replies = decorate(&MAIN, &mut top, &authors, seed, plain_tail, broadcast_in);
        let n = top.len();
        if c.id == "CDEMORND" {
            // A parent too long for one line, in view.
            top[n - 6].text = "Can someone look at the release checklist before Friday? The \
                notes, the screenshots and the download page all still say the old version, \
                and I would rather not find that out from a customer."
                .into();
            also_sent(&mut top, &mut replies, n - 6, n - 2);
        }
        if c.id == DESIGN {
            // A parent from before the latest page: the line cannot name it until its thread
            // was opened. Above what the gate measures at the end of the channel.
            also_sent(&mut top, &mut replies, n - 150, n - 40);
        }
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

/// Adds a reply to the first message without a thread at `from` or before, also sent to the
/// channel just before message `before`.
fn also_sent(
    top: &mut [MessageRecord],
    replies: &mut Vec<MessageRecord>,
    from: usize,
    before: usize,
) {
    let quiet = |m: &MessageRecord| m.reply_count == 0 && m.files.is_empty();
    let parent = (0..=from).rev().find(|&i| quiet(&top[i])).unwrap();
    // `.000150`: the ts of no other message.
    let secs: i64 = top[before].ts.split('.').next().unwrap().parse().unwrap();
    let ts = format!("{}.000150", secs - 1);
    let parent = &mut top[parent];
    parent.thread_ts = Some(parent.ts.clone());
    parent.reply_count = 1;
    parent.latest_reply = Some(ts.clone());
    parent.reply_users = vec!["UDEMO2".into()];
    replies.push(MessageRecord {
        ts,
        user: Some("UDEMO2".into()),
        text: "Done, this one is closed.".into(),
        edited: false,
        reply_count: 0,
        subtype: Some(BROADCAST.into()),
        latest_reply: None,
        reply_users: Vec::new(),
        reactions: Vec::new(),
        files: Vec::new(),
        ..parent.clone()
    });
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
            ..Default::default()
        })
        .collect()
}
