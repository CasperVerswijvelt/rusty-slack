//! What the model holds for the open conversation.

use super::{Older, Thread, ac};
use crate::rows::{EntryRows, Messages};
use crate::window::Window;
use slack_store::MessageRecord;
use std::collections::HashMap;

/// Hands out numbers that are never given twice, so a late answer never matches what another
/// conversation, or a later opening of the same one, waits for.
#[derive(Default)]
pub(crate) struct Seqs(u64);

impl Seqs {
    pub fn next(&mut self) -> u64 {
        self.0 += 1;
        self.0
    }
}

/// The open conversation: its messages, its thread pane, and what was seen and read of it.
#[derive(Default)]
pub(crate) struct OpenConv {
    /// Numbers the openings of extra conversations; 0 for the main one.
    pub opening: u64,
    /// The thread that is all its window shows ([`crate::thread_window_key`]).
    pub only_thread: Option<String>,
    pub selected: Option<String>,
    /// Messages of the selected conversation, oldest first.
    pub messages: Messages,
    /// The selected conversation's read cursor as it was when it opened (D10).
    pub divider_cursor: Option<String>,
    /// The unread bar was seen or read, until the conversation opens again.
    pub bar_done: bool,
    /// What lies before the oldest of `messages` (D32).
    pub older: Older,
    /// What the pill over its messages counts from.
    pub counted: crate::latest_pill::Counted,
    /// The open thread pane.
    pub thread: Option<Thread>,
    /// The mark waiting out the viewing delay (D9): (channel, ts).
    pub pending_mark: Option<(String, String)>,
    /// The mark the opened conversation waits for, and its running timer.
    pub open_mark: Option<crate::on_view::OpenMark>,
    pub open_timer: u64,
    /// The conversation in the user's sight, as the app last reported.
    pub seen: Option<String>,
    /// The newest message the app last reported in view (`ViewedLatest`): (channel, ts).
    pub viewed: Option<(String, String)>,
    /// The open conversation as the link went down, until a catch-up page is in
    /// ([`super::Model::note_gap`]).
    pub gap: Option<crate::unread_bar::Gap>,
    /// `Model::next_fetch` as the conversation was opened: earlier requests are not for it.
    pub opened_fetch: u64,
    /// Missed messages a catch-up brought to a focused window, until the app says which rows
    /// are on screen.
    pub missed: Option<crate::unread_bar::Missed>,
    /// The open conversation's jump state: highlight, newer pages, a conversation the
    /// sidebar lacks.
    pub window: Window,
    /// The "Files and links" tab of the open conversation.
    pub channel_files: crate::channel_files::ChannelFiles,
    /// The pause of the open DM's other person.
    pub dm_pause: crate::dm_notice::DmPause,
    /// The last jump: a second jump to the same message starts its flash again.
    pub jump_seq: u64,
    /// The last thread open: a fetch that ends after a newer one leaves the highlight alone.
    pub thread_seq: u64,
    /// The newest history request by conversation, set on open, refresh and jump: a jump's
    /// answer is dropped when one was made since.
    pub history_gen: HashMap<String, u64>,
    /// The rows of the pinned list.
    pub pin_rows: EntryRows<(String, String)>,
    pub ac_cache: ac::AcCache,
    /// The invite the member check's question started here.
    pub invite: crate::AbsentInvite,
}

impl OpenConv {
    /// It is not the main window's: views, search, history and profiles are not its business.
    pub fn is_extra(&self) -> bool {
        self.opening != 0
    }

    pub fn shows(&self, channel: &str) -> bool {
        self.selected.as_deref() == Some(channel)
    }

    /// Messages older than its rows exist.
    pub fn has_older(&self) -> bool {
        !self.messages.is_empty() && (self.older.cached || self.older.on_server)
    }

    /// It shows the latest messages of `channel`, so a new one joins the rows.
    pub fn shows_latest(&self, channel: &str) -> bool {
        self.selected.as_deref() == Some(channel) && !self.window.newer
    }

    /// Its loaded rows and its thread's.
    pub fn loaded(&self) -> impl Iterator<Item = &MessageRecord> {
        let thread = self.thread.iter().flat_map(|t| t.messages.iter());
        self.messages.iter().chain(thread)
    }

    /// The lists [`OpenConv::loaded`] reads.
    pub fn lists_mut(&mut self) -> impl Iterator<Item = &mut Messages> {
        let thread = self.thread.as_mut().map(|t| &mut t.messages);
        std::iter::once(&mut self.messages).chain(thread)
    }

    /// Its rows when they are of `channel`, then its thread's when that is.
    pub fn rows_of(&self, channel: &str) -> impl Iterator<Item = &Messages> {
        let rows = (self.selected.as_deref() == Some(channel)).then_some(&self.messages);
        let thread = self.thread.as_ref().filter(|t| t.channel == channel);
        rows.into_iter().chain(thread.map(|t| &t.messages))
    }

    /// What [`OpenConv::rows_of`] gives.
    pub fn rows_of_mut(&mut self, channel: &str) -> impl Iterator<Item = &mut Messages> {
        let rows = (self.selected.as_deref() == Some(channel)).then_some(&mut self.messages);
        let thread = self.thread.as_mut().filter(|t| t.channel == channel);
        rows.into_iter().chain(thread.map(|t| &mut t.messages))
    }
}
