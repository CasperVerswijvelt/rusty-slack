//! Typed Slack web API client using a web session (xoxc token and `d` cookie):
//! - reads: boot data, counts, history and threads, users, custom emoji,
//! - writes: messages, reactions, read cursors,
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

pub use client::{Client, Media, Session, is_html};
pub use error::{Error, MediaError, Result};
#[doc(hidden)]
pub use gateway::tls_config as gateway_tls_config;
pub use gateway::{
    Event, Gateway, GatewayConfig, GatewayEvent, GatewaySender, OutFrame, Presence, connect,
};
pub use types::{
    ActivityEntry, ActivityItem, ActivityKind, ActivityPage, AuthTest, ChannelInfo, ChannelSection,
    ChannelsPage, Conversation, ConversationCounts, ConversationKind, Counts, EmojiList,
    EmojiValue, File, FileEntry, FilesPage, HistoryPage, Message, Reaction, SavedItem, SavedPage,
    SavedRef, SavedUpdate, SearchMatch, SearchPage, SectionKind, SectionsPage, Team, ThreadCounts,
    ThreadSummary, ThreadsView, User, UserBoot, muted_in_pref,
};
