//! Message writes and thread pages.

use super::*;

/// A status with this start is refused, so the refusal can be seen.
const REFUSED_STATUS: &str = "demo-refused";

impl DemoSource {
    /// A post with its `rich_text` blocks (cache JSON), empty for a text post.
    pub(super) fn post(
        &self,
        channel: &str,
        text: &str,
        thread_ts: Option<&str>,
        reply_broadcast: bool,
        rich_text: Vec<serde_json::Value>,
        attachments: Vec<slack_store::AttachmentRecord>,
    ) -> slack_api::Result<Message> {
        let rec = MessageRecord {
            root: None,
            channel: channel.into(),
            ts: self.next_ts(),
            user: Some(self.p.self_id().into()),
            text: text.into(),
            edited: false,
            reply_count: 0,
            subtype: (thread_ts.is_some() && reply_broadcast).then(|| BROADCAST.into()),
            author_name: None,
            bot_id: None,
            app_id: None,
            bot: None,
            thread_ts: thread_ts.map(Into::into),
            latest_reply: None,
            reply_users: Vec::new(),
            reactions: Vec::new(),
            files: Vec::new(),
            files_deleted: false,
            attachments,
            blocks: Vec::new(),
            pinned_to: Vec::new(),
            rich_text,
        };
        self.write(|s| s.put_messages(channel, std::slice::from_ref(&rec)))?;
        if let Some(root) = thread_ts {
            self.add_reply(channel, root, &rec.ts, rec.user.as_deref())?;
            self.views.mark(root, true);
        }
        Ok(api_message(rec))
    }

    /// Deletes message `ts`; the root of a reply counts one less.
    pub(super) fn remove_message(&self, channel: &str, ts: &str) -> slack_api::Result<()> {
        let rec = self.read(|s| s.message(channel, ts))?;
        self.write(|s| s.delete_message(channel, ts))?;
        let Some(root) = rec.and_then(|r| r.thread_ts).filter(|t| t != ts) else {
            return Ok(());
        };
        let left = self.read(|s| s.thread_messages(channel, &root))?;
        let latest = left.last().filter(|m| m.ts != root);
        self.change(channel, &root, |p| {
            p.reply_count = p.reply_count.saturating_sub(1);
            p.latest_reply = latest.map(|m| m.ts.clone());
        })
    }

    pub(super) fn react_add(&self, channel: &str, ts: &str, name: &str) -> slack_api::Result<()> {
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

    pub(super) fn react_remove(
        &self,
        channel: &str,
        ts: &str,
        name: &str,
    ) -> slack_api::Result<()> {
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

    pub(super) fn reply_page(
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
        // As Slack: the first page holds the newest replies, the cursor pages older. The
        // cursor counts the replies already paged, from the newest.
        let skip: usize = cursor
            .and_then(|c| c.parse().ok())
            .unwrap_or(0)
            .min(all.len());
        let to = all.len() - skip;
        let from = to.saturating_sub(limit.max(1) as usize);
        let has_more = from > 0;
        let next = skip + (to - from);
        let page = all.drain(from..to);
        Ok(HistoryPage {
            messages: std::iter::once(parent)
                .chain(page)
                .map(api_message)
                .collect(),
            has_more,
            next_cursor: has_more.then(|| next.to_string()),
        })
    }

    pub(super) fn mark_read(&self, channel: &str, ts: &str) -> slack_api::Result<()> {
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

    pub(super) fn set_status(
        &self,
        text: &str,
        emoji: &str,
        expiration: i64,
    ) -> slack_api::Result<()> {
        if text.starts_with(REFUSED_STATUS) {
            return Err(slack_api::Error::Slack {
                code: "restricted_action".into(),
            });
        }
        let store = self.store.lock().unwrap();
        let fail = |_| slack_api::Error::Slack {
            code: "demo_store".into(),
        };
        let me = store
            .users(&[self.p.self_id().to_string()])
            .map_err(fail)?
            .pop()
            .ok_or(slack_api::Error::InvalidAuth)?;
        store
            .put_users(&[UserRecord {
                status_text: Some(text.into()),
                status_emoji: Some(emoji.into()),
                status_expiration: Some(expiration),
                ..me
            }])
            .map_err(fail)
    }
}
