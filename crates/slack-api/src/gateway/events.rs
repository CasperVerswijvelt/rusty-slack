//! Realtime event parsing. Shapes follow Slack's RTM event docs and wee-slack;
//! unknown types and fields are ignored, never fatal.

use serde::Deserialize;
use serde_json::Value;

use crate::types::{Conversation, Message, conversation_from_event};

/// A realtime event the client acts on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// A new message, thread reply or thread broadcast.
    Message {
        channel: String,
        message: Message,
    },
    /// An edited message (`message_changed`) or a thread parent whose replies
    /// changed (`message_replied`). `message` is the new version.
    MessageChanged {
        channel: String,
        message: Message,
    },
    MessageDeleted {
        channel: String,
        ts: String,
    },
    ReactionAdded {
        channel: String,
        ts: String,
        name: String,
        user: String,
    },
    ReactionRemoved {
        channel: String,
        ts: String,
        name: String,
        user: String,
    },
    /// The read cursor moved (`channel_marked`, `im_marked`, `group_marked`, `mpim_marked`).
    Marked {
        channel: String,
        ts: String,
        unread_count: Option<u32>,
        mention_count: Option<u32>,
    },
    /// The user joined a channel (`channel_joined`, `group_joined`).
    Joined {
        conversation: Conversation,
    },
    /// The user left a channel (`channel_left`, `group_left`).
    Left {
        channel: String,
    },
    /// Any other event type.
    Unknown,
}

/// `None` for a frame that is not a usable event: no type, or a known type
/// missing a field it needs.
pub(crate) fn parse(v: &Value) -> Option<Event> {
    let str_at = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).map(str::to_owned);
    let count = |key: &str| {
        v.get(key)
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok())
    };
    Some(match v.get("type")?.as_str()? {
        "message" => {
            let channel = str_at(v, "channel")?;
            match v.get("subtype").and_then(Value::as_str) {
                Some("message_changed" | "message_replied") => Event::MessageChanged {
                    channel,
                    message: Message::deserialize(v.get("message")?).ok()?,
                },
                Some("message_deleted") => Event::MessageDeleted {
                    channel,
                    ts: str_at(v, "deleted_ts")
                        .or_else(|| v.get("previous_message").and_then(|m| str_at(m, "ts")))?,
                },
                _ => Event::Message {
                    channel,
                    message: Message::deserialize(v).ok()?,
                },
            }
        }
        kind @ ("reaction_added" | "reaction_removed") => {
            let item = v.get("item")?;
            if item.get("type").and_then(Value::as_str) != Some("message") {
                return Some(Event::Unknown);
            }
            let (channel, ts) = (str_at(item, "channel")?, str_at(item, "ts")?);
            let (name, user) = (str_at(v, "reaction")?, str_at(v, "user")?);
            if kind == "reaction_added" {
                Event::ReactionAdded {
                    channel,
                    ts,
                    name,
                    user,
                }
            } else {
                Event::ReactionRemoved {
                    channel,
                    ts,
                    name,
                    user,
                }
            }
        }
        "channel_marked" | "im_marked" | "group_marked" | "mpim_marked" => Event::Marked {
            channel: str_at(v, "channel")?,
            ts: str_at(v, "ts")?,
            unread_count: count("unread_count_display").or_else(|| count("unread_count")),
            mention_count: count("mention_count").or_else(|| count("mention_count_display")),
        },
        "channel_joined" | "group_joined" => Event::Joined {
            conversation: conversation_from_event(v.get("channel")?)?,
        },
        "channel_left" | "group_left" => Event::Left {
            channel: str_at(v, "channel")
                .or_else(|| v.get("channel").and_then(|c| str_at(c, "id")))?,
        },
        _ => Event::Unknown,
    })
}
