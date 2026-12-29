//! The data of a view, ready to draw.

use super::DmList;
use crate::media::MediaKey;
use crate::view::{ChannelKind, MessageRow};
use slack_api::Presence;
use std::sync::Arc;

/// Which messages the Activity view lists (D8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ActivityFilter {
    All,
    Mentions,
    Threads,
    Reactions,
}

/// The tabs of the Later view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LaterTab {
    InProgress,
    Archived,
    Completed,
}

/// The tabs of the "Drafts & sent" view but Scheduled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DraftsTab {
    Drafts,
    Sent,
}

/// A place to show. `Home` is the channel sidebar and the selected conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ViewKind {
    Home,
    Dms,
    Activity(ActivityFilter),
    Later(LaterTab),
    Files,
    Unreads,
    Threads,
    /// Messages scheduled to send later (D23).
    Scheduled,
    /// Find people and user groups.
    People,
    /// "Drafts & sent"; [`ViewKind::Scheduled`] is its third tab.
    Drafts(DraftsTab),
}

impl ViewKind {
    /// A list shown in place of the channel sidebar, beside the conversation (D21). The others
    /// but `Home` cover the message pane.
    pub fn is_side_list(self) -> bool {
        matches!(self, Self::Dms | Self::Activity(_) | Self::Later(_))
    }

    /// A tab of "Drafts & sent": one sidebar row and one step of history.
    pub fn is_drafts(self) -> bool {
        matches!(self, Self::Drafts(_) | Self::Scheduled)
    }
}

/// Whether a view (or an Unreads group) has its data.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum ViewStatus {
    #[default]
    Loading,
    Ready,
    /// Plain words for the user.
    Error(String),
}

/// The shown view, ready to draw. Rebuilt only when what it shows changed (P4).
#[derive(Debug, Clone, PartialEq)]
pub struct ViewData {
    pub kind: ViewKind,
    pub state: ViewStatus,
    pub body: ViewBody,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ViewBody {
    /// A view with nothing to show yet.
    None,
    Unreads(super::UnreadList),
    Threads(ThreadList),
    Dms(DmList),
    Activity(crate::activity::ActivityList),
    Later(crate::saved::LaterList),
    Files(Vec<crate::files::FileItem>),
    Scheduled(crate::scheduled::ScheduledView),
    People(crate::people_view::PeopleView),
    Drafts(Vec<crate::drafts_view::DraftRow>),
    Sent(crate::drafts_view::SentList),
}

impl ViewData {
    pub fn drafts(&self) -> &[crate::drafts_view::DraftRow] {
        match &self.body {
            ViewBody::Drafts(rows) => rows,
            _ => &[],
        }
    }

    pub fn sent(&self) -> Option<&crate::drafts_view::SentList> {
        match &self.body {
            ViewBody::Sent(s) => Some(s),
            _ => None,
        }
    }

    pub fn scheduled(&self) -> Option<&crate::scheduled::ScheduledView> {
        match &self.body {
            ViewBody::Scheduled(s) => Some(s),
            _ => None,
        }
    }

    pub fn people(&self) -> Option<&crate::people_view::PeopleView> {
        match &self.body {
            ViewBody::People(p) => Some(p),
            _ => None,
        }
    }

    pub fn unreads(&self) -> &[UnreadGroup] {
        self.unread_list().map_or(&[], |l| &l.groups)
    }

    pub fn unread_list(&self) -> Option<&super::UnreadList> {
        match &self.body {
            ViewBody::Unreads(l) => Some(l),
            _ => None,
        }
    }

    pub fn threads(&self) -> Option<&ThreadList> {
        match &self.body {
            ViewBody::Threads(t) => Some(t),
            _ => None,
        }
    }

    pub fn dms(&self) -> &[DmRow] {
        self.dm_list().map_or(&[], |l| &l.rows)
    }

    pub fn dm_list(&self) -> Option<&DmList> {
        match &self.body {
            ViewBody::Dms(d) => Some(d),
            _ => None,
        }
    }

    pub fn activity(&self) -> Option<&crate::activity::ActivityList> {
        match &self.body {
            ViewBody::Activity(a) => Some(a),
            _ => None,
        }
    }

