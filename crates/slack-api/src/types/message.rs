//! Messages with their files and reactions, and the pages they come in.

use serde::Deserialize;

use super::{
    Attachment, Block, MessageIcons, RichTextBlock, attachments, blocks, lenient_bool, lenient_num,
    lenient_nums, lenient_str, nullable, opt_ts, rich_text, str_at,
};

/// One page of `conversations.history` (newest message first) or of
/// `conversations.replies` (parent first, then replies oldest first).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(from = "RawHistory")]
pub struct HistoryPage {
    pub messages: Vec<Message>,
    pub has_more: bool,
    /// Cursor for the next (older) page; `None` on the last page.
    pub next_cursor: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(from = "RawMessage")]
pub struct Message {
    pub ts: String,
    /// Author. Bot messages in history carry their bot user here plus `bot_id`; a gateway
    /// `bot_message` has none and carries `bot_id` and `username` instead.
    pub user: Option<String>,
    pub text: String,
    pub edited: bool,
    pub reply_count: u32,
    pub thread_ts: Option<String>,
    /// Ts of the newest reply, on a thread parent.
    pub latest_reply: Option<String>,
    /// Up to five ids of who replied, on a thread parent.
    pub reply_users: Vec<String>,
    /// `channel_join`, `bot_message` and so on. `None` for a plain message.
    pub subtype: Option<String>,
    pub bot_id: Option<String>,
    /// The app that posted the message.
    pub app_id: Option<String>,
    /// The team of the bot (`bot_profile.team_id`).
    pub bot_team_id: Option<String>,
    /// The workflow step the message belongs to; a press of its controls names it.
    pub function_execution_id: Option<String>,
    pub username: Option<String>,
    pub icons: MessageIcons,
    pub reactions: Vec<Reaction>,
    /// Attached files. Deleted (`mode: tombstone`), hidden (`hidden_by_limit`)
    /// and id-less entries are left out. `None` when the payload has no `files` key
    /// (or null), so a partial update can keep the known files; `Some(empty)` when
    /// every listed file was filtered out (the last file was deleted).
    pub files: Option<Vec<File>>,
    /// The payload marks a file of it as deleted (`mode: tombstone`), unlike one past the plan's
    /// limit.
    pub files_deleted: bool,
    /// Attachments (unfurls, bot cards, forwards). `None` when the payload has no
    /// `attachments` array (a `message_replied` parent has none), so a partial update keeps
    /// the known ones; `Some(empty)` when the last one was removed.
    pub attachments: Option<Vec<Attachment>>,
    /// Block Kit blocks, `rich_text` left out. `None` like `attachments`.
    pub blocks: Option<Vec<Block>>,
    /// The `rich_text` blocks of `blocks` (what composers send); empty when none.
    pub rich_text: Vec<RichTextBlock>,
    /// The sender's id for the message, echoed back by the gateway.
    pub client_msg_id: Option<String>,
    /// Shown only to the viewer (a gateway ephemeral, never in history).
    pub is_ephemeral: bool,
    /// Ids of the channels the message is pinned to.
    pub pinned_to: Vec<String>,
    /// On a thread parent: whether you follow the thread. `None` when Slack does not say.
    pub subscribed: Option<bool>,
    /// On a reply: who wrote the thread's parent.
    pub parent_user_id: Option<String>,
    /// On a reply also sent to the channel: what its thread's parent says. `None` when absent
    /// or not an object with a `ts`.
    pub root: Option<Root>,
}

/// The parent of a thread, as a `thread_broadcast` carries it. Only what a preview needs; it
/// holds no `root` of its own.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Root {
    pub ts: String,
    pub text: String,
    /// Names (else titles) of its files; empty for a file without either.
    pub files: Vec<String>,
}

fn root_of(v: &serde_json::Value) -> Option<Root> {
    // A deleted parent says nothing.
    if str_at(v, "subtype").as_deref() == Some("tombstone") {
        return None;
    }
    let files = v.get("files").and_then(|f| f.as_array());
    Some(Root {
        ts: str_at(v, "ts")?,
        text: str_at(v, "text").unwrap_or_default(),
        files: (files.into_iter().flatten())
            .filter(|f| f.is_object() && mode(f) != Some("tombstone"))
            .map(|f| {
                str_at(f, "name")
                    .or_else(|| str_at(f, "title"))
                    .unwrap_or_default()
            })
            .collect(),
    })
}

