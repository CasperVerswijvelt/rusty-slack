//! Conversation details and management: info, members, invite, kick, rename, topic,
//! purpose, archive, unarchive, permissions and presence. Documented methods except
//! `permissions.info` (web-only); the docs reference ("Phase 8", "Conversation details")
//! has the shapes and errors. A Slack error keeps its code.

use serde_json::Value;

use crate::client::Client;
use crate::error::Result;
use crate::types::{ConversationInfo, OwnPresence, next_cursor, str_at, strs_at};

impl Client {
    /// `conversations.info` with the member count.
    pub async fn conversation_info(&self, channel: &str) -> Result<ConversationInfo> {
        let params = [("channel", channel), ("include_num_members", "true")];
        let read = ConversationInfo::from_reply;
        self.call_for("conversations.info", &params, "channel", read)
            .await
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
        let read = |v: &Value| (strs_at(v, "members"), next_cursor(v));
        self.call_with("conversations.members", &params, read).await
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

    /// `conversations.rename`; the name Slack stored (it normalises what was sent), or
    /// what was sent when it does not say.
    pub async fn conversation_rename(&self, channel: &str, name: &str) -> Result<String> {
        let params = [("channel", channel), ("name", name)];
        let read = |v: &Value| v.get("channel").and_then(|c| str_at(c, "name"));
        let stored = self.call_with("conversations.rename", &params, read);
        Ok(stored.await?.unwrap_or_else(|| name.to_owned()))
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
        let read = |v: &Value| strs_at(v, "allowed");
        self.call_with("permissions.info", &params, read).await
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
        let (read, needs) = (OwnPresence::from_reply, "presence or manual_away");
        self.call_for("users.getPresence", &[], needs, read).await
    }
}
