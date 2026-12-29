//! `conversations.info` for the details view. Only the id is needed.

use serde_json::Value;

use super::boot::conversation_name;
use super::value::{bool_at, flag_at, int_at, need_obj, need_str, num_at, str_at};

/// A conversation's topic or purpose.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConversationNote {
    pub value: String,
    /// Who set it (`U...`).
    pub creator: Option<String>,
    /// Unix seconds, `None` when never set.
    pub last_set: Option<i64>,
}

impl ConversationNote {
    fn from_value(v: Option<&Value>) -> Self {
        let Some(v) = v else {
            return Self::default();
        };
        Self {
            value: str_at(v, "value").unwrap_or_default(),
            creator: str_at(v, "creator"),
            last_set: int_at(v, "last_set").filter(|t| *t > 0),
        }
    }
}

/// What `conversations.info` says about one conversation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConversationInfo {
    pub id: String,
    /// Empty for a DM.
    pub name: String,
    pub is_private: bool,
    pub is_general: bool,
    pub is_archived: bool,
    /// `None` when the reply leaves it out, as it may for a DM.
    pub is_member: Option<bool>,
    pub is_im: bool,
    pub is_mpim: bool,
    pub is_org_mandatory: bool,
    /// Starred by the signed-in user (also set for channels starred in the sidebar).
    pub is_starred: bool,
    pub creator: Option<String>,
    /// A DM's other person.
    pub user: Option<String>,
    /// Unix seconds.
    pub created: Option<i64>,
    pub topic: ConversationNote,
    pub purpose: ConversationNote,
    /// Present when asked for with `include_num_members`.
    pub num_members: Option<u32>,
}

impl ConversationInfo {
    /// The `channel` object of the reply; `None` without an id.
    pub(crate) fn from_reply(body: &Value) -> Option<Self> {
        let c = need_obj(body, "channel")?;
        Some(Self {
            id: need_str(c, "id")?,
            name: conversation_name(c, bool_at(c, "is_mpim")),
            is_private: bool_at(c, "is_private"),
            is_general: bool_at(c, "is_general"),
            is_archived: bool_at(c, "is_archived"),
            is_member: flag_at(c, "is_member"),
            is_im: bool_at(c, "is_im"),
            is_mpim: bool_at(c, "is_mpim"),
            is_org_mandatory: bool_at(c, "is_org_mandatory"),
            is_starred: bool_at(c, "is_starred"),
            creator: str_at(c, "creator"),
            user: str_at(c, "user"),
            created: int_at(c, "created").filter(|t| *t > 0),
            topic: ConversationNote::from_value(c.get("topic")),
            purpose: ConversationNote::from_value(c.get("purpose")),
            num_members: num_at(c, "num_members"),
        })
    }
}