/// A file attached to a message. All but `id` may be missing; a number or
/// clip field of the wrong type reads as missing.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct File {
    pub id: String,
    /// The uploader.
    #[serde(default, deserialize_with = "lenient_str")]
    pub user: Option<String>,
    /// A picture's description, as its uploader wrote it.
    #[serde(default, deserialize_with = "lenient_str")]
    pub alt_txt: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub mimetype: Option<String>,
    #[serde(default)]
    pub filetype: Option<String>,
    /// Bytes.
    #[serde(default, deserialize_with = "lenient_num")]
    pub size: Option<u64>,
    #[serde(default)]
    pub url_private: Option<String>,
    #[serde(default)]
    pub url_private_download: Option<String>,
    #[serde(default)]
    pub thumb_360: Option<String>,
    #[serde(default)]
    pub thumb_480: Option<String>,
    #[serde(default)]
    pub thumb_720: Option<String>,
    /// Thumbnail and original sizes in px.
    #[serde(default, deserialize_with = "lenient_num")]
    pub thumb_360_w: Option<u32>,
    #[serde(default, deserialize_with = "lenient_num")]
    pub thumb_360_h: Option<u32>,
    #[serde(default, deserialize_with = "lenient_num")]
    pub thumb_480_w: Option<u32>,
    #[serde(default, deserialize_with = "lenient_num")]
    pub thumb_480_h: Option<u32>,
    #[serde(default, deserialize_with = "lenient_num")]
    pub thumb_720_w: Option<u32>,
    #[serde(default, deserialize_with = "lenient_num")]
    pub thumb_720_h: Option<u32>,
    #[serde(default, deserialize_with = "lenient_num")]
    pub original_w: Option<u32>,
    #[serde(default, deserialize_with = "lenient_num")]
    pub original_h: Option<u32>,
    /// The file's page in the workspace.
    #[serde(default)]
    pub permalink: Option<String>,
    /// `hosted`, `external`, `snippet` or `post`.
    #[serde(default, deserialize_with = "lenient_str")]
    pub mode: Option<String>,
    /// The first few lines of a text file, plain, each maybe cut.
    #[serde(default, deserialize_with = "lenient_str")]
    pub preview: Option<String>,
    /// Lines of a text file.
    #[serde(default, deserialize_with = "lenient_num")]
    pub lines: Option<u32>,
    #[serde(default, deserialize_with = "lenient_bool")]
    pub preview_is_truncated: bool,
    /// Kept outside Slack, such as a Google Doc.
    #[serde(default, deserialize_with = "lenient_bool")]
    pub is_external: bool,
    /// `slack_audio` or `slack_video` for a clip recorded in Slack.
    #[serde(default, deserialize_with = "lenient_str")]
    pub subtype: Option<String>,
    /// Transcoded video and audio.
    #[serde(default, deserialize_with = "lenient_str")]
    pub mp4: Option<String>,
    #[serde(default, deserialize_with = "lenient_str")]
    pub mp4_low: Option<String>,
    #[serde(default, deserialize_with = "lenient_str")]
    pub aac: Option<String>,
    #[serde(default, deserialize_with = "lenient_num")]
    pub duration_ms: Option<u64>,
    /// A voice clip's loudness over time.
    #[serde(default, deserialize_with = "lenient_nums")]
    pub audio_wave_samples: Option<Vec<u64>>,
    /// A video's still frame and its size in px.
    #[serde(default, deserialize_with = "lenient_str")]
    pub thumb_video: Option<String>,
    #[serde(default, deserialize_with = "lenient_num")]
    pub thumb_video_w: Option<u32>,
    #[serde(default, deserialize_with = "lenient_num")]
    pub thumb_video_h: Option<u32>,
}

/// One emoji reaction on a message. `users` may hold fewer ids than `count`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Reaction {
    /// Emoji name without colons, such as `+1` or `wave::skin-tone-2`.
    pub name: String,
    #[serde(default, deserialize_with = "nullable")]
    pub count: u32,
    #[serde(default, deserialize_with = "nullable")]
    pub users: Vec<String>,
}

#[derive(Deserialize)]
struct RawHistory {
    #[serde(default)]
    messages: Vec<Message>,
    #[serde(default)]
    has_more: bool,
    #[serde(default)]
    response_metadata: Option<RawMetadata>,
}

#[derive(Deserialize)]
struct RawMetadata {
    #[serde(default)]
    next_cursor: Option<String>,
}

