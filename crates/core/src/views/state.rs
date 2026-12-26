//! Views state in the model: loaded groups, threads, previews and the build cache key.

use super::{SideChoices, ViewData, ViewKind, ViewStatus};
use crate::rows::Messages;
use crate::view::{ChannelKind, ts_num};
use slack_api::{Presence, ThreadCounts};
use slack_store::MessageRecord;
use std::collections::HashMap;
use std::sync::Arc;

pub(crate) const UNREAD_GROUPS: usize = 25;
/// Most messages per Unreads group (D10).
pub(crate) const UNREAD_MESSAGES: usize = 20;
/// Replies an item of the Threads view shows.
const THREAD_REPLIES: usize = 2;

/// Views state in the model. Every change that alters what a view shows bumps `generation`.
#[derive(Default)]
pub(crate) struct Views {
    /// The shown pane view; `None` shows the selected conversation.
    pub shown: Option<ViewKind>,
    /// The shown side list; `None` shows the channel sidebar (D21).
    pub side: Option<ViewKind>,
    pub generation: u64,
    /// The last built pane view and side list.
    pub(super) built: [Option<(BuildKey, Arc<ViewData>)>; 2],
    pub unreads: Vec<Group>,
    /// Numbers Unreads loads: an answer for an older one is dropped.
    pub unreads_seq: u64,
    pub threads: Threads,
    /// The last top-level message of DMs, by conversation (in memory only).
    pub previews: HashMap<String, MessageRecord>,
    /// The once-per-run preview fetch ran.
    pub previews_fetched: bool,
    /// Followed threads, from counts and the Threads view.
    pub thread_counts: ThreadCounts,
    pub activity: crate::activity::Activity,
    pub saved: crate::saved::Saved,
    pub files: crate::files::Files,
    pub people: crate::people_view::PeopleState,
    pub sent: crate::sync::Sent,
    /// The "Drafts & sent" tab shown last: the sidebar row opens it.
    pub drafts_tab: Option<ViewKind>,
}

/// A conversation's read cursor and latest message: what a group's messages were fetched for.
pub(crate) type FetchedFor = (Option<String>, Option<String>);

pub(crate) struct Group {
    pub channel: String,
    pub kind: ChannelKind,
    pub mentions: u32,
    pub state: ViewStatus,
    pub msgs: Messages,
    /// More unread messages than the ones shown.
    pub more: bool,
    /// `None` until an answer.
    pub fetched: Option<FetchedFor>,
}

#[derive(Default)]
pub(crate) struct Threads {
    pub state: ViewStatus,
    pub items: Vec<ThreadEntry>,
    pub has_more: bool,
    pub loading_more: bool,
    /// The `latest_reply` of the last thread of Slack's last page: the next page's `current_ts`.
    pub cursor: Option<String>,
    /// Numbers first-page loads: a page for an older one is dropped.
    pub seq: u64,
}

pub(crate) struct ThreadEntry {
    pub channel: String,
    pub root_ts: String,
    /// The newest reply's ts.
    pub latest: String,
    pub unread: u32,
    /// The root, then up to [`THREAD_REPLIES`] replies, oldest first.
    pub msgs: Messages,
}

impl Threads {
    /// Adds a page, keeping one entry per thread, then sorts unread first, then newest.
    pub fn add(&mut self, page: Vec<ThreadEntry>) {
        for e in page {
            self.items
                .retain(|i| i.channel != e.channel || i.root_ts != e.root_ts);
            self.items.push(e);
        }
        self.items.sort_by(|a, b| {
            (b.unread > 0)
                .cmp(&(a.unread > 0))
                .then_with(|| ts_num(&b.latest).cmp(&ts_num(&a.latest)))
        });
    }
}

/// A thread entry from the root and its newest replies (any order).
pub(crate) fn thread_entry(
    channel: String,
    root: MessageRecord,
    mut replies: Vec<MessageRecord>,
    latest: Option<String>,
    unread: u32,
) -> ThreadEntry {
    replies.sort_by_key(|m| ts_num(&m.ts));
    let skip = replies.len().saturating_sub(THREAD_REPLIES);
    let latest = latest
        .or_else(|| replies.last().map(|m| m.ts.clone()))
        .unwrap_or_else(|| root.ts.clone());
    let root_ts = root.ts.clone();
    let msgs: Vec<MessageRecord> = std::iter::once(root)
        .chain(replies.into_iter().skip(skip))
        .collect();
    ThreadEntry {
        channel,
        root_ts,
        latest,
        unread,
        msgs: msgs.into(),
    }
}

