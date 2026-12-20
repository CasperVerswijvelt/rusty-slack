//! Views: pane views shown in place of a conversation (Unreads, Threads, Files) and side lists
//! shown in place of the channel sidebar (DMs, Activity, Later; D21). Their data ready to draw,
//! the state behind it, and the sidebar's top group. Fetching lives in `sync/views.rs`.

use crate::media::MediaKey;
use crate::model::{Model, Names};
use crate::notify::{plain, truncate};
use crate::rows::{Messages, RowKey};
use crate::view::{ChannelKind, MessageRow, RowContext, title, ts_num};
use crate::view_sidebar::{channel_row, sidebar};
use slack_api::{Presence, ThreadCounts};
use slack_store::{ConversationKind, MessageRecord};
use std::collections::HashMap;
use std::sync::Arc;

/// Which messages the Activity view lists (D8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ActivityFilter {
    All,
    Mentions,
    Threads,
    Reactions,
}

/// A place to show. `Home` is the channel sidebar and the selected conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ViewKind {
    Home,
    Dms,
    Activity(ActivityFilter),
    Later,
    Files,
    Unreads,
    Threads,
    /// Messages scheduled to send later (D23).
    Scheduled,
}

impl ViewKind {
    /// A list shown in place of the channel sidebar, beside the conversation (D21). The others
    /// but `Home` cover the message pane.
    pub fn is_side_list(self) -> bool {
        matches!(self, Self::Dms | Self::Activity(_) | Self::Later)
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
    Unreads(Vec<UnreadGroup>),
    Threads(ThreadList),
    Dms(Vec<DmRow>),
    Activity(crate::activity::ActivityList),
    /// Open saved items (D7): with a due time first, soonest first, then the newest saved.
    Later(Vec<crate::saved::SavedItem>),
    Files(Vec<crate::files::FileItem>),
    Scheduled(crate::scheduled::ScheduledView),
}

impl ViewData {
    pub fn scheduled(&self) -> Option<&crate::scheduled::ScheduledView> {
        match &self.body {
            ViewBody::Scheduled(s) => Some(s),
            _ => None,
        }
    }

    pub fn unreads(&self) -> &[UnreadGroup] {
        match &self.body {
            ViewBody::Unreads(g) => g,
            _ => &[],
        }
    }

    pub fn threads(&self) -> Option<&ThreadList> {
        match &self.body {
            ViewBody::Threads(t) => Some(t),
            _ => None,
        }
    }

    pub fn dms(&self) -> &[DmRow] {
        match &self.body {
            ViewBody::Dms(d) => d,
            _ => &[],
        }
    }

    pub fn activity(&self) -> Option<&crate::activity::ActivityList> {
        match &self.body {
            ViewBody::Activity(a) => Some(a),
            _ => None,
        }
    }

    pub fn later(&self) -> Option<&[crate::saved::SavedItem]> {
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
    pub root: Arc<MessageRow>,
    /// Up to the 2 newest replies, oldest first.
    pub replies: Vec<Arc<MessageRow>>,
    /// Unread replies; 0 when read.
    pub unread: u32,
}

/// One direct message or group DM of the DMs view, newest first.
#[derive(Debug, Clone, PartialEq)]
pub struct DmRow {
    pub id: String,
    pub name: String,
    pub kind: ChannelKind,
    pub avatar: Option<MediaKey>,
    /// A group DM's people, you included; 0 for a DM.
    pub member_count: u32,
    pub presence: Option<Presence>,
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

/// Most Unreads groups (D10).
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
    built: [Option<(BuildKey, Arc<ViewData>)>; 2],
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
}

pub(crate) struct Group {
    pub channel: String,
    pub title: String,
    pub kind: ChannelKind,
    pub mentions: u32,
    pub state: ViewStatus,
    pub msgs: Messages,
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
struct BuildKey {
    generation: u64,
    kind: ViewKind,
    names: (u64, u64),
    emoji: u64,
    self_id: Option<String>,
    tz: chrono_tz::Tz,
    /// The DMs view only: each DM's (id, unread, mentions, latest, presence).
    dms: Vec<DmKey>,
    /// Side lists only: the minute, for their time and due labels.
    minute: i64,
    /// Rows show the saved state.
    saved: u64,
    /// Unreads only: its groups still unread. Read state changes in many places (marks here
    /// and elsewhere, leave, mute), so it is read here rather than counted.
    unread: Vec<String>,
}

type DmKey = (String, bool, u32, Option<String>, Option<Presence>);

impl Views {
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

impl Model {
    /// The conversation shown: none while a pane view covers it, so nothing auto-marks or
    /// skips a notification for it. A side list leaves it shown (D21).
    pub fn shown_conversation(&self) -> Option<&str> {
        match self.views.shown {
            None => self.selected.as_deref(),
            Some(_) => None,
        }
    }