impl From<RawHistory> for HistoryPage {
    fn from(raw: RawHistory) -> Self {
        Self {
            messages: raw.messages,
            has_more: raw.has_more,
            next_cursor: raw
                .response_metadata
                .and_then(|m| m.next_cursor)
                .filter(|c| !c.is_empty()),
        }
    }
}

#[derive(Deserialize)]
struct RawMessage {
    ts: String,
    #[serde(default)]
    user: Option<String>,
    #[serde(default)]
    text: String,
    #[serde(default)]
    edited: Option<serde::de::IgnoredAny>,
    #[serde(default)]
    reply_count: u32,
    #[serde(default)]
    thread_ts: Option<String>,
    #[serde(default, deserialize_with = "opt_ts")]
    latest_reply: Option<String>,
    #[serde(default)]
    reply_users: Option<serde_json::Value>,
    #[serde(default)]
    subtype: Option<String>,
    #[serde(default)]
    bot_id: Option<String>,
    #[serde(default)]
    app_id: Option<serde_json::Value>,
    #[serde(default)]
    bot_profile: Option<serde_json::Value>,
    #[serde(default)]
    function_execution_id: Option<serde_json::Value>,
    #[serde(default)]
    username: Option<String>,
    #[serde(default)]
    icons: Option<serde_json::Value>,
    #[serde(default, deserialize_with = "nullable")]
    reactions: Vec<Reaction>,
    #[serde(default)]
    files: Option<Vec<serde_json::Value>>,
    #[serde(default)]
    attachments: Option<serde_json::Value>,
    #[serde(default)]
    blocks: Option<serde_json::Value>,
    #[serde(default)]
    pinned_to: Option<serde_json::Value>,
    #[serde(default)]
    client_msg_id: Option<String>,
    #[serde(default, deserialize_with = "nullable")]
    is_ephemeral: bool,
    #[serde(default)]
    subscribed: Option<serde_json::Value>,
    #[serde(default, deserialize_with = "lenient_str")]
    parent_user_id: Option<String>,
    #[serde(default)]
    root: Option<serde_json::Value>,
}

impl From<RawMessage> for Message {
    fn from(raw: RawMessage) -> Self {
        Self {
            ts: raw.ts,
            user: raw.user,
            text: raw.text,
            edited: raw.edited.is_some(),
            reply_count: raw.reply_count,
            thread_ts: raw.thread_ts,
            latest_reply: raw.latest_reply,
            reply_users: raw.reply_users.as_ref().map(strs_of).unwrap_or_default(),
            subtype: raw.subtype,
            bot_id: raw.bot_id,
            app_id: raw
                .app_id
                .as_ref()
                .and_then(|v| v.as_str())
                .map(str::to_owned)
                .or_else(|| str_at(raw.bot_profile.as_ref()?, "app_id")),
            bot_team_id: raw.bot_profile.as_ref().and_then(|p| str_at(p, "team_id")),
            function_execution_id: raw
                .function_execution_id
                .as_ref()
                .and_then(|v| v.as_str())
                .map(str::to_owned),
            username: raw.username,
            icons: MessageIcons::read(raw.icons.as_ref(), raw.bot_profile.as_ref()),
            reactions: raw.reactions,
            files_deleted: (raw.files.iter().flatten()).any(|f| mode(f) == Some("tombstone")),
            files: raw.files.map(|files| {
                files
                    .into_iter()
                    .filter(|f| !matches!(mode(f), Some("tombstone" | "hidden_by_limit")))
                    .filter_map(|f| File::deserialize(f).ok())
                    .collect()
            }),
            attachments: raw
                .attachments
                .as_ref()
                .and_then(attachments::parse_attachments),
            blocks: raw
                .blocks
                .as_ref()
                .filter(|b| b.is_array())
                .map(blocks::parse_blocks),
            rich_text: raw
                .blocks
                .as_ref()
                .map(rich_text::parse_rich_text)
                .unwrap_or_default(),
            pinned_to: raw.pinned_to.as_ref().map(strs_of).unwrap_or_default(),
            client_msg_id: raw.client_msg_id.filter(|id| !id.is_empty()),
            is_ephemeral: raw.is_ephemeral,
            subscribed: raw.subscribed.and_then(|v| v.as_bool()),
            parent_user_id: raw.parent_user_id,
            root: raw.root.as_ref().and_then(root_of),
        }
    }
}

fn mode(file: &serde_json::Value) -> Option<&str> {
    file.get("mode")?.as_str()
}

fn strs_of(v: &serde_json::Value) -> Vec<String> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|s| s.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}
