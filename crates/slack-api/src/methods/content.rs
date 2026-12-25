//! Content features: status and prefs, pins, bookmarks, forward, hiding an unfurl and
//! scheduled messages. Several are web-only or unprobed with a session token; the docs
//! reference ("Phase 7: content features") says which.

use serde_json::{Map, Value, json};

use crate::client::{Client, ok_if_code};
use crate::error::{Error, Result};
use crate::types::{Bookmark, BookmarkChange, PinnedItem, ScheduledMessage};

impl Client {
    /// `users.profile.set` with a sparse `profile`: the status text, emoji (`:name:`) and
    /// expiration (unix seconds, 0 never). Empty text and emoji clear it.
    pub async fn users_profile_set_status(
        &self,
        text: &str,
        emoji: &str,
        expiration: i64,
    ) -> Result<()> {
        let profile = json!({
            "status_text": text,
            "status_emoji": emoji,
            "status_expiration": expiration,
        })
        .to_string();
        self.call_ok("users.profile.set", &[("profile", profile.as_str())])
            .await
    }

    /// `users.prefs.get` (web-only) for the named prefs, as Slack sent them (values are
    /// often JSON text). A reply without a `prefs` object gives an empty map.
    pub async fn users_prefs_get(&self, names: &[&str]) -> Result<Map<String, Value>> {
        let names = names.join(",");
        let body: Value = self
            .call("users.prefs.get", &[("prefs", names.as_str())])
            .await?;
        Ok(match body.get("prefs") {
            Some(Value::Object(prefs)) => prefs.clone(),
            _ => Map::new(),
        })
    }

    /// `pins.add`. Already pinned counts as done.
    pub async fn pins_add(&self, channel: &str, ts: &str) -> Result<()> {
        let params = [("channel", channel), ("timestamp", ts)];
        ok_if_code(self.call_ok("pins.add", &params).await, "already_pinned")
    }

    /// `pins.remove`. Not pinned counts as done.
    pub async fn pins_remove(&self, channel: &str, ts: &str) -> Result<()> {
        let params = [("channel", channel), ("timestamp", ts)];
        ok_if_code(self.call_ok("pins.remove", &params).await, "no_pin")
    }

    /// `pins.list`: the pinned messages, newest first as Slack sends them. Files and file
    /// comments are left out.
    pub async fn pins_list(&self, channel: &str) -> Result<Vec<PinnedItem>> {
        let body: Value = self.call("pins.list", &[("channel", channel)]).await?;
        Ok(PinnedItem::list_from(&body))
    }

    /// `bookmarks.list`, in rank order. Sends the channel as both `channel` (web client) and
    /// `channel_id` (documented): which one a session needs is unprobed.
    pub async fn bookmarks_list(&self, channel: &str) -> Result<Vec<Bookmark>> {
        let params = [
            ("channel", channel),
            ("channel_id", channel),
            ("include_folders", "true"),
        ];
        let body: Value = self.call("bookmarks.list", &params).await?;
        Ok(Bookmark::list_from(&body))
    }

    /// `bookmarks.add` of a link (`emoji` as `:name:`), in folder `parent` when given. The new
    /// bookmark when Slack returns it.
    pub async fn bookmarks_add(
        &self,
        channel: &str,
        title: &str,
        link: &str,
        emoji: Option<&str>,
        parent: Option<&str>,
    ) -> Result<Option<Bookmark>> {
        let mut params = vec![
            ("channel", channel),
            ("channel_id", channel),
            ("title", title),
            ("type", "link"),
            ("link", link),
        ];
        params.extend(emoji.map(|e| ("emoji", e)));
        params.extend(parent.map(|p| ("parent_id", p)));
        self.bookmark_call("bookmarks.add", &params).await
    }

    /// `bookmarks.add` of a folder (`emoji` as `:name:`). The new one when Slack returns it.
    pub async fn bookmarks_add_folder(
        &self,
        channel: &str,
        title: &str,
        emoji: Option<&str>,
    ) -> Result<Option<Bookmark>> {
        let mut params = vec![
            ("channel", channel),
            ("channel_id", channel),
            ("title", title),
            ("type", "local_folder"),
        ];
        params.extend(emoji.map(|e| ("emoji", e)));
        self.bookmark_call("bookmarks.add", &params).await
    }

