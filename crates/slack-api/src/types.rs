//! Response types. Unknown fields are ignored; fields of the undocumented
//! `client.userBoot` and `client.counts` methods are optional where their
//! presence is not certain (modelled on korotovsky/slack-mcp-server and
//! wee-slack). A field sent as `null` reads as its default.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::{Deserialize, Deserializer};
use url::Url;

mod attachments;
mod blocks;
mod bots;
mod channels;
mod commands;
mod details;
mod dnd;
mod gifs;
mod pins;
mod prefs;
mod profile;
mod rich_text;
mod saved;
mod sections;
mod upload;
mod value;
mod views;

pub use attachments::{Attachment, AttachmentField};
pub use blocks::{
    Block, BlockImage, BlockText, Confirm, ContextElement, Element, ElementOption, ElementValue,
};
pub use bots::{Bot, ButtonPress, MessageIcons};
pub use channels::{ChannelInfo, ChannelsPage, FileEntry, FilePage, FilesPage};
pub use commands::{CommandKind, CommandReply, PostedMessage, SlashCommand, UserGroup};
pub use details::{ConversationInfo, ConversationNote};
pub use dnd::{DndInfo, NotifyTarget};
pub use gifs::Gif;
pub use pins::{Bookmark, PinnedItem, ScheduledMessage};
pub use prefs::{NOTIFY_PREFS, muted_in_pref};
pub use profile::{PeoplePage, User};
pub use rich_text::{
    BroadcastRange, ListStyle, RichTextBlock, RichTextElement, RichTextInline, TextStyle,
};
pub use saved::{SavedItem, SavedPage, SavedUpdate};
pub use sections::{ChannelSection, SectionKind, SectionsPage, StarsPage};
pub use upload::{CompletedUpload, FilesShare, UploadSlot};
pub(crate) use value::{bool_at, int_at, messages_at, next_cursor, str_at, strs_at, ts_at};
pub use views::{
    ActivityEntry, ActivityItem, ActivityKind, ActivityPage, ThreadSummary, ThreadsView,
};

/// `auth.test`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct AuthTest {
    pub user_id: String,
    pub team_id: String,
    /// Team name.
    pub team: String,
    /// Team URL, such as `https://example.slack.com/`. The API base is `<url>api/`.
    pub url: Url,
    /// Own user name (handle).
    #[serde(default)]
    pub user: Option<String>,
}

/// `client.userBoot`: the signed-in user, the team and the conversations the
/// web client starts with.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(from = "RawUserBoot")]
pub struct UserBoot {
    pub self_user: User,
    pub team: Team,
    /// Public and private channels, without group DMs.
    pub channels: Vec<Conversation>,
    pub ims: Vec<Conversation>,
    /// Group DMs.
    pub mpims: Vec<Conversation>,
    /// Ids of DMs and group DMs that are open in the sidebar.
    pub is_open: Vec<String>,
    /// Muted conversation ids by the pref that lists them (`muted_channels`,
    /// `all_notifications_prefs`), each sorted. Shapes unprobed: anything unreadable is skipped.
    pub muted: BTreeMap<String, Vec<String>>,
    /// The `channel_sort` pref (`default`, `recent`, ...) from either prefs object; `None`
    /// when absent.
    pub channel_sort: Option<String>,
    /// The Enterprise Grid org id (`E...`) on Grid, from the team, `self` or the top level.
    pub enterprise_id: Option<String>,
    /// The notification prefs ([`NOTIFY_PREFS`]) as Slack sent them, `self`'s winning over the
    /// top level's.
    pub notify_prefs: serde_json::Map<String, serde_json::Value>,
}

impl UserBoot {
    /// The id edge API paths are scoped by: the enterprise id on Grid, else the team id.
    pub fn edge_scope_id(&self) -> &str {
        self.enterprise_id.as_deref().unwrap_or(&self.team.id)
    }

    /// Channels, DMs and group DMs together.
    pub fn all(&self) -> impl Iterator<Item = &Conversation> {
        self.channels.iter().chain(&self.ims).chain(&self.mpims)
    }

