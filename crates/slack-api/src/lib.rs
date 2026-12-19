//! Typed Slack web API client using a web session (xoxc token and `d` cookie):
//! - reads: boot data, counts, history and threads, users, custom emoji,
//! - writes: messages, reactions, read cursors,
//! - media downloads from Slack and avatar hosts,
//! - realtime events over the web client gateway.
//!
//! Never calls `users.list`.

mod client;
mod error;
mod gateway;
mod types;

pub use client::{Client, Media, Session, is_html};
pub use error::{Error, MediaError, Result};
#[doc(hidden)]
pub use gateway::tls_config as gateway_tls_config;
pub use gateway::{
    Event, Gateway, GatewayConfig, GatewayEvent, GatewaySender, OutFrame, Presence, connect,
};
pub use types::{
    AuthTest, Conversation, ConversationCounts, ConversationKind, Counts, EmojiList, EmojiValue,
    File, HistoryPage, Message, Reaction, SearchMatch, SearchPage, Team, User, UserBoot,
    muted_in_pref,
};
