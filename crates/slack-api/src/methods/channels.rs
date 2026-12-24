//! Saved for later (`saved.*`, web only), channel browsing and membership, `files.list` and `files.info`.

use serde::Deserialize;

use crate::client::Client;
use crate::error::{Error, Result};
use crate::types::{
    ChannelInfo, ChannelListing, ChannelsPage, FileEntry, FileInfo, FileTypes, FilesPage,
    FilesQuery, SavedFilter, SavedItem, SavedPage, SavedUpdate,
};

impl Client {
    /// One page of `saved.list`. Pass the previous page's `next_cursor`.
    pub async fn saved_list(&self, filter: SavedFilter, cursor: Option<&str>) -> Result<SavedPage> {
        let mut params = vec![
            ("filter", filter.param()),
            ("limit", "50"),
            ("include_tombstones", "true"),
        ];
        if let Some(cursor) = cursor {
            params.push(("cursor", cursor));
        }
        self.call("saved.list", &params).await
    }

    /// Save a message, with an optional reminder time (unix seconds).
    pub async fn saved_add(&self, channel: &str, ts: &str, due: Option<i64>) -> Result<SavedItem> {
        let due = due.map(|d| d.to_string());
        let mut params = vec![("item_type", "message"), ("item_id", channel), ("ts", ts)];
        if let Some(due) = due.as_deref() {
            params.push(("date_due", due));
        }
        self.call("saved.add", &params).await
    }

    pub async fn saved_update(&self, channel: &str, ts: &str, update: SavedUpdate) -> Result<()> {
        let mut params = vec![("item_type", "message"), ("item_id", channel), ("ts", ts)];
        let due;
        match update {
            SavedUpdate::Complete => params.push(("mark", "completed")),
            SavedUpdate::Uncomplete => params.push(("mark", "uncompleted")),
            SavedUpdate::Due(at) => {
                due = at.unwrap_or(0).to_string();
                params.push(("date_due", &due));
            }
        }
        self.call_ok("saved.update", &params).await
    }

    pub async fn saved_delete(&self, channel: &str, ts: &str) -> Result<()> {
        let params = [("item_type", "message"), ("item_id", channel), ("ts", ts)];
        self.call_ok("saved.delete", &params).await
    }

    /// One page of the team's channels (`conversations.list`): `listing` says which.
    pub async fn conversations_list(
        &self,
        cursor: Option<&str>,
        limit: u32,
        listing: ChannelListing,
    ) -> Result<ChannelsPage> {
        let limit = limit.to_string();
        let types = if listing.private {
            "public_channel,private_channel"
        } else {
            "public_channel"
        };
        let exclude_archived = if listing.archived { "false" } else { "true" };
        let mut params = vec![
            ("types", types),
            ("exclude_archived", exclude_archived),
            ("limit", limit.as_str()),
        ];
        if let Some(cursor) = cursor {
            params.push(("cursor", cursor));
        }
        self.call("conversations.list", &params).await
    }

    pub async fn join(&self, channel: &str) -> Result<ChannelInfo> {
        self.call("conversations.join", &[("channel", channel)])
            .await
    }

    /// `conversations.leave`. Not being in the channel already is not an error.
    pub async fn leave(&self, channel: &str) -> Result<()> {
        match self
            .call_ok("conversations.leave", &[("channel", channel)])
            .await
        {
            Err(Error::Slack { code }) if code == "not_in_channel" => Ok(()),
            other => other,
        }
    }

    /// `conversations.close` of a DM or group DM. One already closed is not an error.
    pub async fn conversations_close(&self, channel: &str) -> Result<()> {
        match self
            .call_ok("conversations.close", &[("channel", channel)])
            .await
        {
            Err(Error::Slack { code }) if code == "already_closed" => Ok(()),
            other => other,
        }
    }

    /// `conversations.create`. Errors such as `name_taken` come back as [`Error::Slack`].
    pub async fn create_channel(&self, name: &str, private: bool) -> Result<ChannelInfo> {
        let private = if private { "true" } else { "false" };
        self.call(
            "conversations.create",
            &[("name", name), ("is_private", private)],
        )
        .await
    }

    /// `conversations.open`: the DM or group DM with these users (opened if needed).
    /// Returns its channel id.
    pub async fn open_conversation(&self, users: &[String]) -> Result<String> {
        #[derive(Deserialize)]
        struct Opened {
            channel: OpenedChannel,
        }
        #[derive(Deserialize)]
        struct OpenedChannel {
            id: String,
        }
        let users = users.join(",");
        let opened: Opened = self
            .call(
                "conversations.open",
                &[("users", users.as_str()), ("return_im", "true")],
            )
            .await?;
        Ok(opened.channel.id)
    }

    /// `conversations.open` of the closed DM or group DM `channel`, by its id.
    pub async fn resume_conversation(&self, channel: &str) -> Result<()> {
        self.call_ok("conversations.open", &[("channel", channel)])
            .await
    }

    /// One page of `files.list` (1-based).
    pub async fn files_list(&self, query: &FilesQuery) -> Result<FilesPage> {
        let number = |n: u32| (n > 0).then(|| n.to_string());
        let (page, count) = (number(query.page), number(query.count));
        let params: Vec<(&str, &str)> = [
            ("channel", query.channel.as_deref()),
            ("user", query.user.as_deref()),
            ("types", query.types.map(FileTypes::id)),
            ("page", page.as_deref()),
            ("count", count.as_deref()),
        ]
        .into_iter()
        .filter_map(|(key, value)| Some((key, value?)))
        .collect();
        self.call("files.list", &params).await
    }

    /// `files.info`: one file, with where it was shared.
    pub async fn files_info(&self, file_id: &str) -> Result<FileEntry> {
        let info: FileInfo = self.call("files.info", &[("file", file_id)]).await?;
        Ok(info.0)
    }
}
