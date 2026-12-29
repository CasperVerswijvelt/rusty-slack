//! Realtime event parsing. Shapes follow Slack's RTM event docs and wee-slack;
//! unknown types and fields are ignored, never fatal.

use serde_json::Value;

use crate::decode::{Read, at, lost};
use crate::types::{
    Conversation, DndInfo, EmojiValue, Message, SectionKind, User, ViewOpened, ViewUpdated,
    conversation_from_event, conversation_name, flag_at, int_at, need_obj, need_str, need_ts,
    needed, num_at, raw_str_at, str_at, strs_at, ts_at,
};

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
    /// Presence of one or more users changed. The single `user` form is folded into `users`.
    PresenceChange {
        users: Vec<String>,
        presence: Presence,
    },
    /// The signed-in user set their own presence.
    ManualPresenceChange {
        presence: Presence,
    },
    UserTyping {
        channel: String,
        user: String,
        /// Set when typing in a thread (not documented, sent by the web client).
        thread_ts: Option<String>,
    },
    /// A user preference changed, such as `muted_channels`.
    PrefChange {
        name: String,
        value: Value,
    },
    /// A DM was opened. `user` is the peer when the event names one.
    ImCreated {
        channel: String,
        user: Option<String>,
    },
    MpimJoined {
        channel: String,
    },
    /// A DM was closed in the sidebar.
    ImClose {
        channel: String,
    },
    /// A closed DM was opened again. `user` is the peer when the event names one.
    ImOpen {
        channel: String,
        user: Option<String>,
    },
    /// A closed group DM was opened again (not in Slack's documented events, as
    /// [`Event::MpimClose`]).
    MpimOpen {
        channel: String,
    },
    /// A group DM was closed in the sidebar (not in Slack's documented events; sent by the
    /// web client's socket).
    MpimClose {
        channel: String,
    },
    /// A user's profile changed (`user_change`): the same user object as `users.info`.
    UserChange(User),
    /// A sidebar section was made or changed (`channel_section_upserted`). A field the
    /// event leaves out is `None`; `next_id` is also `None` on the tail.
    SectionUpserted {
        id: String,
        name: Option<String>,
        emoji: Option<String>,
        kind: Option<SectionKind>,
        next_id: Option<String>,
        /// Unix seconds.
        last_update: Option<i64>,
    },
    SectionDeleted {
        id: String,
    },
    /// Channels were added to a section (`channel_sections_channels_upserted`).
    SectionChannelsUpserted {
        section: String,
        channels: Vec<String>,
    },
    /// Channels were taken out of a section (`channel_sections_channels_removed`).
    SectionChannelsRemoved {
        section: String,
        channels: Vec<String>,
    },
    /// You follow a thread now (`thread_subscribed`), or no longer (`thread_unsubscribed`).
    ThreadSubscription {
        channel: String,
        thread_ts: String,
        active: bool,
    },
    /// A followed thread's read cursor moved (`thread_marked`).
    ThreadMarked {
        channel: String,
        thread_ts: String,
        last_read: Option<String>,
    },
    /// Any `star_*` event: the starred items changed. The shape is unconfirmed, so nothing of
    /// it is read; the list is fetched again.
    StarsChanged,
    /// Any `saved_*` event: the messages saved for later changed. Read like [`Event::StarsChanged`].
    SavedChanged,
    /// A message was pinned (`pin_added`). `ts` is the message's, when it is one.
    PinAdded {
        channel: String,
        ts: Option<String>,
        created_by: Option<String>,
    },
    /// A pin was removed (`pin_removed`). `has_pins` says whether the channel still has any.
    PinRemoved {
        channel: String,
        ts: Option<String>,
        has_pins: Option<bool>,
    },
    /// A channel's bookmarks changed. Only the channel is read: the list is refetched.
    BookmarkAdded {
        channel: String,
    },
    BookmarkUpdated {
        channel: String,
    },
    BookmarkRemoved {
        channel: String,
    },
    /// `user_status_changed`: a user with the status fields; the handle may be missing.
    UserStatusChanged(User),
    /// `user_profile_changed`: a user with the changed profile fields; the handle may be missing.
    UserProfileChanged(User),
    /// `file_shared`: file `file_id` was shared, in `channel` when the event names it.
    FileShared {
        file_id: String,
        channel: Option<String>,
    },
    /// `file_change`: file `file_id` changed, such as its processing ended.
    FileChange {
        file_id: String,
    },
    /// `file_deleted`: file `file_id` is gone.
    FileDeleted {
        file_id: String,
    },
    /// `dnd_updated`: the signed-in user's own Do Not Disturb state.
    DndUpdated(DndInfo),
    /// `dnd_updated_user`: someone else's.
    DndUpdatedUser {
        user: String,
        info: DndInfo,
    },
    /// `channel_rename`, `group_rename` or `mpim_rename`.
    ChannelRenamed {
        channel: String,
        name: String,
    },
    /// `channel_archive` or `group_archive` (`archived`), `channel_unarchive` or
    /// `group_unarchive`.
    ChannelArchived {
        channel: String,
        archived: bool,
    },
    /// `channel_deleted` or `group_deleted`.
    ChannelDeleted {
        channel: String,
    },
    /// `member_joined_channel`.
    MemberJoined {
        channel: String,
        user: String,
    },
    /// `member_left_channel`.
    MemberLeft {
        channel: String,
        user: String,
    },
    /// Any `subteam_*` event (created, updated, deleted, members changed, self added or
    /// removed): the user groups are refetched, the fields are not read.
    SubteamChanged,
    /// An app opened a dialog (`view_opened`), for any of the user's clients.
    ViewOpened(Box<ViewOpened>),
    /// An app changed a dialog (`view_updated`).
    ViewUpdated(Box<ViewUpdated>),
    /// `emoji_changed`: the team's custom emoji changed.
    EmojiChanged(EmojiChange),
    /// Any other event type.
    Unknown,
}

