//! Plain cache records. No secrets of ours live in any of them; a message's blocks can hold an
//! app's own (`ElementValue`).

#[derive(Debug, Clone, PartialEq)]
pub struct WorkspaceRecord {
    pub team_id: String,
    pub team_name: String,
    pub team_url: String,
    pub self_user_id: String,
    /// The team icon from userBoot, for the workspace rail.
    pub icon_url: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConversationKind {
    /// Public or private channel (see `is_private`).
    Channel,
    Im,
    Mpim,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ConversationRecord {
    pub id: String,
    pub name: String,
    pub kind: ConversationKind,
    pub is_private: bool,
    pub unread: bool,
    pub mentions: u32,
    pub latest_ts: Option<String>,
    /// User id of the other side of a direct message.
    pub dm_peer: Option<String>,
    /// User ids of a group direct message.
    pub mpim_members: Vec<String>,
    /// Slack's read cursor: the ts of the last message read.
    pub last_read: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct UserRecord {
    pub id: String,
    pub name: String,
    pub real_name: String,
    pub display_name: String,
    /// Profile image URL.
    pub avatar_url: Option<String>,
    pub is_bot: bool,
    /// A deactivated account.
    pub deleted: bool,
    pub title: Option<String>,
    /// IANA zone, such as `Europe/Brussels`.
    pub tz: Option<String>,
    /// Seconds east of UTC.
    pub tz_offset: Option<i32>,
    /// `Some("")` is a cleared status; `None` is unknown.
    pub status_text: Option<String>,
    /// `:name:`.
    pub status_emoji: Option<String>,
    /// Unix seconds; 0 never.
    pub status_expiration: Option<i64>,
    /// Profile image, 192 px.
    pub image_192: Option<String>,
}

/// What a message says about the bot that sent it.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BotRecord {
    /// The avatar as an emoji's `:name:`; it wins over `image`.
    pub emoji: Option<String>,
    /// The avatar as an image's URL.
    pub image: Option<String>,
    /// The bot's team, and the workflow step the message belongs to: a press of a control
    /// names them.
    pub team_id: Option<String>,
    pub function_execution_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MessageRecord {
    pub channel: String,
    pub ts: String,
    pub user: Option<String>,
    pub text: String,
    pub edited: bool,
    pub reply_count: u32,
    pub subtype: Option<String>,
    /// Bot or integration name, for messages without `user`.
    pub author_name: Option<String>,
    /// The bot and the app that posted the message.
    pub bot_id: Option<String>,
    pub app_id: Option<String>,
    /// Set on a message an app or bot sent.
    pub bot: Option<BotRecord>,
    /// Ts of the thread parent; equals `ts` on a parent, `None` outside threads.
    pub thread_ts: Option<String>,
    /// Ts of the newest reply, on a thread parent.
    pub latest_reply: Option<String>,
    /// Who replied, on a thread parent: up to five user ids.
    pub reply_users: Vec<String>,
    pub reactions: Vec<ReactionRecord>,
    pub files: Vec<FileRecord>,
    /// It had a file that was deleted. Kept as a file without an id in the same column.
    pub files_deleted: bool,
    /// Link unfurls, bot attachments and forwarded cards.
    pub attachments: Vec<crate::AttachmentRecord>,
    /// Block Kit blocks (bot messages).
    pub blocks: Vec<crate::BlockRecord>,
    /// Channels the message is pinned to.
    pub pinned_to: Vec<String>,
    /// The message's `rich_text` blocks as Slack's JSON (what composers send), for loading
    /// an edit; drawing uses `text`. Empty when none.
    pub rich_text: Vec<serde_json::Value>,
    /// On a reply also sent to the channel: its thread's parent. `None` when not known; a
    /// later write without it keeps the cached one. Empty when the parent is gone.
    pub root: Option<RootRecord>,
}

impl MessageRecord {
    /// The ts of the parent of a reply also sent to the channel.
    pub fn broadcast_of(&self) -> Option<&str> {
        let broadcast = self.subtype.as_deref() == Some("thread_broadcast");
        let root = self.thread_ts.as_deref().filter(|t| *t != self.ts);
        root.filter(|_| broadcast)
    }
}

/// What a reply also sent to the channel shows of its thread's parent.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RootRecord {
    pub text: String,
    /// File names; empty for a file without one.
    pub files: Vec<String>,
    /// The sender of a parent that is a `/me` message: its line names them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub me_by: Option<String>,
}

impl RootRecord {
    /// Of a cached or loaded parent; empty for a deleted one.
    pub fn of(parent: &MessageRecord) -> RootRecord {
        if parent.subtype.as_deref() == Some("tombstone") {
            return RootRecord::default();
        }
        let name = |f: &FileRecord| f.name.clone().or_else(|| f.title.clone());
        RootRecord {
            text: parent.text.clone(),
            files: (parent.files.iter())
                .map(|f| name(f).unwrap_or_default())
                .collect(),
            me_by: (parent.subtype.as_deref() == Some("me_message"))
                .then(|| parent.user.clone())
                .flatten(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ReactionRecord {
    pub name: String,
    pub count: u32,
    pub users: Vec<String>,
}

/// A file attached to a message. All but `id` may be missing.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FileRecord {
    pub id: String,
    /// The uploader; `None` while unknown.
    #[serde(default)]
    pub user: Option<String>,
    /// A picture's description (Slack's `alt_txt`).
    #[serde(default)]
    pub alt: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub mimetype: Option<String>,
    #[serde(default)]
    pub filetype: Option<String>,
    /// Bytes.
    #[serde(default)]
    pub size: Option<u64>,
    #[serde(default)]
    pub url_private: Option<String>,
    #[serde(default)]
    pub url_private_download: Option<String>,
    /// Thumbnails, smallest first.
    #[serde(default)]
    pub thumbs: Vec<ThumbRecord>,
    /// Image size in px.
    #[serde(default)]
    pub original_w: Option<u32>,
    #[serde(default)]
    pub original_h: Option<u32>,
    /// The file's page in the workspace (Copy link to file).
    #[serde(default)]
    pub permalink: Option<String>,
    /// Where Slack edits a post or snippet.
    #[serde(default)]
    pub edit_link: Option<String>,
    /// What playing it needs; empty for other files.
    #[serde(default)]
    pub clip: ClipRecord,
    /// `hosted`, `external`, `snippet`, `post` or `hidden_by_limit`.
    #[serde(default)]
    pub mode: Option<String>,
    /// Slack's `file_access`; none and `visible` are a file like any other.
    #[serde(default)]
    pub access: Option<String>,
    /// The first lines of a text file, cut to 5 of 400 characters.
    #[serde(default)]
    pub preview: Option<String>,
    /// Lines of the whole file.
    #[serde(default)]
    pub lines: Option<u32>,
    #[serde(default)]
    pub preview_is_truncated: bool,
    /// Kept outside Slack, such as a Google Doc: see [`FileRecord::kept_outside`].
    #[serde(default)]
    pub is_external: bool,
}

impl FileRecord {
    /// Its content is not on Slack's file host: it opens in the browser and is never fetched.
    pub fn kept_outside(&self) -> bool {
        let mode = self.mode.as_deref().unwrap_or("");
        self.is_external || matches!(mode, "external" | "post" | "space" | "docs")
    }
}

/// The video and audio fields of a file.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ClipRecord {
    #[serde(default)]
    pub subtype: Option<String>,
    #[serde(default)]
    pub mp4: Option<String>,
    #[serde(default)]
    pub mp4_low: Option<String>,
    #[serde(default)]
    pub aac: Option<String>,
    #[serde(default)]
    pub duration_ms: Option<u64>,
    /// Waveform samples.
    #[serde(default)]
    pub wave: Vec<u8>,
    /// A video's still frame and its size in px.
    #[serde(default)]
    pub thumb_video: Option<String>,
    #[serde(default)]
    pub thumb_video_w: Option<u32>,
    #[serde(default)]
    pub thumb_video_h: Option<u32>,
}

/// A file thumbnail: Slack's `thumb_<size>`, which fits a `size` px square.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ThumbRecord {
    pub size: u32,
    pub url: String,
    /// Its size in px, when Slack gave it.
    #[serde(default)]
    pub w: Option<u32>,
    #[serde(default)]
    pub h: Option<u32>,
}

/// A sidebar section from `users.channelSections.list`, in list order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SectionRecord {
    pub id: String,
    /// Empty for built-in sections.
    pub name: String,
    /// Bare emoji name, empty for none. Kept so a rename sends it back.
    pub emoji: String,
    /// The wire `type`: `standard`, `channels`, `direct_messages`, `stars`, ...
    pub kind: String,
    /// The next section in the sidebar; `None` on the tail.
    pub next_id: Option<String>,
    /// The section's conversations, in the order Slack listed them.
    pub channel_ids: Vec<String>,
}

/// An emoji you used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmojiUseRecord {
    /// Without colons or skin tone.
    pub name: String,
    pub count: u32,
    /// Unix milliseconds of the last use.
    pub used_at: i64,
}

/// A status you set before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusRecentRecord {
    /// `:name:`.
    pub emoji: String,
    pub text: String,
    /// When it clears, as the core writes it (`1h`, `today`).
    pub clear: String,
}

/// A message sent that Slack has not confirmed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutboxRecord {
    pub channel: String,
    pub thread_ts: Option<String>,
    pub user: Option<String>,
    /// When it was written.
    pub ts: String,
    /// As it is sent; with `files`, as its composer holds it.
    pub text: String,
    pub broadcast: bool,
    /// It waits for its files: after a quit its text goes back to its box.
    pub files: bool,
    /// JSON the core writes and reads: a document's blocks, GIFs and `client_msg_id`; with
    /// `files`, those not being posted yet.
    pub rich: Option<String>,
}
