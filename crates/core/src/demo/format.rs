//! Text formatting in #releases, just before the newest message: quotes (one in an attachment),
//! underline, strike and dates. Added after `demo::channels`.

use super::{Data, messages};
use serde_json::{Value, json};
use slack_store::{AttachmentRecord, MessageRecord};

const CHANNEL: &str = "CDEMOREL";

/// A message `back` steps before the second `at`.
fn message(user: &str, text: &str, at: i64, back: u32) -> MessageRecord {
    let mut m = messages(&[text], CHANNEL, 1, &[user], 1, at).remove(0);
    m.ts = format!("{}.{:06}", at - 1, 900 - back);
    m.edited = false;
    m.reply_count = 0;
    m
}

/// Adds the messages just before the newest one of the channel.
pub(super) fn extend(data: &mut Data) {
    let secs = |m: &MessageRecord| m.ts.split('.').next().unwrap().parse::<i64>().unwrap();
    let end = data.messages.iter().filter(|m| m.channel == CHANNEL);
    let end = end.map(secs).max().expect("the channel has messages");
    let quote = message(
        "UDEMO2",
        "From the release checklist:\n&gt; The old importer is *gone* in this build.\n\
         &gt; Back up first, <https://example.com/upgrade|upgrade notes> below.\n\
         Ready when you are.",
        end,
        30,
    );
    let rest = message(
        "UDEMO4",
        "&gt;&gt;&gt; Rollout for Thursday:\n• 10:00 canary\n• 14:00 everyone\n\nWatch the graphs.",
        end,
        20,
    );
    let mut shared = message("UDEMO1", "The vendor wrote back.", end, 10);
    shared.attachments = vec![AttachmentRecord {
        id: Some(1),
        author_name: Some("Build service".into()),
        text: Some("About your request:\n&gt; The new signing key works from Monday.".into()),
        ..AttachmentRecord::default()
    }];
    let mut struck = message(
        "UDEMO3",
        "Ship ~Friday~ Monday, and do not skip the backup. ~<https://example.com/old|Old plan>~",
        end,
        5,
    );
    let text = |t: &str, style: Value| json!({"type": "text", "text": t, "style": style});
    struck.rich_text = vec![json!({"type": "rich_text", "elements": [
        {"type": "rich_text_section", "elements": [
            text("Ship ", json!({})), text("Friday", json!({"strike": true})),
            text(" Monday, and ", json!({})), text("do not skip", json!({"underline": true})),
            text(" the backup. ", json!({})),
            {"type": "link", "url": "https://example.com/old", "text": "Old plan",
             "style": {"strike": true}},
        ]},
    ]})];
    let dated = message(
        "UDEMO5",
        "The window opens <!date^1797498000^{date_long} at {time}|Thursday 09:00 UTC> \
         (<!date^1797498000^{ago}|soon>), build of <!date^1797238800^{date_short_pretty}|Monday>.",
        end,
        2,
    );
    data.messages.extend([quote, rest, shared, struck, dated]);
}
