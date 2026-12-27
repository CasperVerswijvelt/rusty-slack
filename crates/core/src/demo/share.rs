//! The demo's forward and quick reactions (phase 7): a forward posts a forward card into the
//! destination, in memory like every demo write.

use super::{DemoSource, MessageRecord};
use slack_store::AttachmentRecord;

/// What the demo's `users.prefs.get` says you use most.
const USED: [(&str, u32); 3] = [("white_check_mark", 30), ("eyes", 20), ("raised_hands", 10)];

impl DemoSource {
    /// `emoji_use` as Slack sends it: JSON text.
    pub(super) fn prefs(&self) -> serde_json::Map<String, serde_json::Value> {
        let used: serde_json::Map<String, serde_json::Value> = USED
            .iter()
            .map(|&(n, c)| (n.to_string(), c.into()))
            .collect();
        let used = serde_json::Value::Object(used).to_string();
        let mut prefs = serde_json::Map::new();
        prefs.insert("emoji_use".into(), used.into());
        prefs.insert("preferred_skin_tone".into(), "3".into());
        prefs
    }

    /// Posts message `ts` of `channel` to `to` as a forward card with `note`; the new ts.
    pub(super) fn forward(
        &self,
        channel: &str,
        ts: &str,
        to: &str,
        note: &str,
    ) -> slack_api::Result<String> {
        let gone = || slack_api::Error::Slack {
            code: "message_not_found".into(),
        };
        let found = self.read(|s| s.thread_messages(channel, ts))?;
        let src = found.into_iter().find(|m| m.ts == ts).ok_or_else(gone)?;
        let name = self
            .convs()?
            .into_iter()
            .find(|c| c.id == channel)
            .map(|c| c.name)
            .filter(|n| !n.is_empty());
        let root = src.thread_ts.clone();
        let from_url = crate::permalink::permalink(
            &format!("{}.slack.com", self.p.team_id.to_lowercase()),
            channel,
            ts,
            root.as_deref(),
        );
        let card = AttachmentRecord {
            id: Some(1),
            is_share: true,
            is_msg_unfurl: true,
            is_reply_unfurl: root.as_deref().is_some_and(|r| r != ts),
            author_id: src.user.clone(),
            channel_id: Some(channel.into()),
            channel_name: name.clone(),
            ts: Some(ts.into()),
            from_url: Some(from_url),
            text: Some(src.text.clone()),
            footer: name.map(|n| format!("Posted in #{n}")),
            ..AttachmentRecord::default()
        };
        let rec = MessageRecord {
            root: None,
            channel: to.into(),
            ts: self.next_ts(),
            user: Some(self.p.self_id().into()),
            text: note.into(),
            edited: false,
            reply_count: 0,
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
            attachments: vec![card],
            blocks: Vec::new(),
            pinned_to: Vec::new(),
            rich_text: Vec::new(),
        };
        self.write(|s| s.put_messages(to, std::slice::from_ref(&rec)))?;
        Ok(rec.ts)
    }
}