/// What a built view depends on: another value builds it again.
#[derive(PartialEq)]
pub(super) struct BuildKey {
    pub(super) generation: u64,
    pub(super) kind: ViewKind,
    pub(super) names: (u64, u64),
    pub(super) emoji: u64,
    pub(super) groups: u64,
    pub(super) self_id: Option<String>,
    pub(super) tz: chrono_tz::Tz,
    /// The DMs view only: each DM's (id, unread, mentions, latest, presence).
    pub(super) dms: Vec<DmKey>,
    /// The DMs view with Unreads on only: the open conversation, which stays in sight.
    pub(super) open: Option<String>,
    /// The DMs and Activity lists' filters.
    pub(super) choices: SideChoices,
    /// The Drafts tab only: [`crate::model::Model::drafts_key`].
    pub(super) drafts: crate::drafts_view::DraftsKey,
    /// Side lists, Scheduled and "Drafts & sent": the minute, for their time and due labels.
    pub(super) minute: i64,
    /// Rows show the saved state.
    pub(super) saved: u64,
    /// Changes whenever a status ends, or the day its end is worded from.
    pub(super) status: (u64, i64),
    /// Changes whenever the way times are written does.
    pub(super) display: u64,
    /// People only: its rows show presence.
    pub(super) presence: u64,
    /// Unreads only: its groups still unread. Read state changes in many places (marks here
    /// and elsewhere, leave, mute), so it is read here rather than counted.
    pub(super) unread: Vec<String>,
    pub(super) unread_empty: Option<super::UnreadEmpty>,
}

pub(super) type DmKey = (String, bool, u32, Option<String>, Option<Presence>);

impl Views {
    /// The pane view as last built.
    pub(crate) fn built_view(&self) -> Option<&ViewData> {
        self.built[0].as_ref().map(|(_, data)| &**data)
    }

    /// Something a view shows changed.
    pub fn touch(&mut self) {
        self.generation += 1;
    }

    pub fn set_thread_counts(&mut self, counts: ThreadCounts) {
        if self.thread_counts != counts {
            self.thread_counts = counts;
            self.touch();
        }
    }

    /// Thread `thread_ts` of `channel` was marked read up to `last_read` (elsewhere too):
    /// its Threads item and the Threads row follow. Returns whether the view changed.
    pub fn thread_marked(
        &mut self,
        channel: &str,
        thread_ts: &str,
        last_read: Option<&str>,
    ) -> bool {
        let t = &mut self.threads;
        let Some(e) = t
            .items
            .iter_mut()
            .find(|e| e.channel == channel && e.root_ts == thread_ts)
        else {
            return false;
        };
        let read = last_read.is_none_or(|r| ts_num(r) >= ts_num(&e.latest));
        // How many replies are unread again is not known: at least one.
        let unread = if read { 0 } else { e.unread.max(1) };
        if e.unread == unread {
            return false;
        }
        e.unread = unread;
        let any = t.items.iter().any(|i| i.unread > 0);
        let counts = self.thread_counts;
        self.set_thread_counts(ThreadCounts {
            has_unreads: any,
            ..counts
        });
        self.touch();
        true
    }

    /// A top-level message `rec` arrived: it becomes its DM's preview when newer. `dm`: its
    /// conversation is a DM or group DM.
    pub fn message_arrived(&mut self, rec: &MessageRecord, dm: bool) {
        let top = rec.thread_ts.as_deref().is_none_or(|t| t == rec.ts);
        let newer = self
            .previews
            .get(&rec.channel)
            .is_none_or(|p| ts_num(&p.ts) < ts_num(&rec.ts));
        if dm && top && newer {
            self.previews.insert(rec.channel.clone(), rec.clone());
            self.touch();
        }
    }
}
