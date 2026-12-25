//! Conversation details and management: info, members, invite, kick, rename, topic,
//! purpose, archive, unarchive, permissions and presence. Documented methods except
//! `permissions.info` (web-only); the docs reference ("Phase 8", "Conversation details")
//! has the shapes and errors. A Slack error keeps its code.

use serde_json::Value;

use crate::client::Client;
use crate::error::{Error, Result};
use crate::gateway::Presence;
use crate::types::{ConversationInfo, OwnPresence, next_cursor, str_at, strs_at};

impl Client {
    /// `conversations.info` with the member count.
    pub async fn conversation_info(&self, channel: &str) -> Result<ConversationInfo> {
        let params = [("channel", channel), ("include_num_members", "true")];
        let body: Value = self.call("conversations.info", &params).await?;
        ConversationInfo::from_reply(&body).ok_or_else(|| missing("channel"))
    }

    /// One page of `conversations.members` (user ids) and the cursor of the next, if any.
    pub async fn conversation_members(
        &self,
        channel: &str,
        cursor: Option<&str>,
    ) -> Result<(Vec<String>, Option<String>)> {
        let mut params = vec![("channel", channel), ("limit", "200")];
        if let Some(cursor) = cursor {
            params.push(("cursor", cursor));
        }
        let body: Value = self.call("conversations.members", &params).await?;
        Ok((strs_at(&body, "members"), next_cursor(&body)))
    }

    /// `conversations.invite` of `users` (ids, sent comma separated).
    pub async fn conversation_invite(&self, channel: &str, users: &[String]) -> Result<()> {
        let users = users.join(",");
        let params = [("channel", channel), ("users", users.as_str())];
        self.call_ok("conversations.invite", &params).await
    }

    /// `conversations.kick`: removes `user` from the channel.
    pub async fn conversation_kick(&self, channel: &str, user: &str) -> Result<()> {
        let params = [("channel", channel), ("user", user)];
        self.call_ok("conversations.kick", &params).await
    }

    /// `conversations.rename`; the name Slack stored (it normalises what was sent).
    pub async fn conversation_rename(&self, channel: &str, name: &str) -> Result<String> {
        let params = [("channel", channel), ("name", name)];
        let body: Value = self.call("conversations.rename", &params).await?;
        body.get("channel")
            .and_then(|c| str_at(c, "name"))
            .ok_or_else(|| missing("channel.name"))
    }

    /// `conversations.setTopic`.
    pub async fn set_topic(&self, channel: &str, topic: &str) -> Result<()> {
        let params = [("channel", channel), ("topic", topic)];
        self.call_ok("conversations.setTopic", &params).await
    }

    /// `conversations.setPurpose`.
    pub async fn set_purpose(&self, channel: &str, purpose: &str) -> Result<()> {
        let params = [("channel", channel), ("purpose", purpose)];
        self.call_ok("conversations.setPurpose", &params).await
    }

    /// `conversations.archive`.
    pub async fn archive(&self, channel: &str) -> Result<()> {
        self.call_ok("conversations.archive", &[("channel", channel)])
            .await
    }

    /// `conversations.unarchive`: the caller becomes a member.
    pub async fn unarchive(&self, channel: &str) -> Result<()> {
        self.call_ok("conversations.unarchive", &[("channel", channel)])
            .await
    }

    /// `permissions.info` (web-only): which of `names` (such as `RENAME_CHANNEL`) `user` may
    /// do, in `channel` when given (left out for a DM).
    pub async fn permissions_info(
        &self,
        user: &str,
        channel: Option<&str>,
        names: &[&str],
    ) -> Result<Vec<String>> {
        let names = serde_json::to_string(names)?;
        let mut params = vec![("user_id", user), ("permissions", names.as_str())];
        if let Some(channel) = channel {
            params.push(("channel_id", channel));
        }
        let body: Value = self.call("permissions.info", &params).await?;
        Ok(strs_at(&body, "allowed"))
    }

    /// `users.setPresence`: `away`, or `auto` to follow activity again.
    pub async fn set_presence(&self, away: bool) -> Result<()> {
        let presence = if away { "away" } else { "auto" };
        self.call_ok("users.setPresence", &[("presence", presence)])
            .await
    }

    /// `users.getPresence` of the caller. A reply that does not say whether away was set by
    /// hand is an error, not a no.
    pub async fn users_get_presence(&self) -> Result<OwnPresence> {
        let body: Value = self.call("users.getPresence", &[]).await?;
        let manual_away = body.get("manual_away").and_then(Value::as_bool);
        Ok(OwnPresence {
            presence: Presence::parse(&body).ok_or_else(|| missing("presence"))?,
            manual_away: manual_away.ok_or_else(|| missing("manual_away"))?,
        })
    }
}

/// A reply that lacks a field the call cannot go on without.
fn missing(field: &str) -> Error {
    Error::Decode(serde::de::Error::custom(format!("no {field} in the reply")))
}
