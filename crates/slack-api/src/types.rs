//! Response types, read from JSON by the readers of `value.rs`: only what identifies an item is
//! needed, and one that lacks it is left out alone. Any other field that is absent, null or of
//! another type reads as unset. Unknown fields are ignored. The undocumented `client.userBoot`
//! and `client.counts` are modelled on korotovsky/slack-mcp-server and wee-slack.

use std::collections::HashMap;

use serde_json::Value;

use crate::decode::{Read, deserialize_by_reading, inside, lost};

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
mod table;
mod upload;
mod value;
mod views;
mod words;

pub(crate) use apps::suggested;
pub use apps::{
    AppRef, AttachmentAction, AttachmentSuggestions, BlockAction, BlockSuggestions, ClientToken,
    Container,
};
pub use attachments::{Attachment, AttachmentField};
pub use blocks::{Block, BlockImage, BlockText, ContextElement};
pub use boot::is_custom_group_name;
pub use boot::{AuthTest, Conversation, ConversationKind, Team, UserBoot};
pub(crate) use boot::{conversation_from_event, conversation_name};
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
pub use table::{Table, TableAlign, TableCell, TableColumn};
pub use upload::{CompletedUpload, FilesShare, UploadSlot};
pub(crate) use value::{
    bool_at, flag_at, int_at, items, items_at, list_of, need_obj, need_str, need_ts, needed,
    next_cursor, num_at, raw_str_at, str_at, strs_at, ts_at,
};
pub use views::{
    ActivityEntry, ActivityItem, ActivityKind, ActivityPage, ThreadSummary, ThreadsView,
};

deserialize_by_reading!(Counts, EmojiList);

/// `client.counts`: unread state per conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Counts {
    pub channels: Vec<ConversationCounts>,
    pub mpims: Vec<ConversationCounts>,
    pub ims: Vec<ConversationCounts>,
    /// Followed threads, sent with `thread_counts_by_channel=true`.
    pub threads: ThreadCounts,
}

/// `client.counts` `threads`: unread state of followed threads.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ThreadCounts {
    pub has_unreads: bool,
    pub mention_count: u32,
}

impl Read for Counts {
    const NEEDS: &'static str = "readable counts";

    fn read(v: &Value) -> Option<Self> {
        let threads = v.get("threads").unwrap_or(&Value::Null);
        Some(Self {
            channels: value::whole_list(v, "channels", ConversationCounts::read)?,
            mpims: value::whole_list(v, "mpims", ConversationCounts::read)?,
            ims: value::whole_list(v, "ims", ConversationCounts::read)?,
            threads: ThreadCounts {
                has_unreads: bool_at(threads, "has_unreads"),
                mention_count: value::count_at(threads, "mention_count"),
            },
        })
    }
}

impl Counts {
    /// Channels, group DMs and DMs together.
    pub fn all(&self) -> impl Iterator<Item = &ConversationCounts> {
        self.channels.iter().chain(&self.mpims).chain(&self.ims)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConversationCounts {
    pub id: String,
    pub has_unreads: bool,
    pub mention_count: u32,
    pub latest: Option<String>,
    pub last_read: Option<String>,
}

impl ConversationCounts {
    fn read(v: &Value) -> Option<Self> {
        Some(Self {
            id: need_str(v, "id")?,
            has_unreads: bool_at(v, "has_unreads"),
            mention_count: value::count_at(v, "mention_count"),
            latest: value::latest_at(v, "latest"),
            last_read: value::latest_at(v, "last_read"),
        })
    }
}

/// `emoji.list`: the team's custom emoji by name (without colons).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EmojiList {
    pub emoji: HashMap<String, EmojiValue>,
}

/// One `emoji.list` entry: an image URL, or `alias:<name>` of another emoji
/// (custom or standard).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EmojiValue {
    Url(String),
    Alias(String),
}

impl Read for EmojiList {
    const NEEDS: &'static str = "readable emoji";

    fn read(v: &Value) -> Option<Self> {
        let named = |(name, value): (&String, &Value)| match value.as_str() {
            Some(s) => Some((name.clone(), s.to_owned().into())),
            None => {
                lost("", "text", Some(value));
                None
            }
        };
        let sent = v.get("emoji");
        let emoji: HashMap<_, _> = match sent {
            Some(Value::Object(m)) => inside("emoji", || m.iter().filter_map(named).collect()),
            Some(Value::Array(a)) if a.is_empty() => return Some(Self::default()),
            _ => {
                lost("emoji", "an object", sent);
                return None;
            }
        };
        let none = sent.and_then(list_of).is_some_and(|l| l.is_empty());
        (none || !emoji.is_empty()).then_some(Self { emoji })
    }
}

impl From<String> for EmojiValue {
    fn from(s: String) -> Self {
        match s.strip_prefix("alias:") {
            Some(name) => Self::Alias(name.to_owned()),
            None => Self::Url(s),
        }
    }
}
