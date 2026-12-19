//! Typed Slack web API client using a web session (xoxc token and `d` cookie):
//! - reads: boot data, counts, history and threads, users, custom emoji,
//! - writes: messages, reactions, read cursors, file uploads,
//! - web-only sidebar sections, prefs, threads view and activity feed,
//! - media downloads from Slack and avatar hosts,
//! - realtime events over the web client gateway.
//!
//! Never calls `users.list`.

mod client;
mod error;
mod gateway;
mod methods;
mod types;

pub use client::{Client, Media, Session, is_html, is_media_host};
pub use error::{Error, MediaError, Result};
#[doc(hidden)]
pub use gateway::tls_config as gateway_tls_config;
pub use gateway::{
    Event, Gateway, GatewayConfig, GatewayEvent, GatewaySender, OutFrame, Presence, connect,
};
pub use types::{
    ActivityEntry, ActivityItem, ActivityKind, ActivityPage, Attachment, AttachmentField, AuthTest,
    Block, BlockImage, BlockText, Bookmark, ChannelInfo, ChannelSection, ChannelsPage,
    CompletedUpload, ContextElement, Conversation, ConversationCounts, ConversationKind, Counts,
    EmojiList, EmojiValue, File, FileEntry, FilesPage, HistoryPage, Message, PinnedItem, Reaction,
    SavedItem, SavedPage, SavedRef, SavedUpdate, ScheduledMessage, SearchMatch, SearchPage,
    SectionKind, SectionsPage, Team, ThreadCounts, ThreadSummary, ThreadsView, UploadSlot, User,
    UserBoot, muted_in_pref,
};
