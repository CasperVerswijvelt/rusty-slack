//! Messages with their files and reactions, and the pages they come in.

use serde_json::Value;

use super::value::{
    bool_at, count_at, flag_at, int_of, items, items_at, latest_at, list_at, list_of, need_list,
    need_str, need_ts, next_cursor, num_at, str_at, strs_at, ts_at,
};
use super::{Attachment, Block, MessageIcons, RichTextBlock, attachments, blocks, rich_text};
use crate::decode::{Read, deserialize_by_reading};

deserialize_by_reading!(HistoryPage, Message, File);

/// One page of `conversations.history` (newest message first) or of
/// `conversations.replies` (parent first, then replies oldest first).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryPage {
    pub messages: Vec<Message>,
    pub has_more: bool,
    /// Cursor for the next (older) page; `None` on the last page.
    pub next_cursor: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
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
    /// What the message calls its sender besides `username`: the name in `bot_profile`, else
    /// the one in `user_profile`, which people of another workspace come with.
    pub sender: Option<String>,
    pub icons: MessageIcons,
    pub reactions: Vec<Reaction>,
    /// Attached files. Deleted (`mode: tombstone`) and id-less entries are left out. `None` when the payload has no `files` key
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
    /// Block Kit blocks, with the `rich_text` ones only beside others. `None` like `attachments`.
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
    /// As [`Message::blocks`] and [`Message::rich_text`].
    pub blocks: Vec<Block>,
    pub rich_text: Vec<RichTextBlock>,
    /// Names (else titles) of its files; empty for a file without either.
    pub files: Vec<String>,
    /// The sender of a parent that is a `/me` message.
    pub me_by: Option<String>,
}

fn root_of(v: &Value) -> Option<Root> {
    // A deleted parent says nothing.
    if str_at(v, "subtype").as_deref() == Some("tombstone") {
        return None;
    }
    let files = list_at(v, "files");
    let blocks = list_at(v, "blocks");
    Some(Root {
        ts: ts_at(v, "ts")?,
        text: str_at(v, "text").unwrap_or_default(),
        blocks: blocks::parse_blocks(&blocks),
        rich_text: rich_text::parse_rich_text(&blocks),
        files: (files.into_iter())
            .filter(|f| f.is_object() && mode(f) != Some("tombstone"))
            .map(|f| {
                str_at(f, "name")
                    .or_else(|| str_at(f, "title"))
                    .unwrap_or_default()
            })
            .collect(),
        me_by: (str_at(v, "subtype").as_deref() == Some("me_message"))
            .then(|| str_at(v, "user"))
            .flatten(),
    })
}

/// A file attached to a message. All but `id` may be missing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct File {
    pub id: String,
    /// The uploader.
    pub user: Option<String>,
    /// A picture's description, as its uploader wrote it.
    pub alt_txt: Option<String>,
    pub name: Option<String>,
    pub title: Option<String>,
    pub mimetype: Option<String>,
    pub filetype: Option<String>,
    /// Bytes.
    pub size: Option<u64>,
    pub url_private: Option<String>,
    pub url_private_download: Option<String>,
    pub thumb_360: Option<String>,
    pub thumb_480: Option<String>,
    pub thumb_720: Option<String>,
    /// Thumbnail and original sizes in px.
    pub thumb_360_w: Option<u32>,
    pub thumb_360_h: Option<u32>,
    pub thumb_480_w: Option<u32>,
    pub thumb_480_h: Option<u32>,
    pub thumb_720_w: Option<u32>,
    pub thumb_720_h: Option<u32>,
    pub original_w: Option<u32>,
    pub original_h: Option<u32>,
    /// The file's page in the workspace.
    pub permalink: Option<String>,
    /// The page that edits a post or snippet.
    pub edit_link: Option<String>,
    /// `hosted`, `external`, `snippet`, `post`, or `hidden_by_limit` for one past the plan's limit.
    pub mode: Option<String>,
    /// `file_access`: `visible`, or why Slack sends nothing else of the file (`access_denied`,
    /// `file_not_found`, `check_file_info`).
    pub access: Option<String>,
    /// The first few lines of a text file, plain, each maybe cut.
    pub preview: Option<String>,
    /// Lines of a text file.
    pub lines: Option<u32>,
    pub preview_is_truncated: bool,
    /// Kept outside Slack, such as a Google Doc.
    pub is_external: bool,
    /// `slack_audio` or `slack_video` for a clip recorded in Slack.
    pub subtype: Option<String>,
    /// Transcoded video and audio.
    pub mp4: Option<String>,
    pub mp4_low: Option<String>,
    pub aac: Option<String>,
    pub duration_ms: Option<u64>,
    /// A voice clip's loudness over time.
    pub audio_wave_samples: Option<Vec<u64>>,
    /// A video's still frame and its size in px.
    pub thumb_video: Option<String>,
    pub thumb_video_w: Option<u32>,
    pub thumb_video_h: Option<u32>,
}

/// One emoji reaction on a message. `users` may hold fewer ids than `count`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reaction {
    /// Emoji name without colons, such as `+1` or `wave::skin-tone-2`.
    pub name: String,
    pub count: u32,
    pub users: Vec<String>,
}

impl Read for HistoryPage {
    const NEEDS: &'static str = "list of messages";

