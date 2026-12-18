//! Plain cache records. No secrets live in any of them.

#[derive(Debug, Clone, PartialEq)]
pub struct WorkspaceRecord {
    pub team_id: String,
    pub team_name: String,
    pub team_url: String,
    pub self_user_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConversationKind {
    /// Public or private channel (see `is_private`).
    Channel,
    Im,
    Mpim,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ConversationRecord {
    pub id: String,
    pub name: String,
    pub kind: ConversationKind,
    pub is_private: bool,
    pub unread: bool,
    pub mentions: u32,
    pub latest_ts: Option<String>,
    /// User id of the other side of a direct message.
    pub dm_peer: Option<String>,
    /// User ids of a group direct message.
    pub mpim_members: Vec<String>,
    /// Slack's read cursor: the ts of the last message read.
    pub last_read: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UserRecord {
    pub id: String,
    pub name: String,
    pub real_name: String,
    pub display_name: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MessageRecord {
    pub channel: String,
    pub ts: String,
    pub user: Option<String>,
    pub text: String,
    pub edited: bool,
    pub reply_count: u32,
    pub subtype: Option<String>,
    /// Bot or integration name, for messages without `user`.
    pub author_name: Option<String>,
    /// Ts of the thread parent; equals `ts` on a parent, `None` outside threads.
    pub thread_ts: Option<String>,
    /// Ts of the newest reply, on a thread parent.
    pub latest_reply: Option<String>,
    pub reactions: Vec<ReactionRecord>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ReactionRecord {
    pub name: String,
    pub count: u32,
    pub users: Vec<String>,
}
