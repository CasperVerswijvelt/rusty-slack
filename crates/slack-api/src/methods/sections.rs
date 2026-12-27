//! Sidebar sections (`users.channelSections.*`) and `users.prefs.set`.

use serde_json::{Value, json};

use crate::client::Client;
use crate::decode::missing;
use crate::error::Result;
use crate::types::{SectionsPage, StarsPage, need_str};

impl Client {
    /// One page of `users.channelSections.list`. Pass the previous page's `next_cursor`.
    pub async fn channel_sections(&self, cursor: Option<&str>) -> Result<SectionsPage> {
        let mut params = Vec::new();
        if let Some(cursor) = cursor {
            params.push(("cursor", cursor));
        }
        self.call("users.channelSections.list", &params).await
    }

    /// `stars.add` for a conversation (the sidebar star).
    pub async fn star_conversation(&self, channel: &str) -> Result<()> {
        self.call_ok("stars.add", &[("channel", channel)]).await
    }

    /// `stars.remove` for a conversation.
    pub async fn unstar_conversation(&self, channel: &str) -> Result<()> {
        self.call_ok("stars.remove", &[("channel", channel)]).await
    }

    /// One page of `stars.list`, from page 1; pass the previous page's `next_page`.
    pub async fn stars_list(&self, page: u32) -> Result<StarsPage> {
        let page = page.to_string();
        self.call("stars.list", &[("page", page.as_str()), ("count", "100")])
            .await
    }

    /// `users.channelSections.create`; `emoji` is a bare name, empty for none. Returns the new
    /// section's id, looked up when Slack made it but did not name it.
    pub async fn create_section(&self, name: &str, emoji: &str) -> Result<String> {
        const CREATE: &str = "users.channelSections.create";
        let read = |v: &Value| need_str(v, "channel_section_id");
        let params = [("name", name), ("emoji", emoji)];
        if let Some(id) = self.call_with(CREATE, &params, read).await? {
            return Ok(id);
        }
        let (mut cursor, mut newest) = (None, None);
        loop {
            let page = self.channel_sections(cursor.as_deref()).await?;
            let made = page.sections.into_iter().filter(|s| s.name == name);
            newest = made.chain(newest).max_by_key(|s| s.last_updated);
            // A cursor that comes back would go on forever.
            if page.next_cursor.is_none() || page.next_cursor == cursor {
                break;
            }
            cursor = page.next_cursor;
        }
        newest
            .map(|s| s.id)
            .ok_or_else(|| missing(CREATE, "channel_section_id"))
    }

    /// `users.channelSections.set`. It clears omitted keys, so the section's `emoji` (bare
    /// name, empty for none) is sent back.
    pub async fn rename_section(&self, id: &str, name: &str, emoji: &str) -> Result<()> {
        let params = [("channel_section_id", id), ("name", name), ("emoji", emoji)];
        self.call_ok("users.channelSections.set", &params).await
    }

    pub async fn delete_section(&self, id: &str) -> Result<()> {
        self.call_ok(
            "users.channelSections.delete",
            &[("channel_section_id", id)],
        )
        .await
    }

    /// `users.channelSections.channels.bulkUpdate`: each pair is a section id and the
    /// channel ids to insert into or remove from it. A move sends both sides in one call;
    /// an empty side is left out.
    pub async fn move_channels(
        &self,
        insert: &[(String, Vec<String>)],
        remove: &[(String, Vec<String>)],
    ) -> Result<()> {
        let side = |pairs: &[(String, Vec<String>)]| {
            let entries: Vec<_> = pairs
                .iter()
                .map(|(id, channels)| json!({"channel_section_id": id, "channel_ids": channels}))
                .collect();
            serde_json::Value::from(entries).to_string()
        };
        let (insert_json, remove_json) = (side(insert), side(remove));
        let mut params = Vec::new();
        if !insert.is_empty() {
            params.push(("insert", insert_json.as_str()));
        }
        if !remove.is_empty() {
            params.push(("remove", remove_json.as_str()));
        }
        self.call_ok("users.channelSections.channels.bulkUpdate", &params)
            .await
    }

    /// `users.prefs.set`: one pref, such as `channel_sort`.
    pub async fn prefs_set(&self, name: &str, value: &str) -> Result<()> {
        self.call_ok("users.prefs.set", &[("name", name), ("value", value)])
            .await
    }
}
