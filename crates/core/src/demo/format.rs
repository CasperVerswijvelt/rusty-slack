//! Text formatting in #releases, just before the newest message: quotes (one in an attachment),
//! underline, strike, dates and an app's `markdown` block. Added after `demo::channels`.

use super::{Data, messages};
use serde_json::{Value, json};
use slack_store::{AttachmentRecord, BlockRecord, BotRecord, MessageRecord};

const CHANNEL: &str = "CDEMOREL";

/// An app's answer in a `markdown` block.
const PLAN: &str = "## Release plan
The build is **ready**, with _two_ checks ~~left~~. See the \
[checklist](https://example.com/checklist) and ask <@UDEMO2> :rocket:

3. Tag the build with `release/next`
4. Watch the rollout
    - error rate
        - per region
- [x] notes written
- [ ] announcement sent

> Stop the rollout if errors double.

```sh
./deploy --stage canary
```

---

| Stage | When | Share |
|:------|:----:|------:|
| canary | 10:00 | 5% |
| **everyone** | 14:00 | 100% |";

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
    let mut shared = message(
        "UDEMO1",
        "The vendor wrote back. Their button is #1264A3 on #FFFFFF",
        end,
        10,
    );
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
    let mut plan = message("UDEMO6", "", end, 35);
    plan.user = None;
    plan.author_name = Some("Release helper".into());
    plan.bot_id = Some("BDEMOMD".into());
    plan.bot = Some(BotRecord::default());
    plan.blocks = vec![BlockRecord::Markdown(PLAN.into())];
    plan.text = crate::said::text_of(String::new(), &[], &plan.blocks, true);
    data.messages
        .extend([plan, quote, rest, shared, struck, dated]);
}
