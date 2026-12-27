//! Composer data: slash commands (`client.appCommands`, `commands.list`, `chat.command`) and
//! user groups (`usergroups.list`). An entry without a name or id is
//! left out.

use serde_json::Value;

use super::Message;
use super::value::{count_at, flag_at, need_str, needed, str_at, strs_at, ts_at, whole_list};
use crate::decode::{Read, inside, lost};

/// One slash command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlashCommand {
    /// With the slash, such as `/remind`.
    pub name: String,
    pub desc: String,
    pub usage: String,
    pub kind: CommandKind,
    pub app_name: Option<String>,
    pub aliases: Vec<String>,
    pub canonical_name: Option<String>,
    /// `is_runnable_from_thread`; true when absent, as real `client.appCommands` items are.
    pub runnable_in_thread: bool,
}

/// A command's `type`. `Client` is for commands this app handles itself; Slack never sends it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandKind {
    Core,
    App,
    Service,
    Client,
    Other(String),
}

impl CommandKind {
    fn from_wire(kind: Option<String>) -> Self {
        match kind.as_deref() {
            Some("core") => Self::Core,
            Some("app") => Self::App,
            Some("service") => Self::Service,
            Some("client") => Self::Client,
            _ => Self::Other(kind.unwrap_or_default()),
        }
    }
}

impl SlashCommand {
    /// A command object; `fallback_name` (a `commands.list` key) when it has no name.
    pub(crate) fn from_value(v: &Value, fallback_name: Option<&str>) -> Option<Self> {
        let name = str_at(v, "name").or_else(|| fallback_name.map(str::to_owned));
        let name = needed(v, "name", "text", name.filter(|n| !n.is_empty()))?;
        Some(Self {
            name,
            desc: str_at(v, "desc").unwrap_or_default(),
            usage: str_at(v, "usage").unwrap_or_default(),
            kind: CommandKind::from_wire(str_at(v, "type")),
            app_name: str_at(v, "app_name"),
            aliases: strs_at(v, "aliases"),
            canonical_name: str_at(v, "canonical_name"),
            runnable_in_thread: flag_at(v, "is_runnable_from_thread").unwrap_or(true),
        })
    }

    /// `client.appCommands` (`commands` array) or `commands.list` (`commands` map), by name.
    /// `None` for a list that cannot be read.
    pub(crate) fn list_from(body: &Value) -> Option<Vec<Self>> {
        let mut list: Vec<Self> = match body.get("commands") {
            Some(Value::Object(m)) => inside("commands", || {
                let list: Vec<_> = (m.iter())
                    .filter_map(|(name, v)| {
                        if !v.is_object() {
                            lost("", "an object", Some(v));
                            return None;
                        }
                        // A list with holes has numbers for names.
                        let name = name.parse::<u32>().is_err().then_some(name.as_str());
                        Self::from_value(v, name)
                    })
                    .collect();
                (m.is_empty() || !list.is_empty()).then_some(list)
            })?,
            _ => whole_list(body, "commands", |v| Self::from_value(v, None))?,
        };
        list.sort_by(|a, b| a.name.cmp(&b.name));
        Some(list)
    }
}

/// The answer of `chat.command`: the mrkdwn shown to the viewer, if any.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommandReply {
    pub response: Option<String>,
}

/// A user group (subteam). `users` is filled only when listed with `include_users`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserGroup {
    /// `S...`.
    pub id: String,
    /// Without the `@`.
    pub handle: String,
    pub name: String,
    pub description: String,
    pub user_count: u32,
    pub users: Vec<String>,
}

impl UserGroup {
    /// `None` for a list that cannot be read.
    pub(crate) fn list_from(body: &Value) -> Option<Vec<Self>> {
        whole_list(body, "usergroups", |v| {
            Some(Self {
                id: need_str(v, "id")?,
                handle: str_at(v, "handle").unwrap_or_default(),
                name: str_at(v, "name").unwrap_or_default(),
                description: str_at(v, "description").unwrap_or_default(),
                user_count: count_at(v, "user_count"),
                users: strs_at(v, "users"),
            })
        })
    }
}

/// A message `chat.postMessage` posted: the conversation (a DM's id when posted to a user)
/// and its ts,
/// empty when Slack took the message but did not name it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostedMessage {
    pub channel: String,
    pub ts: String,
    pub message: Message,
}

impl PostedMessage {
    /// The answer to a post Slack accepted. What it lacks comes from `sent`, posted to
    /// `channel`: failing here would invite sending it again.
    pub(crate) fn read(body: &Value, channel: &str, sent: Message) -> Self {
        let message = body.get("message").filter(|m| m.is_object());
        let ts = ts_at(body, "ts").or_else(|| ts_at(message?, "ts"));
        let ts = needed(body, "ts", "a ts", ts).unwrap_or_default();
        let message = message.and_then(|m| {
            let mut m = m.clone();
            m["ts"] = Value::from(ts.as_str());
            if str_at(&m, "text").is_none() {
                m["text"] = Value::from(sent.text.as_str());
            }
            Message::read(&m)
        });
        Self {
            channel: str_at(body, "channel").unwrap_or_else(|| channel.to_owned()),
            message: message.unwrap_or(Message {
                ts: ts.clone(),
                ..sent
            }),
            ts,
        }
    }
}
