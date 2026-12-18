//! Typed Slack web API client using a web session (xoxc token and `d` cookie).
//! Reads, plus the message, reaction and read-cursor writes of phase 1.
//! Never calls `users.list`.

mod client;
mod error;
mod types;

pub use client::{Client, Session};
pub use error::{Error, Result};
pub use types::{
    AuthTest, Conversation, ConversationCounts, ConversationKind, Counts, HistoryPage, Message,
    Reaction, Team, User, UserBoot,
};
