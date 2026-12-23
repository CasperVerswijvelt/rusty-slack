//! Typed Slack web API client using a web session (xoxc token and `d` cookie):
//! - reads: boot data, counts, history and threads, users, custom emoji,
//! - writes: messages (text or `rich_text` blocks), reactions, read cursors, file uploads,
//!   slash commands,
//! - web-only sidebar sections, prefs, threads view and activity feed,
//! - the web-only edge API: people search and a channel's members,
//! - media downloads from Slack and avatar hosts,
//! - realtime events over the web client gateway.
//!
//! Never calls `users.list` (edge `users/list` is a different, channel-scoped endpoint).

mod client;
mod error;
mod gateway;
mod methods;
mod releases;
mod types;

pub use client::{Client, Media, Session, is_cookie_host, is_html, is_media_host};
pub use error::{Error, MediaError, Result};
#[doc(hidden)]
pub use gateway::tls_config as gateway_tls_config;
pub use gateway::{
    Event, Gateway, GatewayConfig, GatewayEvent, GatewaySender, OutFrame, Presence, connect,
};
pub use methods::{EDGE_SEARCH_COUNT, EdgeFilter};
pub use releases::{Release, Releases};
pub use types::{
    ActivityEntry, ActivityItem, ActivityKind, ActivityPage, Attachment, AttachmentField, AuthTest,
    Block, BlockImage, BlockText, Bookmark, Bot, BroadcastRange, ButtonPress, ChannelInfo,
    ChannelSection, ChannelsPage, CommandKind, CommandReply, CompletedUpload, Confirm,
    ContextElement, Conversation, ConversationCounts, ConversationInfo, ConversationKind,
    ConversationNote, Counts, DndInfo, Element, ElementOption, ElementValue, EmojiList, EmojiValue,
    File, FileEntry, FilePage, FilesPage, FilesShare, Gif, HistoryPage, ListStyle, Message,
    MessageIcons, NOTIFY_PREFS, NotifyTarget, PeoplePage, PinnedItem, PostedMessage, Reaction,
    RichTextBlock, RichTextElement, RichTextInline, SavedItem, SavedPage, SavedUpdate,
    ScheduledMessage, SearchMatch, SearchPage, SectionKind, SectionsPage, SlashCommand, StarsPage,
    Team, TextStyle, ThreadCounts, ThreadSummary, ThreadsView, UploadSlot, User, UserBoot,
    UserGroup, muted_in_pref,
};