/// What `emoji_changed` says, by its `subtype`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EmojiChange {
    Add {
        name: String,
        value: EmojiValue,
    },
    Remove {
        names: Vec<String>,
    },
    Rename {
        old_name: String,
        new_name: String,
        /// What the new name stands for, when the event says it.
        value: Option<EmojiValue>,
    },
    /// No subtype, an unknown one or a missing field: the list has to be read again.
    Reload,
}

impl EmojiChange {
    fn parse(v: &Value) -> Self {
        let value = || str_at(v, "value").map(EmojiValue::from);
        let change = match v.get("subtype").and_then(Value::as_str) {
            Some("add") => str_at(v, "name")
                .zip(value())
                .map(|(name, value)| Self::Add { name, value }),
            Some("remove") => Some(strs_at(v, "names"))
                .filter(|names| !names.is_empty())
                .map(|names| Self::Remove { names }),
            Some("rename") => {
                str_at(v, "old_name")
                    .zip(str_at(v, "new_name"))
                    .map(|(old_name, new_name)| Self::Rename {
                        old_name,
                        new_name,
                        value: value(),
                    })
            }
            _ => None,
        };
        change.unwrap_or(Self::Reload)
    }
}

/// A user's presence. Other values Slack may send are not modelled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Presence {
    Active,
    Away,
}

impl Presence {
    pub(crate) fn parse(v: &Value) -> Option<Self> {
        let known = match v.get("presence").and_then(Value::as_str) {
            Some("active") => Some(Self::Active),
            Some("away") => Some(Self::Away),
            _ => None,
        };
        needed(v, "presence", "active or away", known)
    }
}

/// `None` for a frame that is not a usable event: no type, or a known type missing a field it
/// needs, which is noted.
pub(crate) fn parse(v: &Value) -> Option<Event> {
    let Some(kind) = str_at(v, "type") else {
        at("a socket frame", || lost("type", "text", v.get("type")));
        return None;
    };
    at(&kind, || event(&kind, v))
}