    fn read(v: &Value) -> Option<Self> {
        // An empty page clears what is cached: only one that says so is empty. An entry left out
        // has no ts, so no cached message is known to be it.
        let messages = need_list(v, "messages", Message::read)?;
        let next_cursor = next_cursor(v);
        Some(Self {
            messages,
            has_more: flag_at(v, "has_more").unwrap_or(next_cursor.is_some()),
            next_cursor,
        })
    }
}

impl Read for Message {
    const NEEDS: &'static str = "message with a ts";

    fn read(v: &Value) -> Option<Self> {
        let bot = v.get("bot_profile");
        let of_bot = |key: &str| str_at(bot?, key);
        let files = v.get("files").and_then(list_of);
        let blocks = v.get("blocks").and_then(list_of);
        Some(Self {
            ts: need_ts(v, "ts")?,
            user: str_at(v, "user"),
            text: str_at(v, "text").unwrap_or_default(),
            // An empty one is none.
            edited: v
                .get("edited")
                .is_some_and(|e| !e.is_null() && *e != false && *e != ""),
            reply_count: count_at(v, "reply_count"),
            thread_ts: ts_at(v, "thread_ts"),
            latest_reply: latest_at(v, "latest_reply"),
            reply_users: strs_at(v, "reply_users"),
            subtype: str_at(v, "subtype"),
            bot_id: str_at(v, "bot_id"),
            app_id: str_at(v, "app_id").or_else(|| of_bot("app_id")),
            bot_team_id: of_bot("team_id"),
            function_execution_id: str_at(v, "function_execution_id"),
            username: str_at(v, "username"),
            sender: of_bot("name").or_else(|| profile_name(v.get("user_profile")?)),
            icons: MessageIcons::read(v.get("icons"), bot),
            reactions: items_at(v, "reactions", Reaction::read),
            files_deleted: (files.iter().flatten()).any(|f| mode(f) == Some("tombstone")),
            files: files.map(|mut files| {
                files.retain(|f| mode(f) != Some("tombstone"));
                items(files, "files", File::read)
            }),
            attachments: v
                .get("attachments")
                .and_then(attachments::parse_attachments),
            blocks: blocks.as_deref().map(blocks::parse_blocks),
            rich_text: rich_text::parse_rich_text(&blocks.unwrap_or_default()),
            pinned_to: strs_at(v, "pinned_to"),
            client_msg_id: str_at(v, "client_msg_id"),
            is_ephemeral: bool_at(v, "is_ephemeral"),
            subscribed: flag_at(v, "subscribed"),
            parent_user_id: str_at(v, "parent_user_id"),
            root: v.get("root").and_then(root_of),
        })
    }
}

impl Reaction {
    fn read(v: &Value) -> Option<Self> {
        let users = strs_at(v, "users");
        Some(Self {
            name: need_str(v, "name")?,
            count: num_at(v, "count").unwrap_or(users.len() as u32),
            users,
        })
    }
}

impl Read for File {
    const NEEDS: &'static str = "file id";

    fn read(v: &Value) -> Option<Self> {
        let text = |key: &str| str_at(v, key);
        let px = |key: &str| num_at(v, key);
        Some(Self {
            id: need_str(v, "id")?,
            user: text("user"),
            alt_txt: text("alt_txt"),
            name: text("name"),
            title: text("title"),
            mimetype: text("mimetype"),
            filetype: text("filetype"),
            size: num_at(v, "size"),
            url_private: text("url_private"),
            url_private_download: text("url_private_download"),
            thumb_360: text("thumb_360"),
            thumb_480: text("thumb_480"),
            thumb_720: text("thumb_720"),
            thumb_360_w: px("thumb_360_w"),
            thumb_360_h: px("thumb_360_h"),
            thumb_480_w: px("thumb_480_w"),
            thumb_480_h: px("thumb_480_h"),
            thumb_720_w: px("thumb_720_w"),
            thumb_720_h: px("thumb_720_h"),
            original_w: px("original_w"),
            original_h: px("original_h"),
            permalink: text("permalink"),
            edit_link: text("edit_link"),
            mode: text("mode"),
            access: text("file_access"),
            preview: text("preview"),
            lines: num_at(v, "lines"),
            preview_is_truncated: bool_at(v, "preview_is_truncated"),
            is_external: bool_at(v, "is_external"),
            subtype: text("subtype"),
            mp4: text("mp4"),
            mp4_low: text("mp4_low"),
            aac: text("aac"),
            duration_ms: num_at(v, "duration_ms"),
            // One picture: with a sample missing it is another one.
            audio_wave_samples: v.get("audio_wave_samples").and_then(list_of).and_then(|a| {
                a.into_iter()
                    .map(|n| u64::try_from(int_of(n)?).ok())
                    .collect()
            }),
            thumb_video: text("thumb_video"),
            thumb_video_w: px("thumb_video_w"),
            thumb_video_h: px("thumb_video_h"),
        })
    }
}

fn profile_name(profile: &Value) -> Option<String> {
    ["display_name", "real_name", "name"]
        .iter()
        .find_map(|k| str_at(profile, k))
}

fn mode(file: &Value) -> Option<&str> {
    file.get("mode")?.as_str()
}
