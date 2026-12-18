//! Typed Slack web API client using a web session (xoxc token and `d` cookie).
//! Reads, media downloads, plus the message, reaction and read-cursor writes of phase 1, and
//! realtime events over the web client gateway. Never calls `users.list`.

mod client;
mod error;
mod gateway;
mod types;

pub use client::{Client, Session};
pub use error::{Error, MediaError, Result};
#[doc(hidden)]
pub use gateway::tls_config as gateway_tls_config;
pub use gateway::{Event, Gateway, GatewayConfig, GatewayEvent, connect};
pub use types::{
    AuthTest, Conversation, ConversationCounts, ConversationKind, Counts, EmojiList, EmojiValue,
    File, HistoryPage, Message, Reaction, Team, User, UserBoot,
};