fn event(kind: &str, v: &Value) -> Option<Event> {
    let count = |key: &str| num_at::<u32>(v, key);
    Some(match kind {
        "message" => {
            let channel = need_str(v, "channel")?;
            match v.get("subtype").and_then(Value::as_str) {
                Some("message_changed" | "message_replied") => Event::MessageChanged {
                    channel,
                    message: Message::read(need_obj(v, "message")?)?,
                },
                Some("message_deleted") => Event::MessageDeleted {
                    channel,
                    ts: {
                        let before = || ts_at(v.get("previous_message")?, "ts");
                        let ts = ts_at(v, "deleted_ts").or_else(before);
                        needed(v, "deleted_ts", "a ts", ts)?
                    },
                },
                _ => Event::Message {
                    channel,
                    message: Message::read(v)?,
                },
            }
        }
        "reaction_added" | "reaction_removed" => {
            let item = need_obj(v, "item")?;
            if item.get("type").and_then(Value::as_str) != Some("message") {
                return Some(Event::Unknown);
            }
            let (channel, ts) = (need_str(item, "channel")?, need_ts(item, "ts")?);
            let (name, user) = (need_str(v, "reaction")?, need_str(v, "user")?);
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
            channel: need_str(v, "channel")?,
            ts: need_ts(v, "ts")?,
            unread_count: count("unread_count_display").or_else(|| count("unread_count")),
            mention_count: count("mention_count").or_else(|| count("mention_count_display")),
        },
        "channel_joined" | "group_joined" => Event::Joined {
            conversation: conversation_from_event(need_obj(v, "channel")?)?,
        },
        "channel_left" | "group_left" => Event::Left {
            channel: channel_id(v)?,
        },
        "presence_change" => {
            let mut users = strs_at(v, "users");
            if let Some(user) = str_at(v, "user")
                && !users.contains(&user)
            {
                users.push(user);
            }
            if users.is_empty() {
                lost("users", "a user", v.get("users"));
                return None;
            }
            Event::PresenceChange {
                users,
                presence: Presence::parse(v)?,
            }
        }
        "manual_presence_change" => Event::ManualPresenceChange {
            presence: Presence::parse(v)?,
        },
        "user_typing" => Event::UserTyping {
            channel: need_str(v, "channel")?,
            user: need_str(v, "user")?,
            thread_ts: ts_at(v, "thread_ts"),
        },
        "pref_change" => Event::PrefChange {
            name: need_str(v, "name")?,
            value: v.get("value").cloned().unwrap_or(Value::Null),
        },
        "im_created" => {
            let channel = v.get("channel");
            Event::ImCreated {
                channel: channel_id(v)?,
                user: str_at(v, "user").or_else(|| channel.and_then(|c| str_at(c, "user"))),
            }
        }
        "mpim_joined" => Event::MpimJoined {
            channel: channel_id(v)?,
        },
        "im_close" => Event::ImClose {
            channel: channel_id(v)?,
        },
        "im_open" => Event::ImOpen {
            channel: channel_id(v)?,
            user: str_at(v, "user"),
        },
        "mpim_open" => Event::MpimOpen {
            channel: channel_id(v)?,
        },
        "mpim_close" => Event::MpimClose {
            channel: channel_id(v)?,
        },
        "user_change" => {
            let user = need_obj(v, "user")?;
            let read = User::read(user)?;
            // A user without its handle is partial: storing it would blank the names.
            match str_at(user, "name") {
                Some(_) => Event::UserChange(read),
                None => Event::UserProfileChanged(read),
            }
        }
        "pin_added" | "pin_removed" => {
            let channel = str_at(v, "channel_id").or_else(|| str_at(v, "channel"));
            let channel = needed(v, "channel_id", "text", channel)?;
            let item = v.get("item");
            let ts = item
                .and_then(|i| i.get("message"))
                .and_then(|m| ts_at(m, "ts"));
            if kind == "pin_added" {
                Event::PinAdded {
                    channel,
                    ts,
                    created_by: item.and_then(|i| str_at(i, "created_by")),
                }
            } else {
                Event::PinRemoved {
                    channel,
                    ts,
                    has_pins: flag_at(v, "has_pins"),
                }
            }
        }
        "bookmark_added" | "bookmark_updated" | "bookmark_removed" => {
            let bookmark = v.get("bookmark");
            let channel = str_at(v, "channel_id")
                .or_else(|| str_at(v, "channel"))
                .or_else(|| bookmark.and_then(|b| str_at(b, "channel_id")));
            let channel = needed(v, "channel_id", "text", channel)?;
            match kind {
                "bookmark_added" => Event::BookmarkAdded { channel },
                "bookmark_updated" => Event::BookmarkUpdated { channel },
                _ => Event::BookmarkRemoved { channel },
            }
        }
        "user_status_changed" | "user_profile_changed" => {
            let user = User::read(need_obj(v, "user")?)?;
            if kind == "user_status_changed" {
                Event::UserStatusChanged(user)
            } else {
                Event::UserProfileChanged(user)
            }
        }
        "file_shared" | "file_change" => {
            let of_file = || str_at(v.get("file")?, "id");
            let file_id = str_at(v, "file_id").or_else(of_file);
            let file_id = needed(v, "file_id", "text", file_id)?;
            if kind == "file_shared" {
                Event::FileShared {
                    file_id,
                    channel: str_at(v, "channel_id"),
                }
            } else {
                Event::FileChange { file_id }
            }
        }
        "file_deleted" => Event::FileDeleted {
            file_id: need_str(v, "file_id")?,
        },
        "channel_section_upserted" => Event::SectionUpserted {
            id: need_str(v, "channel_section_id")?,
            name: raw_str_at(v, "name"),
            emoji: raw_str_at(v, "emoji"),
            kind: str_at(v, "channel_section_type").map(|t| SectionKind::parse(&t)),
            next_id: str_at(v, "next_channel_section_id"),
            last_update: int_at(v, "last_update"),
        },
        "channel_section_deleted" => Event::SectionDeleted {
            id: need_str(v, "channel_section_id")?,
        },
        "channel_sections_channels_upserted" | "channel_sections_channels_removed" => {
            let (section, channels) = (
                need_str(v, "channel_section_id")?,
                strs_at(v, "channel_ids"),
            );
            if kind == "channel_sections_channels_upserted" {
                Event::SectionChannelsUpserted { section, channels }
            } else {
                Event::SectionChannelsRemoved { section, channels }
            }
        }
        "thread_marked" => {
            let sub = need_obj(v, "subscription")?;
            Event::ThreadMarked {
                channel: need_str(sub, "channel")?,
                thread_ts: need_ts(sub, "thread_ts")?,
                last_read: ts_at(sub, "last_read"),
            }
        }
        "thread_subscribed" | "thread_unsubscribed" => {
            let sub = need_obj(v, "subscription")?;
            Event::ThreadSubscription {
                channel: need_str(sub, "channel")?,
                thread_ts: need_ts(sub, "thread_ts")?,
                active: kind == "thread_subscribed",
            }
        }
        "dnd_updated" => Event::DndUpdated(DndInfo::from_status(need_obj(v, "dnd_status")?)),
        "dnd_updated_user" => Event::DndUpdatedUser {
            user: need_str(v, "user")?,
            info: DndInfo::from_status(need_obj(v, "dnd_status")?),
        },
        // `mpim_rename` was never recorded: docs/live-testing.md, "Named group DMs".
        "channel_rename" | "group_rename" | "mpim_rename" => {
            let channel = need_obj(v, "channel")?;
            // Read as a group DM's: a channel's `name` comes first either way.
            let name = conversation_name(channel, true);
            Event::ChannelRenamed {
                channel: need_str(channel, "id")?,
                name: needed(
                    channel,
                    "name",
                    "a name",
                    Some(name).filter(|n| !n.is_empty()),
                )?,
            }
        }
        "channel_archive" | "group_archive" | "channel_unarchive" | "group_unarchive" => {
            Event::ChannelArchived {
                channel: channel_id(v)?,
                archived: kind.ends_with("_archive"),
            }
        }
        "channel_deleted" | "group_deleted" => Event::ChannelDeleted {
            channel: channel_id(v)?,
        },
        "member_joined_channel" | "member_left_channel" => {
            let (channel, user) = (channel_id(v)?, need_str(v, "user")?);
            if kind == "member_joined_channel" {
                Event::MemberJoined { channel, user }
            } else {
                Event::MemberLeft { channel, user }
            }
        }
        "emoji_changed" => Event::EmojiChanged(EmojiChange::parse(v)),
        "view_opened" => Event::ViewOpened(Box::new(ViewOpened::from_value(v)?)),
        "view_updated" => Event::ViewUpdated(Box::new(ViewUpdated::from_value(v)?)),
        kind if kind.starts_with("subteam_") => Event::SubteamChanged,
        kind if kind.starts_with("star_") => Event::StarsChanged,
        kind if kind.starts_with("saved_") => Event::SavedChanged,
        _ => Event::Unknown,
    })
}

/// `channel` as a plain id or as an object with an `id`.
fn channel_id(v: &Value) -> Option<String> {
    let id = str_at(v, "channel").or_else(|| str_at(v.get("channel")?, "id"));
    needed(v, "channel", "a channel id", id)
}