    /// Every muted conversation id, sorted, whichever pref lists it.
    pub fn muted_ids(&self) -> Vec<String> {
        let all: BTreeSet<&String> = self.muted.values().flatten().collect();
        all.into_iter().cloned().collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Team {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub domain: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    /// Team icon URL: `icon.image_132`, else `icon.image_68`. `None` when neither is set.
    #[serde(default, deserialize_with = "team_icon")]
    pub icon: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ConversationKind {
    /// Public or private channel.
    Channel,
    /// Direct message with one user.
    Im,
    /// Group direct message.
    Mpim,
}

/// A channel, DM or group DM from `client.userBoot`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conversation {
    pub id: String,
    /// Channel name. Empty for DMs; group DMs carry Slack's `mpdm-...` name.
    pub name: String,
    pub kind: ConversationKind,
    pub is_private: bool,
    pub is_archived: bool,
    /// Always true for DMs. Real userBoot channels omit it: they are all the user's.
    pub is_member: bool,
    /// The conversation's own open flag, when Slack sends one (DMs do).
    pub is_open: Option<bool>,
    /// `is_general`: the workspace's general channel, whatever its name. `None` when absent
    /// (DMs).
    pub is_general: Option<bool>,
    /// The other user of a DM.
    pub user: Option<String>,
    /// Members of a group DM, self included. Usually empty for channels.
    pub members: Vec<String>,
    /// Latest message ts. wee-slack reports this as unreliable in
    /// `client.userBoot`; prefer [`ConversationCounts::latest`].
    pub latest: Option<String>,
    pub last_read: Option<String>,
}

/// `client.counts`: unread state per conversation.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Counts {
    #[serde(default, deserialize_with = "nullable")]
    pub channels: Vec<ConversationCounts>,
    #[serde(default, deserialize_with = "nullable")]
    pub mpims: Vec<ConversationCounts>,
    #[serde(default, deserialize_with = "nullable")]
    pub ims: Vec<ConversationCounts>,
    /// Followed threads, sent with `thread_counts_by_channel=true`.
    #[serde(default, deserialize_with = "nullable")]
    pub threads: ThreadCounts,
}

/// `client.counts` `threads`: unread state of followed threads. Read leniently: an odd
/// shape gives no unreads rather than failing the counts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(from = "serde_json::Value")]
pub struct ThreadCounts {
    pub has_unreads: bool,
    pub mention_count: u32,
}

impl From<serde_json::Value> for ThreadCounts {
    fn from(v: serde_json::Value) -> Self {
        Self {
            has_unreads: value::bool_at(&v, "has_unreads"),
            mention_count: value::count_at(&v, "mention_count"),
        }
    }
}

impl Counts {
    /// Channels, group DMs and DMs together.
    pub fn all(&self) -> impl Iterator<Item = &ConversationCounts> {
        self.channels.iter().chain(&self.mpims).chain(&self.ims)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ConversationCounts {
    pub id: String,
    #[serde(default, deserialize_with = "nullable")]
    pub has_unreads: bool,
    #[serde(default, deserialize_with = "nullable")]
    pub mention_count: u32,
    #[serde(default, deserialize_with = "opt_ts")]
    pub latest: Option<String>,
    #[serde(default, deserialize_with = "opt_ts")]
    pub last_read: Option<String>,
}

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
    /// `channel_join`, `bot_message` and so on. `None` for a plain message.
    pub subtype: Option<String>,
    pub bot_id: Option<String>,
    /// The app that posted the message.
    pub app_id: Option<String>,
    pub username: Option<String>,
    pub icons: MessageIcons,
    pub reactions: Vec<Reaction>,
    /// Attached files. Deleted (`mode: tombstone`), hidden (`hidden_by_limit`)
    /// and id-less entries are left out. `None` when the payload has no `files` key
    /// (or null), so a partial update can keep the known files; `Some(empty)` when
    /// every listed file was filtered out (the last file was deleted).
    pub files: Option<Vec<File>>,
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
}

/// A file attached to a message. All but `id` may be missing; a number or
/// clip field of the wrong type reads as missing.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct File {
    pub id: String,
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

/// `emoji.list`: the team's custom emoji by name (without colons).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct EmojiList {
    #[serde(default, deserialize_with = "nullable")]
    pub emoji: HashMap<String, EmojiValue>,
}

/// One `emoji.list` entry: an image URL, or `alias:<name>` of another emoji
/// (custom or standard).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(from = "String")]
pub enum EmojiValue {
    Url(String),
    Alias(String),
}

impl From<String> for EmojiValue {
    fn from(s: String) -> Self {
        match s.strip_prefix("alias:") {
            Some(name) => Self::Alias(name.to_owned()),
            None => Self::Url(s),
        }
    }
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

/// One page of `search.messages` results. Pages count from 1.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(from = "RawSearch")]
pub struct SearchPage {
    pub total: u32,
    pub page: u32,
    pub pages: u32,
    pub matches: Vec<SearchMatch>,
}

/// One `search.messages` match. Matches without a channel id or ts are dropped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchMatch {
    pub ts: String,
    pub channel_id: String,
    /// Channel name; a DM's is the peer's user id.
    pub channel_name: Option<String>,
    pub is_im: bool,
    pub is_mpim: bool,
    pub user: Option<String>,
    pub username: Option<String>,
    /// Raw mrkdwn with U+E000 and U+E001 around each highlighted term.
    pub text: String,
    /// The thread of a reply, from the permalink's `thread_ts` query parameter.
    pub thread_ts: Option<String>,
}

// Wire shapes.

#[derive(Deserialize)]
struct RawUserBoot {
    #[serde(rename = "self")]
    self_user: SelfWithPrefs,
    #[serde(default)]
    prefs: serde_json::Value,
    team: TeamWithEnterprise,
    #[serde(default)]
    enterprise_id: Option<String>,
    #[serde(default, deserialize_with = "nullable")]
    channels: Vec<RawChannel>,
    #[serde(default, deserialize_with = "nullable")]
    ims: Vec<RawIm>,
    #[serde(default, deserialize_with = "nullable")]
    is_open: Vec<String>,
}

impl From<RawUserBoot> for UserBoot {
    fn from(raw: RawUserBoot) -> Self {
        let (mpims, channels) = raw
            .channels
            .into_iter()
            .map(Conversation::from)
            .partition(|c| c.kind == ConversationKind::Mpim);
        let enterprise_id = [
            raw.enterprise_id,
            raw.team.enterprise_id,
            raw.self_user.enterprise_id,
        ]
        .into_iter()
        .flatten()
        .find(|id| !id.is_empty());
        Self {
            self_user: raw.self_user.user,
            team: raw.team.team,
            channels,
            ims: raw.ims.into_iter().map(Conversation::from).collect(),
            mpims,
            is_open: raw.is_open,
            muted: prefs::muted_from_prefs([&raw.prefs, &raw.self_user.prefs]),
            channel_sort: [&raw.prefs, &raw.self_user.prefs]
                .into_iter()
                .find_map(|p| p.get("channel_sort")?.as_str().map(str::to_owned)),
            enterprise_id,
            notify_prefs: prefs::notify_prefs([&raw.prefs, &raw.self_user.prefs]),
        }
    }
}

/// The `self` object, its `prefs` and its `enterprise_user.enterprise_id`, if any.
struct SelfWithPrefs {
    user: User,
    prefs: serde_json::Value,
    enterprise_id: Option<String>,
}

impl<'de> Deserialize<'de> for SelfWithPrefs {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let mut value = serde_json::Value::deserialize(d)?;
        let prefs = value
            .get_mut("prefs")
            .map(serde_json::Value::take)
            .unwrap_or_default();
        let enterprise_id = value
            .get("enterprise_user")
            .and_then(|e| value::str_at(e, "enterprise_id"));
        let user = User::deserialize(value).map_err(serde::de::Error::custom)?;
        Ok(Self {
            user,
            prefs,
            enterprise_id,
        })
    }
}