    /// Records an open of `target`, beside the side list shown (D21).
    pub(crate) fn record(&mut self, target: crate::nav::NavTarget) {
        let side = self.views.side;
        self.history.push_in(target, side);
    }

    /// A message arrived live: a DM's preview follows it.
    pub(crate) fn preview_arrived(&mut self, rec: &MessageRecord) {
        let dm = self
            .convs
            .iter()
            .any(|c| c.id == rec.channel && c.kind != ConversationKind::Channel);
        self.views.message_arrived(rec, dm);
    }

    /// Unread for the sidebar: unread and not muted, or mentioned.
    fn draws_unread(&self, c: &slack_store::ConversationRecord) -> bool {
        (c.unread && !self.is_muted(&c.id)) || c.mentions > 0
    }

    /// The sidebar's top group.
    pub(crate) fn top_items(&self) -> Vec<TopItem> {
        let unread = self.convs.iter().any(|c| self.draws_unread(c));
        let t = self.views.thread_counts;
        let mut items = vec![
            TopItem {
                kind: ViewKind::Unreads,
                title: "Unread messages".into(),
                bold: unread,
                count: 0,
                plain: 0,
            },
            TopItem {
                kind: ViewKind::Threads,
                title: "Threads".into(),
                bold: t.has_unreads,
                count: t.mention_count,
                plain: 0,
            },
            TopItem {
                kind: ViewKind::Later,
                title: "Later".into(),
                bold: false,
                count: 0,
                plain: 0,
            },
        ];
        // Scheduled messages: a row only while something is scheduled (D23), with its count.
        let scheduled = self.scheduled.items.len();
        if scheduled > 0 {
            items.push(TopItem {
                kind: ViewKind::Scheduled,
                title: "Scheduled".into(),
                bold: false,
                count: 0,
                plain: scheduled,
            });
        }
        items
    }

    /// The conversations for the Unreads view: mentions first, then sidebar order; at most
    /// [`UNREAD_GROUPS`].
    pub(crate) fn unread_groups(&self) -> Vec<Group> {
        let names = Names::new(
            &self.users,
            &self.convs,
            &self.emoji,
            self.self_id.as_deref(),
        );
        let selected = self.selected.as_deref();
        let order: Vec<String> = sidebar(&self.convs, &self.layout, selected, &self.hidden, &names)
            .into_iter()
            .flat_map(|s| s.rows)
            .map(|r| r.id)
            .collect();
        let at = |id: &str| order.iter().position(|o| o == id).unwrap_or(usize::MAX);
        let mut convs: Vec<_> = self.convs.iter().filter(|c| self.draws_unread(c)).collect();
        convs.sort_by_key(|c| (c.mentions == 0, at(&c.id)));
        convs
            .into_iter()
            .take(UNREAD_GROUPS)
            .map(|c| {
                let row = channel_row(c, &names);
                Group {
                    channel: c.id.clone(),
                    title: title(&row),
                    kind: row.kind,
                    mentions: c.mentions,
                    state: ViewStatus::Loading,
                    msgs: Messages::default(),
                }
            })
            .collect()
    }

    /// The shown pane view, built again only when its inputs changed.
    pub(crate) fn view_data(&mut self, tz: chrono_tz::Tz) -> Option<Arc<ViewData>> {
        self.cached_view(0, self.views.shown, tz)
    }

    /// The shown side list, built again only when its inputs changed.
    pub(crate) fn side_data(&mut self, tz: chrono_tz::Tz) -> Option<Arc<ViewData>> {
        self.cached_view(1, self.views.side, tz)
    }

    fn cached_view(
        &mut self,
        slot: usize,
        kind: Option<ViewKind>,
        tz: chrono_tz::Tz,
    ) -> Option<Arc<ViewData>> {
        let Some(kind) = kind else {
            self.views.built[slot] = None;
            return None;
        };
        let dms = if kind == ViewKind::Dms {
            self.dm_keys()
        } else {
            Vec::new()
        };
        let now = crate::saved::now_secs();
        let key = BuildKey {
            generation: self.views.generation,
            kind,
            names: (self.users.generation, self.channel_names.1),
            emoji: self.emoji_gen,
            self_id: self.self_id.clone(),
            tz,
            dms,
            minute: if kind.is_side_list() || kind == ViewKind::Scheduled {
                now / 60
            } else {
                0
            },
            saved: self.views.saved.generation,
            unread: if kind == ViewKind::Unreads {
                self.unread_group_ids()
            } else {
                Vec::new()
            },
        };
        if let Some((k, data)) = &self.views.built[slot]
            && *k == key
        {
            return Some(data.clone());
        }
        let data = Arc::new(self.build_view(kind, now, tz));
        self.views.built[slot] = Some((key, data.clone()));
        Some(data)
    }

