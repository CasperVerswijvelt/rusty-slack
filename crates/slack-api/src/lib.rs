//! Typed Slack web API client using a web session (xoxc token and `d` cookie):
//! - reads: boot data, counts, history and threads, users, custom emoji,
//! - writes: messages (text or `rich_text` blocks), reactions, read cursors, file uploads,
//!   slash commands,
//! - the controls of app messages: actions and suggested options, and app dialogs,
//! - full profiles, profile edits and user group members,
//! - web-only sidebar sections, prefs, threads view and activity feed,
//! - the web-only edge API: people search and a channel's members,
//! - media downloads from Slack and avatar hosts,
//! - realtime events over the web client gateway,
//! - the proxy and the certificates all of these use ([`Network`]).
//!
//! Never calls `users.list` (edge `users/list` is a different, channel-scoped endpoint).

mod client;
mod clock;
mod decode;
mod error;
mod gateway;
mod limits;
mod methods;
mod network;
mod releases;
mod types;
#[cfg(test)]
mod wild;

pub use client::{Client, Media, Session, is_cookie_host, is_html, is_media_host};
pub use clock::CLOCK_TOLERANCE;
pub use error::{Error, MediaError, Result};
pub use gateway::{
    EmojiChange, Event, Gateway, GatewayConfig, GatewayEvent, GatewaySender, OutFrame, Presence,
    connect, connect_on,
};
#[cfg(feature = "test-support")]
#[doc(hidden)]
pub use gateway::{Wall, connect_with_clock};
pub use methods::{EDGE_SEARCH_COUNT, EdgeFilter};
#[cfg(feature = "test-support")]
#[doc(hidden)]
pub use network::FixedNetwork;
pub use network::{Network, ProxyError, Socket, SocketError};
pub use releases::{Release, Releases};
pub use types::{
    ActivityEntry, ActivityItem, ActivityKind, ActivityPage, AppRef, Attachment, AttachmentAction,
    AttachmentField, AttachmentSuggestions, AuthTest, Block, BlockAction, BlockImage,
    BlockSuggestions, BlockText, Bookmark, BookmarkChange, Bot, BroadcastRange, ButtonElement,
    ChannelInfo, ChannelListing, ChannelSection, ChannelsPage, ChoicesElement, ClientToken,
    CommandKind, CommandReply, CompletedUpload, Confirm, Container, ContextElement, ControlInfo,
    Conversation, ConversationCounts, ConversationFilter, ConversationInfo, ConversationKind,
    ConversationNote, Counts, DispatchOn, DndInfo, Element, ElementOption, ElementValue, EmojiList,
    EmojiValue, FieldDef, FieldKind, FieldValue, File, FileEntry, FilePage, FileShare, FileTypes,
    FilesPage, FilesQuery, FilesShare, FullProfile, Gif, HistoryPage, InputBlock, InputElement,
    LegacyIds, ListStyle, Message, MessageIcons, NOTIFY_PREFS, NotifyTarget, OptionGroup,
    OverflowElement, OwnPresence, PeoplePage, PickerElement, PickerKind, Picks, PinnedItem,
    PostedMessage, ProfileChange, ProfileSection, Reaction, RichTextBlock, RichTextElement,
    RichTextInline, Root, SavedFilter, SavedItem, SavedPage, SavedUpdate, ScheduledMessage,
    SearchMatch, SearchPage, SearchSort, SectionKind, SectionsPage, SelectElement, SelectSource,
    SlashCommand, StarsPage, SubmitReply, Table, TableAlign, TableCell, TableColumn, Team,
    TeamProfile, TextInput, TextInputKind, TextStyle, ThreadCounts, ThreadSummary, ThreadsView,
    UploadSlot, User, UserBoot, UserGroup, View, ViewBlock, ViewClose, ViewOpened, ViewSubmit,
    ViewUpdated, is_custom_group_name, muted_in_pref,
};