/// The `team` object and its `enterprise_id`, if any.
struct TeamWithEnterprise {
    team: Team,
    enterprise_id: Option<String>,
}

impl<'de> Deserialize<'de> for TeamWithEnterprise {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(d)?;
        let enterprise_id = value::str_at(&value, "enterprise_id");
        let team = Team::deserialize(value).map_err(serde::de::Error::custom)?;
        Ok(Self {
            team,
            enterprise_id,
        })
    }
}

/// `icon.image_132`, else `icon.image_68`; empty strings and other shapes read as none.
fn team_icon<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    let icon = serde_json::Value::deserialize(d)?;
    Ok(["image_132", "image_68"]
        .iter()
        .find_map(|key| icon.get(key)?.as_str().filter(|s| !s.is_empty()))
        .map(str::to_owned))
}

#[derive(Deserialize)]
struct RawSearch {
    #[serde(default)]
    messages: serde_json::Value,
}

impl From<RawSearch> for SearchPage {
    fn from(raw: RawSearch) -> Self {
        use serde_json::Value;
        let m = &raw.messages;
        let num = |v: &Value| v.as_u64().and_then(|n| u32::try_from(n).ok());
        let (paging, pagination) = (&m["paging"], &m["pagination"]);
        let total = num(&paging["total"])
            .or_else(|| num(&pagination["total_count"]))
            .or_else(|| num(&m["total"]))
            .unwrap_or(0);
        let page = num(&paging["page"])
            .or_else(|| num(&pagination["page"]))
            .unwrap_or(1);
        let pages = num(&paging["pages"])
            .or_else(|| num(&pagination["page_count"]))
            .unwrap_or(0);
        let matches = m["matches"]
            .as_array()
            .map(|a| a.iter().filter_map(search_match).collect())
            .unwrap_or_default();
        Self {
            total,
            page,
            pages,
            matches,
        }
    }
}