    /// The DMs the view lists, newest first.
    fn dm_list(&self) -> Vec<&slack_store::ConversationRecord> {
        let mut dms: Vec<_> = self
            .convs
            .iter()
            .filter(|c| c.kind != ConversationKind::Channel && !self.hidden.contains(&c.id))
            .collect();
        dms.sort_by_key(|c| std::cmp::Reverse(c.latest_ts.as_deref().map(ts_num)));
        dms
    }

    fn dm_keys(&self) -> Vec<DmKey> {
        self.dm_list()
            .into_iter()
            .map(|c| {
                (
                    c.id.clone(),
                    self.draws_unread(c),
                    c.mentions,
                    c.latest_ts.clone(),
                    self.peer_presence(c),
                )
            })
            .collect()
    }

    fn peer_presence(&self, c: &slack_store::ConversationRecord) -> Option<Presence> {
        let peer = c
            .dm_peer
            .as_deref()
            .filter(|_| c.kind == ConversationKind::Im)?;
        self.presence.get(peer).copied()
    }

    fn build_view(&mut self, kind: ViewKind, now: i64, tz: chrono_tz::Tz) -> ViewData {
        let (state, body) = match kind {
            ViewKind::Unreads => (ViewStatus::Ready, ViewBody::Unreads(self.unread_rows(tz))),
            ViewKind::Threads => (
                self.views.threads.state.clone(),
                ViewBody::Threads(self.thread_rows(tz)),
            ),
            ViewKind::Dms => (ViewStatus::Ready, ViewBody::Dms(self.dm_rows(now, tz))),
            ViewKind::Activity(f) => (
                self.activity_state(f),
                ViewBody::Activity(self.activity_rows(f, now, tz)),
            ),
            ViewKind::Later => (
                self.views.saved.state.clone(),
                ViewBody::Later(self.later_rows(now, tz)),
            ),
            ViewKind::Files => (
                self.views.files.state.clone(),
                ViewBody::Files(self.file_rows(tz)),
            ),
            ViewKind::Scheduled => {
                let v = self.scheduled_view(now, tz);
                (v.status.clone(), ViewBody::Scheduled(v))
            }
            ViewKind::Home => (ViewStatus::Loading, ViewBody::None),
        };
        ViewData { kind, state, body }
    }

    /// The Unreads groups whose conversation is still unread, in order. One read since (mark
    /// read here or elsewhere, leave, mute) leaves; an undo brings it back.
    fn unread_group_ids(&self) -> Vec<String> {
        let unread: std::collections::HashSet<&str> = self
            .convs
            .iter()
            .filter(|c| self.draws_unread(c))
            .map(|c| c.id.as_str())
            .collect();
        self.views
            .unreads
            .iter()
            .filter(|g| unread.contains(g.channel.as_str()))
            .map(|g| g.channel.clone())
            .collect()
    }

    pub(crate) fn row_parts(&self, tz: chrono_tz::Tz) -> RowKey {
        RowKey {
            names: (self.users.generation, self.channel_names.1),
            emoji: self.emoji_gen,
            self_id: self.self_id.clone(),
            tz,
            saved: self.views.saved.generation,
            status: self.users.expired,
            pins: self.pins.generation,
        }
    }

    fn unread_rows(&mut self, tz: chrono_tz::Tz) -> Vec<UnreadGroup> {
        let key = self.row_parts(tz);
        let names = Names::new(
            &self.users,
            &self.convs,
            &self.emoji,
            self.self_id.as_deref(),
        );
        let ctx = RowContext {
            self_id: self.self_id.as_deref(),
            read_cursor: None,
            saved: Some(self.views.saved.open()),
        };
        let unread: std::collections::HashSet<String> =
            self.unread_group_ids().into_iter().collect();
        self.views
            .unreads
            .iter_mut()
            .filter(|g| unread.contains(&g.channel))
            .map(|g| UnreadGroup {
                channel: g.channel.clone(),
                title: g.title.clone(),
                kind: g.kind,
                avatar: self
                    .convs
                    .iter()
                    .find(|c| c.id == g.channel)
                    .and_then(|c| channel_row(c, &names).avatar),
                mentions: g.mentions,
                state: g.state.clone(),
                rows: g.msgs.rows(&[], &names, key.clone(), ctx),
            })
            .collect()
    }

