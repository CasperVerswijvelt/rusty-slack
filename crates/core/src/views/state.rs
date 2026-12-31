//! Views state in the model: loaded groups, threads, previews and the build cache key.

use super::threads::{Threads, ThreadsKey};
use super::{SideChoices, ViewData, ViewKind, ViewStatus};
use crate::rows::Messages;
use crate::view::{ChannelKind, ts_num};
use slack_api::{Presence, ThreadCounts};
use slack_store::MessageRecord;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

pub(crate) const UNREAD_GROUPS: usize = 25;
/// Most messages per Unreads group (D10).
pub(crate) const UNREAD_MESSAGES: usize = 20;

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
    /// What the chosen sections held when the groups were chosen.
    pub unreads_in: Option<HashSet<String>>,
    /// What a regroup at publish has still to fetch.
    pub unreads_load: Option<crate::sync::UnreadLoad>,
    pub threads: Threads,
    /// The last top-level message of DMs, by conversation (in memory only).
    pub previews: HashMap<String, MessageRecord>,
    /// The once-per-run preview fetch ran.
    pub previews_fetched: bool,
    /// Followed threads, as Slack last counted them. [`Views::threads_bold`] says what is unread.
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

/// What a built view depends on: another value builds it again.
#[derive(PartialEq)]
pub(super) struct BuildKey {
    /// The conversations are still on their way.
    pub(super) arriving: bool,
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
    /// Unreads only: the sidebar sections there are to choose.
    pub(super) sections: Vec<(String, String)>,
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
    /// Threads only: the replies being sent, and where one can be.
    pub(super) threads: ThreadsKey,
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

    /// Slack's counts are in. They do not say which threads are unread: with an unread item or a
    /// thread kept by name, it may be the only one. With none unread, the listed ones were read elsewhere.
    pub fn set_thread_counts(&mut self, counts: ThreadCounts) {
        let listed = self.threads.items.iter().any(|e| e.state.bold());
        let t = &mut self.threads;
        let others = counts.has_unreads && (t.others_unread || !listed && t.unlisted.is_empty());
        t.unplaced = others && (t.unplaced || !t.others_unread);
        t.others_unread = others;
        if !counts.has_unreads {
            t.unlisted.clear();
            t.items.iter_mut().for_each(|e| e.state.leave_out());
        }
        self.thread_counts = counts;
        self.touch();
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
