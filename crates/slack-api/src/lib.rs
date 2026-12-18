//! Typed Slack web API client using a web session (xoxc token and `d` cookie).
//! Read methods only. Never calls `users.list`.

mod client;
mod error;
mod types;

pub use client::{Client, Session};
pub use error::{Error, Result};
pub use types::{
    AuthTest, Conversation, ConversationCounts, ConversationKind, Counts, HistoryPage, Message,
    Team, User, UserBoot,
};
