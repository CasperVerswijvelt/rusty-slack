//! Threads view, activity feed and `messages.list`.

use std::collections::HashMap;

use serde_json::{Value, json};

use crate::client::Client;
use crate::decode::{Read, at};
use crate::error::{Error, Result};
use crate::types::{ActivityEntry, ActivityPage, Message, ThreadsView, items_at};

/// `messages.list` refuses more channels per call (`too_many_channels`).
const MESSAGES_LIST_CHANNELS: usize = 8;

impl Client {
    /// `subscriptions.thread.getView`, all threads. For the next page pass the
    /// `latest_reply` of the last thread of the previous page as `current_ts`.
    pub async fn threads_view(&self, current_ts: Option<&str>, limit: u32) -> Result<ThreadsView> {
        let limit = limit.to_string();
        let mut params = vec![
            ("limit", limit.as_str()),
            ("fetch_threads_state", "true"),
            ("priority_mode", "all"),
        ];
        if let Some(ts) = current_ts {
            params.push(("current_ts", ts));
        }
        self.call("subscriptions.thread.getView", &params).await
    }

    /// `subscriptions.thread.mark`: marks the thread read up to `ts`, or unread from it.
    pub async fn thread_mark(
        &self,
        channel: &str,
        thread_ts: &str,
        ts: &str,
        read: bool,
    ) -> Result<()> {
        let params = [
            ("channel", channel),
            ("thread_ts", thread_ts),
            ("ts", ts),
            ("read", if read { "1" } else { "0" }),
        ];
        self.call_ok("subscriptions.thread.mark", &params).await
    }

    /// One page of `activity.feed`, newest first. `types` are wire item types, such as
    /// `at_user` or `thread_v2`.
    pub async fn activity_feed(
        &self,
        types: &[&str],
        cursor: Option<&str>,
        limit: u32,
    ) -> Result<ActivityPage> {
        let (types, limit) = (types.join(","), limit.to_string());
        let mut params = vec![
            ("types", types.as_str()),
            ("mode", "chrono_v1"),
            ("limit", limit.as_str()),
        ];
        if let Some(cursor) = cursor {
            params.push(("cursor", cursor));
        }
        self.call("activity.feed", &params).await
    }

    /// `activity.markRead`, or `activity.markUnread` when `read` is false.
    pub async fn activity_mark(&self, entries: &[ActivityEntry], read: bool) -> Result<()> {
        let method = if read {
            "activity.markRead"
        } else {
            "activity.markUnread"
        };
        let entries = serde_json::to_string(entries)?;
        self.call_ok(method, &[("entries", entries.as_str())]).await
    }

    /// `messages.list`: the messages at the given timestamps, by channel. Asks 8 channels
    /// per call; messages Slack does not return are missing from the map.
    pub async fn messages_list(
        &self,
        ids: &[(String, Vec<String>)],
    ) -> Result<HashMap<String, Vec<Message>>> {
        let mut found: HashMap<String, Vec<Message>> = HashMap::new();
        let mut failed = None;
        for chunk in ids.chunks(MESSAGES_LIST_CHANNELS) {
            let message_ids: Vec<_> = chunk
                .iter()
                .map(|(channel, ts)| json!({"channel": channel, "timestamps": ts}))
                .collect();
            let message_ids = Value::from(message_ids).to_string();
            let params = [
                ("message_ids", message_ids.as_str()),
                ("org_wide_aware", "true"),
            ];
            let reply: Value = match self.call("messages.list", &params).await {
                Ok(reply) => reply,
                Err(e @ Error::InvalidAuth) => return Err(e),
                Err(e) => {
                    failed = Some(e);
                    continue;
                }
            };
            for (channel, messages) in at("messages.list", || by_channel(&reply)) {
                found.entry(channel).or_default().extend(messages);
            }
        }
        // Chunks that loaded are kept; the error only when none did.
        match failed {
            Some(e) if found.is_empty() => Err(e),
            _ => Ok(found),
        }
    }
}

/// The messages of a `messages.list` reply, by channel.
pub(crate) fn by_channel(reply: &Value) -> Vec<(String, Vec<Message>)> {
    let data = reply.get("messages_data").and_then(Value::as_object);
    let read = |(channel, entry): (&String, &Value)| {
        (channel.clone(), items_at(entry, "messages", Message::read))
    };
    data.into_iter().flatten().map(read).collect()
}