fn search_match(v: &serde_json::Value) -> Option<SearchMatch> {
    let text_at = |v: &serde_json::Value, key: &str| {
        v.get(key)
            .and_then(serde_json::Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };
    let flag = |key: &str| v["channel"][key].as_bool() == Some(true);
    Some(SearchMatch {
        ts: text_at(v, "ts")?,
        channel_id: text_at(&v["channel"], "id")?,
        channel_name: text_at(&v["channel"], "name"),
        is_im: flag("is_im"),
        is_mpim: flag("is_mpim"),
        user: text_at(v, "user"),
        username: text_at(v, "username"),
        text: text_at(v, "text").unwrap_or_default(),
        thread_ts: text_at(v, "permalink")
            .and_then(|link| Url::parse(&link).ok())
            .and_then(|url| {
                url.query_pairs()
                    .find(|(k, _)| k == "thread_ts")
                    .map(|(_, v)| v.into_owned())
            })
            .filter(|ts| !ts.is_empty()),
    })
}

#[derive(Deserialize)]
struct RawChannel {
    id: String,
    #[serde(default, deserialize_with = "nullable")]
    name: String,
    #[serde(default, deserialize_with = "nullable")]
    is_mpim: bool,
    #[serde(default, deserialize_with = "nullable")]
    is_private: bool,
    #[serde(default, deserialize_with = "nullable")]
    is_archived: bool,
    /// Absent in a real userBoot, whose channels are all the user's.
    #[serde(default)]
    is_member: Option<bool>,
    #[serde(default)]
    is_open: Option<bool>,
    #[serde(default)]
    is_general: Option<bool>,
    #[serde(default, deserialize_with = "nullable")]
    members: Vec<String>,
    #[serde(default, deserialize_with = "opt_ts")]
    latest: Option<String>,
    #[serde(default, deserialize_with = "opt_ts")]
    last_read: Option<String>,
}

impl From<RawChannel> for Conversation {
    fn from(raw: RawChannel) -> Self {
        Self {
            id: raw.id,
            name: raw.name,
            kind: if raw.is_mpim {
                ConversationKind::Mpim
            } else {
                ConversationKind::Channel
            },
            is_private: raw.is_private || raw.is_mpim,
            is_archived: raw.is_archived,
            is_member: raw.is_member.unwrap_or(true),
            is_open: raw.is_open,
            is_general: raw.is_general,
            user: None,
            members: raw.members,
            latest: raw.latest,
            last_read: raw.last_read,
        }
    }
}

/// A conversation object from a realtime event (`channel_joined`, `group_joined`).
/// `None` when it lacks an id.
pub(crate) fn conversation_from_event(value: &serde_json::Value) -> Option<Conversation> {
    let is_im = value.get("is_im").and_then(serde_json::Value::as_bool) == Some(true);
    if is_im {
        RawIm::deserialize(value).ok().map(Conversation::from)
    } else {
        RawChannel::deserialize(value).ok().map(Conversation::from)
    }
}

#[derive(Deserialize)]
struct RawIm {
    id: String,
    #[serde(default)]
    user: Option<String>,
    #[serde(default, deserialize_with = "nullable")]
    is_archived: bool,
    #[serde(default)]
    is_open: Option<bool>,
    #[serde(default, deserialize_with = "opt_ts")]
    latest: Option<String>,
    #[serde(default, deserialize_with = "opt_ts")]
    last_read: Option<String>,
}

impl From<RawIm> for Conversation {
    fn from(raw: RawIm) -> Self {
        Self {
            id: raw.id,
            name: String::new(),
            kind: ConversationKind::Im,
            is_private: true,
            is_archived: raw.is_archived,
            is_member: true,
            is_open: raw.is_open,
            is_general: None,
            user: raw.user,
            members: Vec::new(),
            latest: raw.latest,
            last_read: raw.last_read,
        }
    }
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
    subtype: Option<String>,
    #[serde(default)]
    bot_id: Option<String>,
    #[serde(default)]
    app_id: Option<serde_json::Value>,
    #[serde(default)]
    bot_profile: Option<serde_json::Value>,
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
            subtype: raw.subtype,
            bot_id: raw.bot_id,
            app_id: raw
                .app_id
                .as_ref()
                .and_then(|v| v.as_str())
                .map(str::to_owned)
                .or_else(|| str_at(raw.bot_profile.as_ref()?, "app_id")),
            username: raw.username,
            icons: MessageIcons::read(raw.icons.as_ref(), raw.bot_profile.as_ref()),
            reactions: raw.reactions,
            files: raw.files.map(|files| {
                files
                    .into_iter()
                    .filter(|f| {
                        let mode = f.get("mode").and_then(|m| m.as_str());
                        !matches!(mode, Some("tombstone" | "hidden_by_limit"))
                    })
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
        }
    }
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

/// `null` reads as the default, like an absent field.
fn nullable<'de, D: Deserializer<'de>, T: Default + Deserialize<'de>>(d: D) -> Result<T, D::Error> {
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

/// A non-negative integer, or none for null, a missing field or any other value.
fn lenient_num<'de, D: Deserializer<'de>, T: TryFrom<u64>>(d: D) -> Result<Option<T>, D::Error> {
    let value = Option::<serde_json::Value>::deserialize(d)?;
    Ok(value
        .and_then(|v| v.as_u64())
        .and_then(|n| T::try_from(n).ok()))
}

/// A non-empty string, or none for anything else.
fn lenient_str<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(match serde_json::Value::deserialize(d)? {
        serde_json::Value::String(s) if !s.is_empty() => Some(s),
        _ => None,
    })
}

/// A list of non-negative integers, or none for anything else.
fn lenient_nums<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Vec<u64>>, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    Ok(value
        .as_array()
        .and_then(|a| a.iter().map(serde_json::Value::as_u64).collect()))
}

/// A ts that may be a string, null, empty, or a message object with a `ts`.
fn opt_ts<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(match serde_json::Value::deserialize(d)? {
        serde_json::Value::String(s) if !s.is_empty() => Some(s),
        serde_json::Value::Object(mut m) => match m.remove("ts") {
            Some(serde_json::Value::String(s)) if !s.is_empty() => Some(s),
            _ => None,
        },
        _ => None,
    })
}
