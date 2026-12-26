//! Response types. Unknown fields are ignored; fields of the undocumented
//! `client.userBoot` and `client.counts` methods are optional where their
//! presence is not certain (modelled on korotovsky/slack-mcp-server and
//! wee-slack). A field sent as `null` reads as its default.

use std::collections::HashMap;

use serde::{Deserialize, Deserializer};

mod apps;
mod attachments;
mod blocks;
mod boot;
mod bots;
mod channels;
mod commands;
mod details;
mod dialog;
mod dnd;
mod elements;
mod gifs;
mod message;
mod pins;
mod prefs;
mod profile;
mod profile_full;
mod rich_text;
mod saved;
mod search;
mod sections;
mod upload;
mod value;
mod views;

pub(crate) use apps::suggested;
pub use apps::{
    AppRef, AttachmentAction, AttachmentSuggestions, BlockAction, BlockSuggestions, ClientToken,
    Container,
};
pub use attachments::{Attachment, AttachmentField};
pub use blocks::{Block, BlockImage, BlockText, ContextElement};
pub(crate) use boot::conversation_from_event;
pub use boot::{AuthTest, Conversation, ConversationKind, Team, UserBoot};
pub use bots::{Bot, MessageIcons};
pub(crate) use channels::FileInfo;
pub use channels::{
    ChannelInfo, ChannelListing, ChannelsPage, FileEntry, FilePage, FileShare, FileTypes,
    FilesPage, FilesQuery,
};
pub use commands::{CommandKind, CommandReply, PostedMessage, SlashCommand, UserGroup};
pub use details::{ConversationInfo, ConversationNote};
pub use dialog::{
    DispatchOn, InputBlock, InputElement, SubmitReply, TextInput, TextInputKind, View, ViewBlock,
    ViewClose, ViewOpened, ViewSubmit, ViewUpdated,
};
pub use dnd::{DndInfo, NotifyTarget, OwnPresence};
pub use elements::{
    ButtonElement, ChoicesElement, Confirm, ControlInfo, ConversationFilter, Element,
    ElementOption, ElementValue, LegacyIds, OptionGroup, OverflowElement, PickerElement,
    PickerKind, Picks, SelectElement, SelectSource,
};
pub use gifs::Gif;
pub use message::{File, HistoryPage, Message, Reaction, Root};
pub use pins::{Bookmark, BookmarkChange, PinnedItem, ScheduledMessage};
pub use prefs::{NOTIFY_PREFS, muted_in_pref};
pub use profile::{PeoplePage, User};
pub use profile_full::{
    FieldDef, FieldKind, FieldValue, FullProfile, ProfileChange, ProfileSection, TeamProfile,
};
pub use rich_text::{
    BroadcastRange, ListStyle, RichTextBlock, RichTextElement, RichTextInline, TextStyle,
};
pub use saved::{SavedFilter, SavedItem, SavedPage, SavedUpdate};
pub use search::{SearchMatch, SearchPage, SearchSort};
pub use sections::{ChannelSection, SectionKind, SectionsPage, StarsPage};
pub use upload::{CompletedUpload, FilesShare, UploadSlot};
pub(crate) use value::{bool_at, int_at, messages_at, next_cursor, str_at, strs_at, ts_at};
pub use views::{
    ActivityEntry, ActivityItem, ActivityKind, ActivityPage, ThreadSummary, ThreadsView,
};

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

/// `true` only for a JSON true.
fn lenient_bool<'de, D: Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    Ok(serde_json::Value::deserialize(d)?.as_bool() == Some(true))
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