    fn thread_rows(&mut self, tz: chrono_tz::Tz) -> ThreadList {
        let key = self.row_parts(tz);
        let names = Names::new(
            &self.users,
            &self.convs,
            &self.emoji,
            self.self_id.as_deref(),
        );
        let ctx = RowContext {
            self_id: self.self_id.as_deref(),
            read_cursor: None,
            saved: Some(self.views.saved.open()),
        };
        let convs = &self.convs;
        let t = &mut self.views.threads;
        let items = t
            .items
            .iter_mut()
            .filter_map(|e| {
                let mut rows = e.msgs.rows(&[], &names, key.clone(), ctx).into_iter();
                let root = rows.next()?;
                let row = convs
                    .iter()
                    .find(|c| c.id == e.channel)
                    .map(|c| channel_row(c, &names));
                let title = row.as_ref().map(title).unwrap_or_default();
                Some(ThreadItem {
                    channel: e.channel.clone(),
                    thread_ts: e.root_ts.clone(),
                    title,
                    kind: row.as_ref().map_or(ChannelKind::Channel, |r| r.kind),
                    avatar: row.and_then(|r| r.avatar),
                    root,
                    replies: rows.collect(),
                    unread: e.unread,
                })
            })
            .collect();
        ThreadList {
            items,
            has_more: t.has_more,
            loading_more: t.loading_more,
        }
    }

    fn dm_rows(&self, now: i64, tz: chrono_tz::Tz) -> Vec<DmRow> {
        let names = Names::new(
            &self.users,
            &self.convs,
            &self.emoji,
            self.self_id.as_deref(),
        );
        let me = self.self_id.as_deref();
        self.dm_list()
            .into_iter()
            .map(|c| {
                let row = channel_row(c, &names);
                let preview = self
                    .views
                    .previews
                    .get(&c.id)
                    .map_or_else(String::new, |m| {
                        let text = truncate(&plain(&m.text, &names));
                        match me.is_some() && m.user.as_deref() == me {
                            true => format!("You: {text}"),
                            false => text,
                        }
                    });
                DmRow {
                    id: c.id.clone(),
                    name: row.name,
                    kind: row.kind,
                    avatar: row.avatar,
                    member_count: row.member_count,
                    presence: self.peer_presence(c),
                    unread: c.unread && !self.is_muted(&c.id),
                    mentions: c.mentions,
                    preview,
                    time_label: c
                        .latest_ts
                        .as_deref()
                        .map_or_else(String::new, |ts| dm_time_label(ts, now, tz)),
                    latest_ts: c.latest_ts.clone(),
                }
            })
            .collect()
    }
}

/// The DMs view's time of a message at `ts`, seen at `now` (unix seconds) in `tz`.
pub(crate) fn dm_time_label(ts: &str, now: i64, tz: chrono_tz::Tz) -> String {
    use chrono::{Datelike, TimeZone};
    let at = |secs: i64| tz.timestamp_opt(secs, 0).single();
    let (Some(then), Some(today)) = (at(ts_num(ts).0), at(now)) else {
        return String::new();
    };
    match (today.date_naive() - then.date_naive()).num_days() {
        ..=0 => then.format("%H:%M").to_string(),
        1 => "Yesterday".to_string(),
        2..=6 => then.format("%A").to_string(),
        _ if then.year() == today.year() => then.format("%b %-d").to_string(),
        _ => then.format("%b %-d, %Y").to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dm_time_label_cases() {
        let tz = chrono_tz::Tz::UTC;
        // Saturday 19 Dec 2026, 12:00.
        let now = 1_797_681_600;
        let ago = |secs: i64| format!("{}.000100", now - secs);
        assert_eq!(dm_time_label(&ago(90 * 60), now, tz), "10:30");
        assert_eq!(dm_time_label(&ago(13 * 3600), now, tz), "Yesterday");
        assert_eq!(dm_time_label(&ago(3 * 86_400), now, tz), "Wednesday");
        assert_eq!(dm_time_label(&ago(20 * 86_400), now, tz), "Nov 29");
        assert_eq!(dm_time_label(&ago(400 * 86_400), now, tz), "Nov 14, 2025");
    }
}