    /// `bookmarks.edit`. The bookmark as it is now when Slack returns it.
    pub async fn bookmarks_edit(
        &self,
        channel: &str,
        id: &str,
        change: &BookmarkChange,
    ) -> Result<Option<Bookmark>> {
        let mut params = vec![
            ("channel", channel),
            ("channel_id", channel),
            ("bookmark", id),
            ("bookmark_id", id),
            ("title", change.title.as_str()),
        ];
        params.extend(change.link.as_deref().map(|l| ("link", l)));
        params.extend(change.emoji.as_deref().map(|e| ("emoji", e)));
        self.bookmark_call("bookmarks.edit", &params).await
    }

    /// `bookmarks.remove`: a folder goes with its links. One already gone counts as done.
    pub async fn bookmarks_remove(&self, channel: &str, id: &str) -> Result<()> {
        let params = [
            ("channel", channel),
            ("channel_id", channel),
            ("bookmark", id),
            ("bookmark_id", id),
        ];
        ok_if_code(self.call_ok("bookmarks.remove", &params).await, "not_found")
    }

    async fn bookmark_call(
        &self,
        method: &str,
        params: &[(&str, &str)],
    ) -> Result<Option<Bookmark>> {
        let body: Value = self.call(method, params).await?;
        Ok(body.get("bookmark").and_then(Bookmark::from_value))
    }

    /// `chat.shareMessage` (web-only): forwards the message `ts` of `channel` to
    /// `share_channel` with `text` as the note (empty for none). The new message's ts.
    pub async fn chat_share_message(
        &self,
        channel: &str,
        ts: &str,
        share_channel: &str,
        text: &str,
    ) -> Result<String> {
        let params = [
            ("channel", channel),
            ("timestamp", ts),
            ("share_channel", share_channel),
            ("text", text),
            ("_x_reason", "sendShareMessage"),
        ];
        let body: Value = self.call("chat.shareMessage", &params).await?;
        crate::types::str_at(&body, "ts").ok_or_else(|| missing("ts"))
    }

    /// `chat.deleteAttachment` (web-only, own messages): hides attachment `attachment_id`
    /// (its `id`, which Slack renumbers after a removal).
    pub async fn chat_delete_attachment(
        &self,
        channel: &str,
        ts: &str,
        attachment_id: i64,
    ) -> Result<()> {
        let id = attachment_id.to_string();
        let params = [
            ("channel", channel),
            ("ts", ts),
            ("attachment", id.as_str()),
            ("_x_reason", "delete-single-attachment"),
        ];
        self.call_ok("chat.deleteAttachment", &params).await
    }

    /// `chat.scheduleMessage` at `post_at` (unix seconds), a reply when `thread_ts`.
    pub async fn chat_schedule_message(
        &self,
        channel: &str,
        post_at: i64,
        text: &str,
        thread_ts: Option<&str>,
    ) -> Result<ScheduledMessage> {
        let at = post_at.to_string();
        let mut params = vec![
            ("channel", channel),
            ("post_at", at.as_str()),
            ("text", text),
        ];
        if let Some(thread_ts) = thread_ts {
            params.push(("thread_ts", thread_ts));
        }
        let body: Value = self.call("chat.scheduleMessage", &params).await?;
        ScheduledMessage::from_schedule(&body, channel, post_at, text)
            .ok_or_else(|| missing("scheduled_message_id"))
    }

    /// One page of `chat.scheduledMessages.list` (only messages scheduled through
    /// `chat.scheduleMessage`) and the cursor of the next page.
    pub async fn chat_scheduled_list(
        &self,
        cursor: Option<&str>,
    ) -> Result<(Vec<ScheduledMessage>, Option<String>)> {
        let mut params = Vec::new();
        if let Some(cursor) = cursor {
            params.push(("cursor", cursor));
        }
        let body: Value = self.call("chat.scheduledMessages.list", &params).await?;
        Ok(ScheduledMessage::page_from(&body))
    }

    /// `chat.deleteScheduledMessage`.
    pub async fn chat_delete_scheduled(&self, channel: &str, id: &str) -> Result<()> {
        let params = [("channel", channel), ("scheduled_message_id", id)];
        self.call_ok("chat.deleteScheduledMessage", &params).await
    }
}

/// A reply that lacks a field the call cannot go on without.
fn missing(field: &str) -> Error {
    Error::Decode(serde::de::Error::custom(format!("no {field} in the reply")))
}
