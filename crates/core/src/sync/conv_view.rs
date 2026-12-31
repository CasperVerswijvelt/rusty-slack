//! What the published view says about one open conversation.

#[cfg(doc)]
use super::Command;
use crate::view::{MessageRow, ThreadView};
use slack_api::Presence;
use std::sync::Arc;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ConvView {
    pub selected: Option<String>,
    /// `#name` for channels, the peer names for DMs, empty when nothing is selected.
    pub channel_title: String,
    /// Rows of the open conversation, oldest first. Unchanged rows are shared with earlier
    /// views, so a publish costs what changed.
    pub messages: Vec<Arc<MessageRow>>,
    /// Older messages exist before the first of `messages` (D32).
    pub has_older: bool,
    /// The paging before the first of `messages`; `failed` leaves `has_older` false while
    /// [`Command::LoadOlder`] may ask again.
    pub older: crate::PageState,
    /// The newest sent message of the signed-in user among `messages`.
    pub last_own_ts: Option<String>,
    /// Slack sent the newest messages of the open conversation, and `messages` reach them.
    pub latest_known: bool,
    /// Slack has not answered for this conversation's messages and is being asked: no rows
    /// yet does not mean that there are none.
    pub history_pending: bool,
    /// The newest message `+:emoji:` in the box reacts to; `None` while `latest_known` is not.
    pub latest_ts: Option<String>,
    /// "Message #name" or "Message <name>"; empty when nothing is selected.
    pub composer_placeholder: String,
    /// What VoiceOver calls the message pane: the title, or "Messages" when nothing is open.
    pub pane_label: String,
    /// The open thread pane.
    pub thread: Option<ThreadView>,
    /// The thread is all its window shows.
    pub thread_window: bool,
    /// The open conversation's tab.
    pub channel_tab: crate::ChannelTab,
    /// The header tabs of the open conversation ([`Command::ChangeTabs`]).
    pub tabs: crate::TabLayout,
    /// The invite the member check's question started.
    pub absent_invite: crate::AbsentInvite,
    /// The list of its "Files and links" tab while that shows.
    pub channel_files: Option<Arc<crate::ChannelFilesView>>,
    /// The open direct message's person is active or away (the header dot).
    pub selected_presence: Option<Presence>,
    /// The person of the open direct message.
    pub selected_peer: Option<String>,
    /// The open conversation shows a jumped window with newer messages on Slack:
    /// [`Command::LoadNewer`] at the end of the list.
    pub has_newer: bool,
    /// What [`crate::pill`] counts from over `messages`.
    pub pill: crate::PillList,
    /// The paging after the last of `messages`.
    pub newer: crate::PageState,
    /// The message to scroll to and flash: (channel, ts), until [`Command::HighlightSeen`].
    pub highlight: Option<(String, String)>,
    /// The reply to flash in the open thread.
    pub thread_highlight: Option<String>,
    /// Counts jumps: a new value means a new flash, also for the same message.
    pub highlight_seq: u64,
    /// Where the list scrolls to after a day jump ([`Command::JumpToDate`]); a new `seq` is a
    /// new scroll. Cleared when a conversation opens.
    pub day_scroll: Option<crate::window::DayScroll>,
    /// The unread messages of the open conversation: the app shows a bar while the first one
    /// is above what is on screen.
    pub unread_bar: Option<crate::unread_bar::UnreadBar>,
    /// A reconnect brought missed messages: once these rows are laid out, the app reports the
    /// ones on screen ([`Command::RowsShown`]). A new value asks again.
    pub rows_asked: Option<u64>,
    /// When the open conversation was created, in unix seconds, once its facts are read.
    pub channel_created: Option<i64>,
    /// The pinned list of the open channel once [`Command::LoadPins`] asked for it; the app
    /// shows it in its popover.
    pub pins: Option<crate::pins::PinsView>,
    /// The open channel's bookmarks in rank order, a folder with its own (D14).
    pub bookmarks: Arc<Vec<crate::bookmarks::BookmarkRow>>,
    /// What the composer lists draw from, for the open conversation. The same `Arc` until it
    /// changes.
    pub autocomplete: Arc<crate::autocomplete::AcData>,
    /// Scheduled messages in the selected conversation.
    pub scheduled_in_channel: usize,
    /// Lines only you see in the open conversation, oldest first: command replies and
    /// errors, and ephemeral messages from apps. Those with a `thread` belong to that
    /// thread's pane, the rest to the list. [`Command::DismissEphemeral`] removes one.
    pub ephemerals: Vec<crate::slash::EphemeralRow>,
    /// The open conversation's topic for the header; empty until its facts were read.
    pub channel_topic: String,
    /// The open conversation's kind, from the conversation itself (a closed DM opened from
    /// search has no sidebar row).
    pub selected_kind: Option<crate::ChannelKind>,
    /// The open conversation's people for the header: count, and first faces once known.
    pub header_people: crate::HeaderPeople,
    /// The open conversation's bell; `None` when none is open.
    pub bell: Option<crate::ChannelBell>,
    /// What the other person of the open DM is up to, above its message box.
    pub dm_notice: Option<crate::DmNotice>,
    /// Stands in for the composer of an open channel you are not in, or an archived one.
    pub composer_bar: Option<crate::ComposerBar>,
}
