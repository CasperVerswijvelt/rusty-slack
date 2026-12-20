//! The demo's scheduled messages (D21): two to start, one in #general and one in a DM. Every
//! change lives in memory; nothing posts when its time comes.

use super::Data;
use chrono::Utc;
use slack_api::ScheduledMessage;
use slack_store::ConversationKind;
use std::sync::Mutex;

#[derive(Default)]
pub(crate) struct DemoScheduled {
    items: Mutex<Vec<ScheduledMessage>>,
    /// Numbers the ids handed out.
    next: Mutex<u32>,
}

impl DemoScheduled {
    pub fn new(data: &Data) -> Self {
        // A quarter hour past tomorrow's morning, and in three days.
        let soon = (Utc::now().timestamp() + 26 * 3600) / 900 * 900;
        let dm = data.convs.iter().find(|c| c.kind == ConversationKind::Im);
        let seeds = [
            (
                Some(data.profile.threads),
                soon,
                "Reminder: the *release notes* are due on Friday",
            ),
            (
                dm.map(|c| c.id.as_str()),
                soon + 2 * 24 * 3600,
                "Happy birthday! :tada:",
            ),
        ];
        let items = seeds
            .into_iter()
            .enumerate()
            .filter_map(|(n, (channel, post_at, text))| {
                Some(ScheduledMessage {
                    id: format!("QDEMO{}", n + 1),
                    channel: channel?.into(),
                    post_at,
                    text: text.into(),
                    blocks: Vec::new(),
                })
            })
            .collect();
        Self {
            items: Mutex::new(items),
            next: Mutex::new(2),
        }
    }

    /// Schedules `text`, with the `rich_text` blocks it was written as (none for typed text), so
    /// an edit starts from them.
    pub fn schedule(
        &self,
        channel: &str,
        post_at: i64,
        text: &str,
        blocks: Vec<slack_api::RichTextBlock>,
    ) -> ScheduledMessage {
        let mut next = self.next.lock().unwrap();
        *next += 1;
        let item = ScheduledMessage {
            id: format!("QDEMO{}", *next),
            channel: channel.into(),
            post_at,
            text: text.into(),
            blocks,
        };
        self.items.lock().unwrap().push(item.clone());
        item
    }

    pub fn list(&self) -> Vec<ScheduledMessage> {
        self.items.lock().unwrap().clone()
    }

    pub fn delete(&self, channel: &str, id: &str) -> slack_api::Result<()> {
        let mut items = self.items.lock().unwrap();
        let before = items.len();
        items.retain(|i| !(i.id == id && i.channel == channel));
        if items.len() == before {
            return Err(slack_api::Error::Slack {
                code: "invalid_scheduled_message_id".into(),
            });
        }
        Ok(())
    }
}