    /// The items of the shown Later tab.
    pub fn later(&self) -> Option<&[crate::saved::SavedItem]> {
        self.later_list().map(|l| l.items.as_slice())
    }

    pub fn later_list(&self) -> Option<&crate::saved::LaterList> {
        match &self.body {
            ViewBody::Later(l) => Some(l),
            _ => None,
        }
    }

    pub fn files(&self) -> Option<&[crate::files::FileItem]> {
        match &self.body {
            ViewBody::Files(f) => Some(f),
            _ => None,
        }
    }
}

/// One conversation of the Unreads view (D10): its messages after the read cursor.
#[derive(Debug, Clone, PartialEq)]
pub struct UnreadGroup {
    pub channel: String,
    /// `#name`, the person, or the group's people.
    pub title: String,
    pub kind: ChannelKind,
    /// The person's profile image, for a DM.
    pub avatar: Option<MediaKey>,
    pub mentions: u32,
    pub state: ViewStatus,
    /// More unread messages than the rows shown (#71).
    pub more: bool,
    pub rows: Vec<Arc<MessageRow>>,
}

/// The Threads view (D9): followed threads, unread first, then newest reply first.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ThreadList {
    pub items: Vec<ThreadItem>,
    /// [`crate::Command::LoadMoreThreads`] has a page to load.
    pub has_more: bool,
    pub loading_more: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ThreadItem {
    pub channel: String,
    pub thread_ts: String,
    /// The conversation's title (`#name` or the people).
    pub title: String,
    pub kind: ChannelKind,
    /// The person's profile image, for a DM.
    pub avatar: Option<MediaKey>,
    /// The root, then the newest replies, oldest first: 2, and those that came or were sent
    /// since. Then the replies being sent or not sent, as in the thread pane.
    pub rows: Vec<Arc<MessageRow>>,
    /// Replies of the thread not among `rows`.
    pub hidden: u32,
    /// Unread replies; 0 when read.
    pub unread: u32,
    /// A reply can be written here. False with no `composer_bar` while that is not known.
    pub can_reply: bool,
    /// Stands in for the reply box: archived, or you are not in the channel.
    pub composer_bar: Option<crate::ComposerBar>,
    /// The "Also send to" checkbox, as [`crate::ThreadView::broadcast_label`].
    pub broadcast_label: String,
    pub broadcast_target: Option<String>,
    /// Your newest message shown here that Up in the empty box edits.
    pub last_own_ts: Option<String>,
}

impl ThreadItem {
    pub fn root(&self) -> &Arc<MessageRow> {
        &self.rows[0]
    }

    /// The replies among `rows`.
    pub fn replies(&self) -> &[Arc<MessageRow>] {
        &self.rows[1..]
    }
}

/// One direct message or group DM of the DMs view, newest first.
#[derive(Debug, Clone, PartialEq)]
pub struct DmRow {
    pub id: String,
    pub name: String,
    /// What a search finds the row by: `name`, and every name of its people (not you).
    pub names: Vec<String>,
    /// The Unreads switch leaves it out ([`DmList::visible`]).
    pub out_of_sight: bool,
    pub kind: ChannelKind,
    pub avatar: Option<MediaKey>,
    /// A group DM's people, you included; 0 for a DM.
    pub member_count: u32,
    pub presence: Option<Presence>,
    /// A direct message's person's status.
    pub status: Option<crate::StatusChip>,
    /// Drawn bold; never for a muted conversation.
    pub unread: bool,
    pub mentions: u32,
    /// The last message as one plain line ("You: " before your own); empty while unknown.
    pub preview: String,
    pub latest_ts: Option<String>,
    /// When the last message came: the time today, "Yesterday", the weekday within a week, else
    /// "Dec 14"; empty while unknown.
    pub time_label: String,
}

/// A row of the sidebar's top group (Unreads, Threads, Later).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopItem {
    pub kind: ViewKind,
    pub title: String,
    pub bold: bool,
    /// A mention count badge; 0 draws none.
    pub count: u32,
    /// A count drawn as plain text (Scheduled); 0 draws none.
    pub plain: usize,
}
