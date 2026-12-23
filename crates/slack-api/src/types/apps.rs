//! What a use of a control in an app's message or dialog sends, and the options an app
//! suggests. JSON arrives here already built. `Debug` prints none of it, nor tokens and view ids.

use std::fmt;

use serde_json::{Value, json};

use super::elements::groups;
use super::{ElementValue, OptionGroup, SelectSource};

/// Names one call (`web-<unix ms>`): the dialog it opens carries the same token.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct ClientToken(pub String);

impl fmt::Debug for ClientToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<redacted>")
    }
}

/// Where a Block Kit control is.
#[derive(Clone, PartialEq, Eq)]
pub enum Container {
    /// The message's own blocks.
    Message {
        channel: String,
        ts: String,
        ephemeral: bool,
    },
    /// The blocks of an attachment.
    Attachment {
        channel: String,
        ts: String,
        attachment_id: i64,
        ephemeral: bool,
    },
    /// A dialog.
    View { view_id: String },
}

impl Container {
    pub(crate) fn to_json(&self) -> String {
        match self {
            Self::Message {
                channel,
                ts,
                ephemeral,
            } => json!({
                "type": "message",
                "message_ts": ts,
                "channel_id": channel,
                "is_ephemeral": ephemeral,
            }),
            Self::Attachment {
                channel,
                ts,
                attachment_id,
                ephemeral,
            } => json!({
                "type": "message_attachment",
                "message_ts": ts,
                "attachment_id": attachment_id,
                "channel_id": channel,
                "is_ephemeral": ephemeral,
            }),
            Self::View { view_id } => json!({"type": "view", "view_id": view_id}),
        }
        .to_string()
    }
}

impl fmt::Debug for Container {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Message { .. } => "Message",
            Self::Attachment { .. } => "Attachment",
            Self::View { .. } => "View",
        })
    }
}

/// The app behind a Block Kit control.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppRef {
    pub bot_id: String,
    pub app_id: Option<String>,
    /// The team of the app's bot.
    pub team_id: String,
    /// Of a message a workflow step sent.
    pub function_execution_id: Option<String>,
}

/// A use of one control (`blocks.actions`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockAction {
    pub app: AppRef,
    pub container: Container,
    /// The one action, a JSON object.
    pub action: ElementValue,
    /// `{"values":{...}}`.
    pub state: ElementValue,
    pub client_token: ClientToken,
}

/// A search in an external menu (`blocks.suggestions`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockSuggestions {
    pub app: AppRef,
    pub container: Container,
    pub block_id: String,
    pub action_id: String,
    /// The typed text.
    pub query: ElementValue,
}

/// A use of a legacy attachment action (`chat.attachmentAction`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttachmentAction {
    pub bot_id: String,
    pub bot_user_id: Option<String>,
    pub app_id: Option<String>,
    /// A JSON object: the action and its message.
    pub payload: ElementValue,
    pub client_token: ClientToken,
}

/// A search in a legacy external menu (`chat.attachmentSuggestion`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttachmentSuggestions {
    pub bot_id: String,
    /// A JSON object: the menu, the typed text and its message.
    pub payload: ElementValue,
}

/// The options of a suggestion reply, a group's heading at `heading`. Empty when it has none.
pub(crate) fn suggested(reply: &Value, heading: &str) -> Vec<OptionGroup> {
    let mut groups = groups(reply, &SelectSource::Static, heading).unwrap_or_default();
    groups.retain(|g| !g.options.is_empty());
    groups
}
