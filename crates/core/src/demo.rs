//! Generated demo workspace. Deterministic: same data on every run.

use crate::model::Model;
use crate::sync::Status;
use chrono::{TimeZone, Utc};
use slack_store::{ConversationKind, ConversationRecord, MessageRecord, UserRecord};
use std::collections::HashMap;

const FIREHOSE: &str = "CDEMOFIRE";
const FIREHOSE_COUNT: usize = 10_000;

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

pub(crate) struct Demo {
    /// Ready, with `#firehose` selected.
    pub model: Model,
    pub messages: HashMap<String, Vec<MessageRecord>>,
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

pub(crate) fn build() -> Demo {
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
        (conv("CDEMOGEN", "general", Channel), 40, all.clone(), 1, 90),
        (random, 25, all.clone(), 2, 30),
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
    let mut msgs = HashMap::with_capacity(plan.len());
    for (mut c, count, authors, seed, before) in plan {
        let m = messages(&c.id, count, &authors, seed, end - before * 60);
        c.latest_ts = m.last().map(|m| m.ts.clone());
        msgs.insert(c.id.clone(), m);
        convs.push(c);
    }
    let users = USERS
        .iter()
        .map(|&(id, name, real, display)| {
            let u = UserRecord {
                id: id.into(),
                name: name.into(),
                real_name: real.into(),
                display_name: display.into(),
            };
            (u.id.clone(), u)
        })
        .collect();
    let model = Model {
        workspace_name: "Demo workspace".into(),
        status: Status::Ready,
        convs,
        users,
        selected: Some(FIREHOSE.into()),
        messages: msgs[FIREHOSE].clone(),
        self_id: Some(USERS[0].0.into()),
        ..Model::default()
    };
    Demo {
        model,
        messages: msgs,
    }
}
