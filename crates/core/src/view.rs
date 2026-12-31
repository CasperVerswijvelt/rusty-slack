//! Rows ready to draw.

use crate::media::MediaKey;
use crate::mrkdwn::{EmojiRef, NameLookup, Span};
use crate::quick_reactions::base;
use crate::rows::content::{AttachmentRow, BlockRow};
use crate::search_state::mpdm_handles;
use slack_api::Presence;
use slack_api::is_custom_group_name;
use slack_store::{ConversationKind, ConversationRecord};
use std::sync::Arc;

pub(crate) use crate::view_rows::{
    build_row, clock_label, divider_index, local_time, ts_key, ts_num, unread_of,
};
pub use crate::view_rows::{
    day_neighbour, message_neighbours, message_rows, newest_message, oldest_message, page_neighbour,
};

mod files;
pub use files::{FileLook, FileRow, ImagePreview, size_label};
pub(crate) use files::{INLINE, PREVIEW_MAX, file_row, kind_label};

pub use crate::rows::runs::{JoinRun, Membership};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelKind {
    Channel,
    PrivateChannel,
    Im,
    Mpim,
}

impl ChannelKind {
    /// A channel, public or private: not a direct message.
    pub fn is_channel(self) -> bool {
        matches!(self, Self::Channel | Self::PrivateChannel)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChannelRow {
    pub id: String,
    /// The other person of a direct message.
    pub peer: Option<String>,
    pub name: String,
    pub kind: ChannelKind,
    /// Drawn as unread (bold). Never for a muted conversation: only its mentions show.
    pub unread: bool,
    pub mentions: u32,
    /// A direct message's person.
    pub avatar: Option<MediaKey>,
    /// The conversation's composer holds a draft (thread drafts do not count).
    pub has_draft: bool,
    /// When it was last active, unix seconds; `None` when unknown.
    pub last_activity: Option<i64>,
    /// A group DM's people, you included; 0 for any other row.
    pub member_count: u32,
    /// Muted: drawn dimmed, never bold; its mentions still count.
    pub muted: bool,
    /// A direct message's person is active or away; `None` when unknown or not a DM.
    pub presence: Option<Presence>,
    /// Not drawn ([`crate::out_of_sight`]: collapsed, filtered or muted away), but kept for
    /// Cmd+K and the rail badge.
    pub out_of_sight: bool,
    /// In the Starred section.
    pub starred: bool,
    /// A direct message's person has a status with an emoji that has not ended (D10, D11).
    pub status: Option<crate::StatusChip>,
    /// What a screen reader says for the row (filled when the sidebar rows are built).
    pub a11y_label: String,
    /// The workspace's #general ([`is_general`]).
    pub general: bool,
    /// A direct message's person by their other name ([`crate::display::second_name`]); empty
    /// when there is none or it is not a DM.
    pub second_name: String,
    /// What a search writes to mean a direct message's person; empty for the rest.
    pub search_name: String,
    /// A group DM's last message day, short ("Apr 17"); empty for the rest or without one.
    pub last_message: String,
    /// A direct message's person by every name besides the shown one, for matching.
    pub aliases: Vec<String>,
    /// The built-in section the conversation is in when no other lists it: Channels, Direct
    /// messages or Apps.
    pub home: crate::view_sidebar::SectionKind,
    /// A direct message with a VIP.
    pub vip: bool,
    /// A direct message's row offers to add or remove them as a VIP.
    pub vip_can_change: bool,
    /// Set in "VIP unreads": the section the row belongs to ([`ChannelRow::real_section`]).
    pub lifted_from: Option<crate::RealSection>,
}

/// Whether channel `id` named `name` is #general: the channel Slack's `is_general` flag marks
/// (`flagged`), or by name when no channel carried the flag.
pub(crate) fn is_general(flagged: Option<&str>, id: &str, name: &str) -> bool {
    flagged.map_or(name == "general", |g| g == id)
}

impl ChannelRow {
    /// The text on a direct message's avatar tile when it has no picture: a group DM counts its
    /// people (you included), a person shows their initial.
    pub fn tile_label(&self) -> String {
        match self.kind {
            ChannelKind::Mpim => self.member_count.to_string(),
            _ => initial(&self.name),
        }
    }

    /// What "Copy name" copies: `#name` for a channel, the shown name for a DM.
    pub fn copy_name(&self) -> String {
        title(self)
    }

    /// Leave channel is offered: a channel (not a DM) other than #general, which Slack refuses.
    pub fn can_leave(&self) -> bool {
        self.kind.is_channel() && !self.general
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SidebarSection {
    pub title: String,
    pub rows: Vec<ChannelRow>,
    /// Slack's `channel_section_id`; `channels` and `direct_messages` in fallback mode.
    pub id: String,
    pub kind: crate::view_sidebar::SectionKind,
    pub collapsed: bool,
    /// The section's own filter; `None` is "Same as sidebar".
    pub show: Option<crate::view_sidebar::Show>,
    /// The filter in force here.
    pub effective_show: crate::view_sidebar::Show,
    /// Custom sections only.
    pub can_rename: bool,
    pub can_delete: bool,
    /// The emoji drawn in the icon's place: a bare name, which may be unknown.
    pub emoji: Option<String>,
    /// The section's own sort; `None` is "Same as sidebar".
    pub sort: Option<crate::view_sidebar::Sort>,
    /// The sort in force here.
    pub effective_sort: crate::view_sidebar::Sort,
    /// Another section is above or below it ([`crate::ViewState::section_step`]).
    pub can_move_up: bool,
    pub can_move_down: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MessageRow {
    pub ts: String,
    pub author: String,
    pub time_label: String,
    /// "Nov 14th, 2023 at 22:13", on a row not sent that no day line dates.
    pub dated_time: Option<String>,
    /// "Monday, 14 December 2026 at 16:28:05": the time's tooltip.
    pub full_time: String,
    /// "Nov 14th, 2023": the forward modal's "Posted in #channel | date" line.
    pub date_label: String,
    /// The local day this message opens: the first of its day in the list, else `None`.
    pub day: Option<chrono::NaiveDate>,
    pub show_header: bool,
    pub spans: Vec<Span>,
    /// The message is emoji and nothing else, few enough to draw large.
    pub only_emoji: bool,
    pub edited: bool,
    pub reply_count: u32,
    /// Who replied, on a thread parent with replies.
    pub repliers: Vec<crate::Replier>,
    /// The newest reply of that thread.
    pub last_reply: Option<crate::LastReply>,
    pub reactions: Vec<ReactionRow>,
    /// The author's profile image.
    pub avatar: Option<MediaKey>,
    /// The emoji a bot message has for an avatar, drawn in place of `avatar`.
    pub avatar_emoji: Option<EmojiRef>,
    /// Sent by an app or bot: the "APP" badge.
    pub app: bool,
    pub files: Vec<FileRow>,
    /// Drawn muted under the text, a line each: files that are gone or not yours to see, or that
    /// nothing of the message can be shown.
    pub notes: Vec<&'static str>,
    /// A `/me` message: `spans` are slanted, and it reads as "Ana waves".
    pub me: bool,
    /// Written by the signed-in user.
    pub is_own: bool,
    /// The pill counts it: sent, written by someone else or an app, no system line.
    pub countable: bool,
    /// Your own message only: what the edit field starts with ([`crate::edit_text`] of the raw text).
    pub edit_text: Option<String>,
    /// Your own message only: what the rich edit starts with ([`crate::edit_doc`]: its
    /// `rich_text` blocks, else its text).
    pub edit_doc: Option<crate::Doc>,
    /// A thread reply also sent to the channel.
    pub broadcast: bool,
    /// Of such a reply: its thread's parent on one line; `None` while not known.
    pub root_preview: Option<String>,
    /// The ts of the thread's root when the message starts a thread or is in one (for a
    /// broadcast, its parent's); `None` otherwise.
    pub thread_ts: Option<String>,
    /// The "New" divider sits above this row.
    pub new_divider: bool,
    pub send_state: SendState,
    /// Set on a pending or failed row: the id for [`crate::Command::RetrySend`] and
    /// [`crate::Command::DiscardFailed`].
    pub local_id: Option<u64>,
    /// Saved for later and not completed (D7): the toolbar shows Saved.
    pub saved: bool,
    /// Saved with a reminder set (D7): the menus offer Remove reminder.
    pub reminder: bool,
    /// Link previews, bot attachments and forwarded cards, in order.
    pub attachments: Vec<AttachmentRow>,
    /// Block Kit content (bot messages). `spans` is empty when a block has text; controls,
    /// dividers and untitled images leave the message's text in place.
    pub blocks: Vec<BlockRow>,
    /// Who pinned the message, as the "Pinned by" line says it (filled by pins).
    pub pinned_by: Option<String>,
    /// The author's status while it has not ended (D10, D11).
    pub author_status: Option<crate::StatusChip>,
    /// The author's user id (for their profile); `None` for a bot or a system message.
    pub author_id: Option<String>,
    /// Your keywords in the text, highlighted: (index into `spans`, byte range of that text
    /// span), in order. Only plain text spans carry them.
    pub keyword_hits: Vec<(usize, std::ops::Range<usize>)>,
    /// A theme written in the message, offered under it.
    pub theme: Option<crate::theme::SharedTheme>,
    /// The line says someone joined or left.
    pub membership: Option<Membership>,
    /// Set on a row that stands for a run of join and leave lines. Its `ts` is the newest.
    pub run: Option<Box<JoinRun>>,
}

impl MessageRow {
    /// The time where a line has room for its day, when the row says it.
    pub fn header_time(&self) -> &str {
        self.dated_time.as_deref().unwrap_or(&self.time_label)
    }

    /// The time as the avatar's column has room for it: without AM or PM, as Slack shows it.
    pub fn lead_time(&self) -> &str {
        let t = self.time_label.as_str();
        t.strip_suffix(" AM")
            .or_else(|| t.strip_suffix(" PM"))
            .unwrap_or(t)
    }
}

impl MessageRow {
    /// Whether message `ts` is shown by this row.
    pub fn holds(&self, ts: &str) -> bool {
        self.ts == ts || (self.run.as_ref()).is_some_and(|r| r.older.iter().any(|t| t == ts))
    }

    /// What the list names the row by: the ts, or a run's key, which stays as the run grows.
    pub fn key(&self) -> &str {
        self.run.as_ref().map_or(&self.ts, |r| &r.key)
    }

    /// The oldest message the row shows.
    pub fn oldest_ts(&self) -> &str {
        (self.run.as_ref().and_then(|r| r.older.first())).unwrap_or(&self.ts)
    }

    /// The ts of every message the row shows, oldest first.
    pub fn all_ts(&self) -> impl Iterator<Item = &str> {
        let older = self.run.iter().flat_map(|r| &r.older);
        older.chain([&self.ts]).map(String::as_str)
    }

    /// The ts of the thread this message opens: its parent's for a reply (also a broadcast),
    /// its own otherwise.
    pub fn thread_root(&self) -> &str {
        self.thread_ts.as_deref().unwrap_or(&self.ts)
    }

    /// The name of your reaction with emoji `name` in whatever skin tone, `name` itself first.
    pub fn own_reaction(&self, name: &str) -> Option<&str> {
        let mine = || {
            let mine = self.reactions.iter().filter(|r| r.mine);
            mine.map(|r| r.emoji.name.as_str())
        };
        mine()
            .find(|n| *n == name)
            .or_else(|| mine().find(|n| base(n) == base(name)))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReactionRow {
    pub emoji: EmojiRef,
    pub count: u32,
    /// The signed-in user reacted with it.
    pub mine: bool,
    /// Who reacted, for the tooltip: "Ana, Ben, and you".
    pub who: String,
    /// `who` lacks names that [`crate::Command::NameReactors`] can load.
    pub unnamed: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SendState {
    #[default]
    Sent,
    Pending,
    Failed,
}

/// The open thread: its parent first, then the replies, oldest first.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ThreadView {
    pub channel: String,
    pub root_ts: String,
    /// The conversation as the header names it after "Thread": "#name" or the person's name.
    pub title: String,
    /// Shared with earlier views while unchanged.
    pub rows: Vec<Arc<MessageRow>>,
    /// The label of the composer's "Also send" checkbox, then `broadcast_target` in bold.
    pub broadcast_label: String,
    /// The channel the reply also goes to ("#name"), drawn bold; `None` in a DM or group DM.
    pub broadcast_target: Option<String>,
    /// The newest reply (or parent) of the signed-in user.
    pub last_own_ts: Option<String>,
    /// The thread's newest message, the root when it has no reply; `None` until Slack sent
    /// the replies.
    pub latest_ts: Option<String>,
    /// What [`crate::pill`] counts from over `rows`.
    pub pill: crate::PillList,
    /// Stands in for the reply composer in a channel you are not in, or an archived one.
    pub composer_bar: Option<crate::ComposerBar>,
}

/// The conversation's title: "#name" for channels, the sidebar name otherwise.
pub(crate) fn title(row: &ChannelRow) -> String {
    match row.kind {
        ChannelKind::Channel | ChannelKind::PrivateChannel => format!("#{}", row.name),
        ChannelKind::Im | ChannelKind::Mpim => row.name.clone(),
    }
}

/// Slack's label for the thread reply checkbox that also posts to the conversation, and the
/// channel name it bolds.
pub(crate) fn broadcast_label(row: &ChannelRow) -> (String, Option<String>) {
    match row.kind {
        ChannelKind::Channel | ChannelKind::PrivateChannel => {
            ("Also send to ".into(), Some(format!("#{}", row.name)))
        }
        ChannelKind::Im => ("Also send as direct message".into(), None),
        ChannelKind::Mpim => ("Also send to the group".into(), None),
    }
}

/// Who reads the rows, and their read cursor for the "New" divider.
#[derive(Debug, Clone, Copy, Default)]
pub struct RowContext<'a> {
    pub self_id: Option<&'a str>,
    /// The cursor as it was when the conversation opened. `None`: no divider.
    pub read_cursor: Option<&'a str>,
    /// Saved messages (not completed), by channel then ts; `None`: none shows saved.
    pub saved: Option<&'a crate::saved::OpenSet>,
    /// `None`: the controls of app messages cannot be used here.
    pub uses: Option<&'a crate::interact::Uses>,
    /// `None`: text files cannot be expanded here.
    pub texts: Option<&'a crate::text_files::TextFiles>,
    /// Files left out of the rows; `None`: every file shows.
    pub hidden_files: Option<&'a crate::hidden_files::HiddenFiles>,
}

/// Mention badge text: the count, "99+" above 99.
pub fn badge_text(mentions: u32) -> String {
    if mentions > 99 {
        "99+".into()
    } else {
        mentions.to_string()
    }
}

/// "1 reply" or "N replies".
pub fn reply_label(count: u32) -> String {
    if count == 1 {
        "1 reply".into()
    } else {
        format!("{count} replies")
    }
}

/// The avatar placeholder letter: the first letter or digit of `name`, upper case ("?" if none).
pub fn initial(name: &str) -> String {
    name.chars()
        .find(|c| c.is_alphanumeric())
        .map_or_else(|| "?".into(), |c| c.to_uppercase().collect())
}

/// How a conversation is named: the channel's name, the person's name, or the group's own name, else its people.
/// The one naming the sidebar, the jump list and notifications share.
pub(crate) fn conversation_name(c: &ConversationRecord, names: &impl NameLookup) -> String {
    let user = |id: &String| names.user_or_unknown(id);
    match c.kind {
        ConversationKind::Channel => c.name.clone(),
        ConversationKind::Im => c.dm_peer.as_ref().map_or_else(|| c.name.clone(), user),
        // A custom name; else `name` is Slack's `mpdm-` handle, and the members name it.
        ConversationKind::Mpim if is_custom_group_name(&c.name) => c.name.clone(),
        ConversationKind::Mpim if c.mpim_members.is_empty() => mpdm_handles(&c.name),
        ConversationKind::Mpim => c
            .mpim_members
            .iter()
            .map(user)
            .collect::<Vec<_>>()
            .join(", "),
    }
}

#[cfg(test)]
mod tests;
