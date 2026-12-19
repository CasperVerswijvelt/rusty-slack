//! In-memory state behind the view, and name lookup from it.

use crate::custom_emoji::{CustomEmoji, CustomTarget};
use crate::drafts::composer_key;
use crate::media::{DownloadState, MediaKey};
use crate::mrkdwn::NameLookup;
use crate::rows::{Messages, RowKey};
use crate::search_state::SearchState;
use crate::sync::{Status, ViewState};
use crate::typing::{Typing, TypingEntry};
use crate::view::{ChannelRow, RowContext, SendState, ThreadView, broadcast_label, title, ts_num};
use crate::view_sidebar::{SidebarLayout, channel_row, hidden_when_collapsed, sidebar};
use crate::window::Window;
use slack_api::{ConversationCounts, Counts, Presence};
use slack_store::{ConversationKind, ConversationRecord, MessageRecord, UserRecord};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::Arc;
use tokio::time::Instant;

/// How many posted messages are remembered to recognise their late echo (D33).
const RECENT_POSTS: usize = 64;

#[derive(Default)]
pub(crate) struct Model {
    pub workspace_name: String,
    /// The team url as Slack gave it (`https://acme.slack.com/`); empty while unknown.
    pub workspace_url: String,
    pub status: Status,
    pub convs: Vec<ConversationRecord>,
    pub users: Users,
    /// Channel names as the rows last saw them, and a count bumped when they change.
    pub channel_names: (Vec<(String, String)>, u64),
    pub selected: Option<String>,
    /// Messages of the selected conversation, oldest first.
    pub messages: Messages,
    /// The signed-in user (D28).
    pub self_id: Option<String>,
    /// The selected conversation's read cursor as it was when it opened (D10).
    pub divider_cursor: Option<String>,
    /// What lies before the oldest of `messages` (D32).
    pub older: Older,
    /// The open thread pane.
    pub thread: Option<Thread>,
    /// Messages not sent yet, of every conversation (D7, D29), oldest first.
    pub local: Vec<Local>,
    pub next_local: u64,
    /// The mark waiting out the viewing delay (D9): (channel, ts).
    pub pending_mark: Option<(String, String)>,
    /// The team the cache belongs to, from `auth.test`: the gateway's team.
    pub team_id: Option<String>,
    /// The team this core was started for, known before the cache or Slack.
    pub home_team: Option<String>,
    /// The team icon URL from userBoot.
    pub workspace_icon: Option<String>,
    /// The newest message the app last reported in view (`ViewedLatest`): (channel, ts).
    pub viewed: Option<(String, String)>,
    /// The gateway is connected.
    pub connected: bool,
    /// Bumped at each connection change; a pending banner timer checks it.
    pub link_gen: u64,
    /// Disconnected for 3 s (D21).
    pub connecting_banner: bool,
    /// Refetches in flight, with the messages that arrived meanwhile (D29).
    pub fetches: Vec<Fetch>,
    pub next_fetch: u64,
    /// Messages Slack confirmed posting, newest last: (channel, ts). A later echo of one of
    /// them changes nothing (D33).
    pub recent_posts: VecDeque<(String, String)>,
    /// When a message last asked for a sync for a conversation the sidebar lacks, by id.
    pub unknown_synced: HashMap<String, Instant>,
    /// Downloads by file id.
    pub downloads: HashMap<String, DownloadState>,
    /// The team's custom emoji, and a count bumped when the list changes.
    pub emoji: Arc<CustomEmoji>,
    pub emoji_gen: u64,
    /// Composer drafts by [`crate::composer_key`], as last edited (written later, `drafts.rs`).
    /// Shared with the views until the next edit (copy on write).
    pub drafts: Arc<HashMap<String, String>>,
    /// Opened conversations, most recent first.
    pub recents: Vec<String>,
    /// The window lost focus (the app says so with `Command::WindowFocus`).
    pub unfocused: bool,
    /// When the demo's live events last notified.
    pub demo_notified: Option<Instant>,
    /// The (channel, ts) of the latest notified messages: a message delivered again (after a
    /// reconnect) does not notify twice.
    pub notified: VecDeque<(String, String)>,
    /// Known presence by user id, from `presence_change` events.
    pub presence: HashMap<String, Presence>,
    /// The ids this connection's last `presence_sub` named; `None` until one is sent.
    pub presence_sub: Option<Vec<String>>,
    /// Who is typing where, oldest first.
    pub typing: Vec<Typing>,
    /// When our last `typing` frame went out, by (channel, thread).
    pub typing_sent: HashMap<(String, Option<String>), Instant>,
    /// Muted conversations (#14) by the pref that lists them (`muted_channels`,
    /// `all_notifications_prefs`; [`CACHED_MUTE`] before the first sync). Muted when any
    /// lists it: never notifies, not bold for plain unreads.
    pub muted: BTreeMap<String, HashSet<String>>,
    /// Counts mute `pref_change`s: a sync that started before one keeps the newer lists.
    pub mute_gen: u64,
    /// DMs and group DMs closed with `im_close` or `mpim_close`, hidden from the sidebar
    /// until a sync lists them open, `im_open`, or a new message.
    pub hidden: HashSet<String>,
    /// Counts `im_close` and `mpim_close`: a sync that started before one does not unhide.
    pub hidden_gen: u64,
    /// Sections, sort and collapse: what arranges the sidebar.
    pub layout: SidebarLayout,
    /// Counts sort changes (ours and `pref_change`): a sync that started before one keeps it.
    pub sort_gen: u64,
    /// The shown toast (P1).
    pub toast: crate::sync::ToastState,
    /// The open search.
    pub search: Option<SearchState>,
    /// Numbers search requests: only the newest one's answer is shown.
    pub search_seq: u64,
    /// Numbers jumps: a second jump to the same message starts its flash again.
    pub jump_seq: u64,
    /// Numbers thread opens: a fetch that ends after a newer open leaves the highlight alone.
    pub thread_seq: u64,
    /// History requests by conversation, bumped on open, refresh and jump: an answer to an
    /// earlier one is dropped (#5).
    pub history_gen: HashMap<String, u64>,
    /// The open conversation's jump state: highlight, newer pages, a conversation the
    /// sidebar lacks.
    pub window: Window,
    /// Mark unread holds and the undoable mark all read.
    pub reads: crate::read_state::ReadMarks,
    /// Back and forward (D15).
    pub history: crate::nav::History,
    /// The shown view and what the views hold.
    pub views: crate::views::Views,
    /// Channel browser, create modal and people picker state.
    pub channels: crate::channels::Channels,
}

/// The [`Model::muted`] key of the list the cache gives before the first sync.
pub(crate) const CACHED_MUTE: &str = "cache";

/// A latest-page (`thread`: `None`) or thread refetch in flight. Messages that arrive while it
/// runs are kept, whatever the fetched page holds.
pub(crate) struct Fetch {
    id: u64,
    channel: String,
    thread: Option<String>,
    arrived: Vec<MessageRecord>,
}

impl Fetch {
    /// Whether `rec` belongs to what this fetch replaces.
    fn covers(&self, rec: &MessageRecord) -> bool {
        if rec.channel != self.channel {
            return false;
        }
        let root = rec.thread_ts.as_deref().filter(|t| *t != rec.ts);
        match &self.thread {
            None => root.is_none() || rec.subtype.as_deref() == Some("thread_broadcast"),
            Some(t) => root == Some(t.as_str()),
        }
    }
}

/// A message being sent, or one that failed: the user's only copy of its text.
pub(crate) struct Local {
    pub id: u64,
    /// `ts`: when it was written; `text`: as it will be sent; `user`: the signed-in user.
    pub rec: MessageRecord,
    pub broadcast: bool,
    pub failed: bool,
    /// Its composer's draft generation at Send: a post, also a retry, deletes the draft only
    /// when the composer had no edit since.
    pub draft: u64,
    /// The ts of the gateway echo that arrived before Slack answered (D33): the real row is
    /// shown, so this one is hidden.
    pub echo: Option<String>,
    /// Whether `echo` matched by text. A fallback match may be another client's message, so
    /// a failed send then stays as a failed row instead of being dropped.
    pub echo_by_text: bool,
}

/// A conversation's read state, to put back when a mark fails.
pub(crate) type ReadState = (bool, u32, Option<String>);

/// An open thread: the parent, then its replies, oldest first.
pub(crate) struct Thread {
    pub channel: String,
    pub root_ts: String,
    pub messages: Messages,
}

impl Thread {
    pub fn is(&self, channel: &str, root_ts: &str) -> bool {
        self.channel == channel && self.root_ts == root_ts
    }
}

/// The newest message of `me` among `msgs` (oldest first).
fn last_own(msgs: &[MessageRecord], me: Option<&str>) -> Option<String> {
    let me = me?;
    msgs.iter()
        .rev()
        .find(|m| m.user.as_deref() == Some(me))
        .map(|m| m.ts.clone())
}

/// Older history of the selected conversation, before the oldest shown message.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Older {
    /// The cache holds older top-level messages.
    pub cached: bool,
    /// Slack may hold older messages: no answer said otherwise since the conversation opened.
    pub on_server: bool,
    /// An older page is being fetched.
    pub loading: bool,
}

impl Older {
    /// Just opened: nothing known from Slack yet.
    pub fn opened(cached: bool) -> Self {
        Older {
            cached,
            on_server: true,
            loading: false,
        }
    }
}

impl Model {
    pub fn is_muted(&self, id: &str) -> bool {
        self.muted.values().any(|ids| ids.contains(id))
    }

    /// Every muted id, sorted.
    pub fn muted_ids(&self) -> Vec<String> {
        let all: BTreeSet<&String> = self.muted.values().flatten().collect();
        all.into_iter().cloned().collect()
    }

    /// The team this core runs for: [`Model::home_team`], else the cached one; empty while
    /// unknown.
    pub fn team_key(&self) -> String {
        self.home_team
            .clone()
            .or_else(|| self.team_id.clone())
            .unwrap_or_default()
    }

    /// The view. Builds only the message rows that changed since the last call.
    pub fn view(&mut self, tz: chrono_tz::Tz) -> ViewState {
        self.track_channel_names();
        let view = self.view_data(tz);
        let side = self.side_data(tz);
        let top_items = self.top_items();
        let names = Names::new(
            &self.users,
            &self.convs,
            &self.emoji,
            self.self_id.as_deref(),
        );
        let key = || RowKey {
            names: (self.users.generation, self.channel_names.1),
            emoji: self.emoji_gen,
            self_id: self.self_id.clone(),
            tz,
            saved: self.views.saved.generation,
        };
        // A hidden conversation stays while open, until another opens.
        let selected = self.selected.as_deref();
        let mut sections = sidebar(&self.convs, &self.layout, selected, &self.hidden, &names);
        let peers: HashMap<&str, &str> = self
            .convs
            .iter()
            .filter(|c| c.kind == ConversationKind::Im)
            .filter_map(|c| Some((c.id.as_str(), c.dm_peer.as_deref()?)))
            .collect();
        for s in &mut sections {
            for r in &mut s.rows {
                r.has_draft = self.drafts.contains_key(&composer_key(&r.id, None));
                r.muted = self.is_muted(&r.id);
                // Muted: only mentions draw attention.
                r.unread &= !r.muted;
                r.collapsed_hidden = s.collapsed && hidden_when_collapsed(r, selected);
                r.presence = peers
                    .get(r.id.as_str())
                    .and_then(|p| self.presence.get(*p))
                    .copied();
            }
        }
        // The open conversation when the sidebar lacks it.
        let visiting = self
            .window
            .visiting
            .as_ref()
            .map(|v| channel_row(v, &names));
        let row = |id: &str| -> Option<&ChannelRow> {
            sections
                .iter()
                .flat_map(|s| &s.rows)
                .chain(&visiting)
                .find(|r| r.id == id)
        };
        let channel_title = self
            .selected
            .as_deref()
            .and_then(row)
            .map(title)
            .unwrap_or_default();
        let ctx = RowContext {
            self_id: self.self_id.as_deref(),
            read_cursor: self.divider_cursor.as_deref(),
            saved: Some(self.views.saved.open()),
        };
        let last_own_ts = last_own(&self.messages, ctx.self_id);
        let channel_local = self
            .selected
            .as_deref()
            .map(|id| local_rows(&self.local, id, None))
            .unwrap_or_default();
        let messages = self.messages.rows(&channel_local, &names, key(), ctx);
        let thread_key = key();
        let thread = self.thread.as_mut().map(|t| {
            let conv = row(&t.channel);
            let local = local_rows(&self.local, &t.channel, Some(&t.root_ts));
            let label = conv.map(broadcast_label).unwrap_or_default();
            ThreadView {
                channel: t.channel.clone(),
                root_ts: t.root_ts.clone(),
                title: conv.map(title).unwrap_or_default(),
                // No "New" divider in a thread.
                rows: t.messages.rows(
                    &local,
                    &names,
                    thread_key,
                    RowContext {
                        read_cursor: None,
                        ..ctx
                    },
                ),
                broadcast_label: label.0,
                broadcast_target: label.1,
                last_own_ts: last_own(&t.messages, ctx.self_id),
            }
        });
        let typing = self
            .typing
            .iter()
            .map(|t| TypingEntry {
                channel: t.channel.clone(),
                thread_ts: t.thread_ts.clone(),
                user: t.user.clone(),
                name: names.user(&t.user).unwrap_or_else(|| "Someone".into()),
            })
            .collect();
        let search_key = (
            self.users.generation,
            self.channel_names.1,
            self.emoji_gen,
            self.self_id.clone(),
        );
        let search = self
            .search
            .as_mut()
            .map(|s| s.view(&names, &self.convs, search_key, tz));
        let me = self.self_id.as_deref();
        let joined: HashSet<&str> = self
            .convs
            .iter()
            .filter(|c| c.kind == ConversationKind::Channel)
            .map(|c| c.id.as_str())
            .collect();
        let browser = self.channels.browser_view(&joined);
        let people = self
            .channels
            .people
            .iter()
            .map(|u| crate::channels::PersonRow {
                id: u.id.clone(),
                name: crate::channels::person_name(u).to_string(),
                real_name: u.real_name.clone(),
                avatar: u.avatar_url.clone().map(MediaKey),
                presence: self.presence.get(&u.id).copied(),
            })
            .collect();
        let composer_placeholder = if channel_title.is_empty() {
            String::new()
        } else {
            format!("Message {channel_title}")
        };
        ViewState {
            status: self.status.clone(),
            team_id: self.team_key(),
            workspace_name: self.workspace_name.clone(),
            workspace_url: crate::workspaces::url_host(&self.workspace_url),
            workspace_icon: self.workspace_icon.clone().map(MediaKey),
            sections,
            sections_editable: self.layout.sections.is_some(),
            sort: self.layout.sort,
            selected: self.selected.clone(),
            channel_title,
            messages,
            has_older: self.has_older(),
            last_own_ts,
            composer_placeholder,
            thread,
            connecting_banner: self.connecting_banner,
            downloads: self.downloads.clone(),
            // Set when published (it depends on the media options, not the model).
            can_download: false,
            custom_emoji: self.emoji.clone(),
            drafts: self.drafts.clone(),
            recents: self.recents.clone(),
            self_presence: me.and_then(|me| self.presence.get(me)).copied(),
            self_avatar: me
                .and_then(|me| self.users.get(me)?.avatar_url.clone())
                .map(MediaKey),
            selected_presence: self
                .selected
                .as_deref()
                .and_then(|id| self.presence.get(*peers.get(id)?))
                .copied(),
            typing,
            search,
            has_newer: self.window.newer,
            highlight: self.window.highlight.clone(),
            thread_highlight: self.window.thread_highlight.clone(),
            highlight_seq: self.jump_seq,
            toast: self.toast.current.clone(),
            can_back: self.history.can_back(),
            can_forward: self.history.can_forward(),
            view,
            side,
            top_items,
            activity_unread: self.views.activity.unread(),
            browser,
            create_channel: self.channels.create.clone(),
            people,
        }
    }

    /// Shows `text` as the draft of composer `key`; blank text removes it. Returns whether
    /// the key gained or lost its draft.
    pub fn set_draft(&mut self, key: &str, text: &str) -> bool {
        if text.trim().is_empty() {
            self.drafts.contains_key(key) && Arc::make_mut(&mut self.drafts).remove(key).is_some()
        } else {
            Arc::make_mut(&mut self.drafts)
                .insert(key.to_string(), text.to_string())
                .is_none()
        }
    }

    /// Replaces the custom emoji; rows rebuild only when the list differs.
    pub fn set_emoji(&mut self, emoji: CustomEmoji) {
        if *self.emoji != emoji {
            self.emoji = Arc::new(emoji);
            self.emoji_gen += 1;
        }
    }

    /// Bumps the channel names count when a name the rows may show changed.
    fn track_channel_names(&mut self) {
        let now = self
            .convs
            .iter()
            .filter(|c| !c.name.is_empty())
            .map(|c| (c.id.as_str(), c.name.as_str()));
        let known = self
            .channel_names
            .0
            .iter()
            .map(|(i, n)| (i.as_str(), n.as_str()));
        if !now.clone().eq(known) {
            self.channel_names.0 = now.map(|(i, n)| (i.into(), n.into())).collect();
            self.channel_names.1 += 1;
        }
    }

    /// Adds a pending message; returns its local id.
    pub fn add_local(
        &mut self,
        channel: String,
        thread_ts: Option<String>,
        text: String,
        broadcast: bool,
        ts: String,
        draft: u64,
    ) -> u64 {
        self.next_local += 1;
        let id = self.next_local;
        self.local.push(Local {
            id,
            rec: MessageRecord {
                channel,
                ts,
                user: self.self_id.clone(),
                text,
                edited: false,
                reply_count: 0,
                subtype: None,
                author_name: None,
                thread_ts,
                latest_reply: None,
                reactions: Vec::new(),
                files: Vec::new(),
            },
            broadcast,
            failed: false,
            draft,
            echo: None,
            echo_by_text: false,
        });
        id
    }

    pub fn local_mut(&mut self, id: u64) -> Option<&mut Local> {
        self.local.iter_mut().find(|l| l.id == id)
    }

    /// Replaces local message `id` with `rec`, the message Slack posted. Shown once even when
    /// it is already there (D33). Another row that took its echo shows again. Returns the
    /// thread parent whose reply count went up.
    pub fn posted(&mut self, id: u64, rec: MessageRecord) -> Option<MessageRecord> {
        self.local.retain(|l| l.id != id);
        for l in &mut self.local {
            if l.rec.channel == rec.channel && l.echo.as_deref() == Some(rec.ts.as_str()) {
                l.echo = None;
                l.echo_by_text = false;
            }
        }
        if self.recent_posts.len() == RECENT_POSTS {
            self.recent_posts.pop_front();
        }
        self.recent_posts
            .push_back((rec.channel.clone(), rec.ts.clone()));
        self.arrived(&rec);
        let channel = rec.channel.clone();
        let root = rec.thread_ts.clone().filter(|t| *t != rec.ts);
        let in_channel = root.is_none() || rec.subtype.as_deref() == Some("thread_broadcast");
        if in_channel && self.shows_latest(&channel) {
            insert_sorted(&mut self.messages, rec.clone());
        }
        let root = root?;
        if let Some(t) = self.thread.as_mut().filter(|t| t.is(&channel, &root)) {
            insert_sorted(&mut t.messages, rec.clone());
        }
        self.reply_added(&channel, &root, &rec.ts)
    }

    /// Counts reply `ts` on the loaded copies of parent `root`, once: only a reply newer than
    /// the parent's latest raises its count. Returns the updated parent.
    pub fn reply_added(&mut self, channel: &str, root: &str, ts: &str) -> Option<MessageRecord> {
        let mut parent = None;
        self.update(channel, root, |p| {
            if p.latest_reply
                .as_deref()
                .is_some_and(|l| ts_num(l) >= ts_num(ts))
            {
                return;
            }
            p.reply_count += 1;
            p.thread_ts = Some(root.to_string());
            p.latest_reply = Some(ts.to_string());
            parent = Some(p.clone());
        });
        parent
    }

    /// Hides the pending message the own message `rec` echoes (D33): in its conversation and
    /// thread, the oldest unsent one with the same text (links compared by what they show,
    /// as Slack auto-links), else the oldest unsent one without an echo. A text match also
    /// takes a row hidden by a fallback echo; that earlier message then shows as sent. Else a
    /// failed row with the same text is dropped: Slack took it, the answer was lost. The
    /// echo of a message already posted changes nothing.
    pub fn echoed(&mut self, rec: &MessageRecord) {
        if self
            .recent_posts
            .iter()
            .any(|(c, ts)| *c == rec.channel && *ts == rec.ts)
        {
            return;
        }
        let thread = rec.thread_ts.as_deref().filter(|t| *t != rec.ts);
        let here = |l: &Local| l.rec.channel == rec.channel && l.rec.thread_ts.as_deref() == thread;
        let unsent = |l: &Local| !l.failed && here(l);
        let shown = unlinked(&rec.text);
        let by_text = self
            .local
            .iter()
            .position(|l| unsent(l) && !l.echo_by_text && unlinked(&l.rec.text) == shown);
        let failed = self
            .local
            .iter()
            .position(|l| l.failed && here(l) && unlinked(&l.rec.text) == shown);
        if let (None, Some(i)) = (by_text, failed) {
            self.local.remove(i);
            return;
        }
        let at = by_text.or_else(|| {
            self.local
                .iter()
                .position(|l| unsent(l) && l.echo.is_none())
        });
        if let Some(i) = at {
            self.local[i].echo = Some(rec.ts.clone());
            self.local[i].echo_by_text = by_text.is_some();
        }
    }

    /// Starts a refetch of `channel`'s latest page (`thread`: `None`) or of a thread; returns
    /// its id for [`Model::arrivals`] and [`Model::end_fetch`].
    pub fn begin_fetch(&mut self, channel: &str, thread: Option<&str>) -> u64 {
        self.next_fetch += 1;
        self.fetches.push(Fetch {
            id: self.next_fetch,
            channel: channel.to_string(),
            thread: thread.map(str::to_string),
            arrived: Vec::new(),
        });
        self.next_fetch
    }

    /// A message that arrived live (an event or your own post): refetches in flight keep it.
    pub fn arrived(&mut self, rec: &MessageRecord) {
        for f in self.fetches.iter_mut().filter(|f| f.covers(rec)) {
            f.arrived.retain(|r| r.ts != rec.ts);
            f.arrived.push(rec.clone());
        }
    }

    /// The messages that arrived since refetch `id` began, not in `page`.
    pub fn arrivals(&self, id: u64, page: &[MessageRecord]) -> Vec<MessageRecord> {
        self.fetches
            .iter()
            .filter(|f| f.id == id)
            .flat_map(|f| &f.arrived)
            .filter(|r| page.iter().all(|p| p.ts != r.ts))
            .cloned()
            .collect()
    }

    pub fn end_fetch(&mut self, id: u64) {
        self.fetches.retain(|f| f.id != id);
    }

    /// The open list of `channel` left its newest message: not at the latest until the next
    /// `ViewedLatest`, and a mark waiting out the viewing delay is dropped (D9).
    pub fn scrolled_away(&mut self, channel: &str) {
        if self.viewed.as_ref().is_some_and(|v| v.0 == channel) {
            self.viewed = None;
        }
        if self.pending_mark.as_ref().is_some_and(|p| p.0 == channel) {
            self.pending_mark = None;
        }
    }

    /// `channel` is open and the app last reported its newest message in view (D9).
    pub fn at_latest(&self, channel: &str) -> bool {
        // Marked unread: what arrives stays unread too.
        !self.auto_read_held(channel)
            && self.shown_conversation() == Some(channel)
            && self.viewed.as_ref().is_some_and(|(c, ts)| {
                c == channel && self.messages.last().is_some_and(|m| m.ts == *ts)
            })
    }

    /// Counts a new message of `channel` (top-level or broadcast) in the sidebar (D8): the
    /// latest ts moves; a message of someone else after the cursor marks unread, unless the
    /// user is at the latest of the open conversation, and raises mentions in a DM, a group DM
    /// or for a mention of the user or everyone. Returns the conversation when it changed.
    pub fn count_message(
        &mut self,
        rec: &MessageRecord,
        at_latest: bool,
    ) -> Option<ConversationRecord> {
        let me = self.self_id.clone();
        let own = me.is_some() && rec.user == me;
        let c = self.convs.iter_mut().find(|c| c.id == rec.channel)?;
        let before = c.clone();
        let key = ts_num(&rec.ts);
        if c.latest_ts.as_deref().is_none_or(|l| ts_num(l) < key) {
            c.latest_ts = Some(rec.ts.clone());
        }
        let unseen = c.last_read.as_deref().is_none_or(|r| ts_num(r) < key);
        if !own && !at_latest && unseen {
            c.unread = true;
            let dm = matches!(c.kind, ConversationKind::Im | ConversationKind::Mpim);
            if dm || me.as_deref().is_some_and(|me| mentions(&rec.text, me)) {
                c.mentions += 1;
            }
        }
        (*c != before).then(|| c.clone())
    }

    /// Another client moved the read cursor of `channel` to `ts` (`*_marked`). Without counts,
    /// it is unread while its latest message is newer. An older cursor counts only as a "Mark
    /// unread" (unread count above 0); else it is a late echo. Returns the conversation.
    pub fn marked(
        &mut self,
        channel: &str,
        ts: &str,
        unread_count: Option<u32>,
        mention_count: Option<u32>,
    ) -> Option<ConversationRecord> {
        if self
            .pending_mark
            .as_ref()
            .is_some_and(|(c, p)| c == channel && ts_num(p) <= ts_num(ts))
        {
            self.pending_mark = None;
        }
        // Our own mark: the model already shows it, whatever counts it carries.
        if self.own_echo(channel, ts) {
            return None;
        }
        let c = self.convs.iter_mut().find(|c| c.id == channel)?;
        let older = c
            .last_read
            .as_deref()
            .is_some_and(|r| ts_num(r) > ts_num(ts));
        if older && unread_count.is_none_or(|n| n == 0) {
            return None;
        }
        c.last_read = Some(ts.to_string());
        self.reads.acked.insert(channel.to_string(), ts.to_string());
        c.unread = match unread_count {
            Some(n) => n > 0,
            None => c
                .latest_ts
                .as_deref()
                .is_some_and(|l| ts_num(l) > ts_num(ts)),
        };
        c.mentions = match mention_count {
            Some(n) => n,
            None if c.unread => c.mentions,
            None => 0,
        };
        Some(c.clone())
    }

    /// `client.counts` after a (re)connect overrides the read state of every conversation it
    /// lists (D8). Returns the conversations that changed.
    pub fn apply_counts(&mut self, counts: &Counts) -> Vec<ConversationRecord> {
        let by_id: HashMap<&str, &ConversationCounts> =
            counts.all().map(|c| (c.id.as_str(), c)).collect();
        self.views.set_thread_counts(counts.threads);
        let mut changed = Vec::new();
        for c in &mut self.convs {
            let Some(n) = by_id.get(c.id.as_str()) else {
                continue;
            };
            let before = c.clone();
            c.unread = n.has_unreads;
            c.mentions = n.mention_count;
            if n.latest.is_some() {
                c.latest_ts = n.latest.clone();
            }
            if let Some(ts) = &n.last_read {
                c.last_read = Some(ts.clone());
                self.reads.acked.insert(c.id.clone(), ts.clone());
            }
            if *c != before {
                changed.push(c.clone());
            }
        }
        changed
    }

    /// Adds a conversation the user joined; an existing one is replaced.
    pub fn joined(&mut self, conv: ConversationRecord) {
        match self.convs.iter_mut().find(|c| c.id == conv.id) {
            Some(c) => *c = conv,
            None => self.convs.push(conv),
        }
    }

    /// Removes a conversation the user left; when open, nothing is selected any more.
    /// Returns whether it was there.
    pub fn left(&mut self, channel: &str) -> bool {
        let before = self.convs.len();
        self.convs.retain(|c| c.id != channel);
        if self.selected.as_deref() == Some(channel) {
            self.selected = None;
            self.messages.clear();
            self.divider_cursor = None;
            self.older = Older::default();
            self.window = Window::default();
        }
        if self.thread.as_ref().is_some_and(|t| t.channel == channel) {
            self.thread = None;
        }
        if self.pending_mark.as_ref().is_some_and(|p| p.0 == channel) {
            self.pending_mark = None;
        }
        self.convs.len() != before
    }

    /// Runs `f` on every loaded copy of message `ts` (channel rows and the open thread).
    /// Returns whether one was found.
    pub fn update(
        &mut self,
        channel: &str,
        ts: &str,
        mut f: impl FnMut(&mut MessageRecord),
    ) -> bool {
        // Copies kept for refetches first, so a value `f` captures ends with a loaded copy.
        for r in self
            .fetches
            .iter_mut()
            .flat_map(|f| &mut f.arrived)
            .filter(|r| r.channel == channel && r.ts == ts)
        {
            f(r);
        }
        let mut found = false;
        if self.selected.as_deref() == Some(channel) {
            found |= self.messages.update(ts, &mut f);
        }
        if let Some(t) = self.thread.as_mut().filter(|t| t.channel == channel) {
            found |= t.messages.update(ts, &mut f);
        }
        found
    }

    /// A loaded copy of message `ts`.
    pub fn find(&self, channel: &str, ts: &str) -> Option<&MessageRecord> {
        let channel_rows = (self.selected.as_deref() == Some(channel)).then_some(&self.messages);
        let thread_rows = self
            .thread
            .as_ref()
            .filter(|t| t.channel == channel)
            .map(|t| &t.messages);
        channel_rows
            .into_iter()
            .chain(thread_rows)
            .flat_map(|rows| rows.iter())
            .find(|m| m.ts == ts)
    }

    /// Removes every loaded copy of message `ts`; returns it and whether it was in the
    /// channel rows and in the thread, to put back with [`Model::restore`].
    pub fn remove(&mut self, channel: &str, ts: &str) -> Option<(MessageRecord, bool, bool)> {
        for f in &mut self.fetches {
            f.arrived.retain(|r| r.channel != channel || r.ts != ts);
        }
        let mut found = None;
        let take = |rows: &mut Messages| {
            let at = rows.iter().position(|m| m.ts == ts)?;
            Some(rows.remove(at))
        };
        let mut in_channel = false;
        if self.selected.as_deref() == Some(channel)
            && let Some(m) = take(&mut self.messages)
        {
            in_channel = true;
            found = Some(m);
        }
        let mut in_thread = false;
        if let Some(t) = self.thread.as_mut().filter(|t| t.channel == channel)
            && let Some(m) = take(&mut t.messages)
        {
            in_thread = true;
            found = Some(m);
        }
        found.map(|m| (m, in_channel, in_thread))
    }

    /// Puts back a message [`Model::remove`] took, where it still fits.
    pub fn restore(&mut self, rec: MessageRecord, in_channel: bool, in_thread: bool) {
        let channel = rec.channel.clone();
        if in_channel && self.selected.as_deref() == Some(channel.as_str()) {
            insert_sorted(&mut self.messages, rec.clone());
        }
        if in_thread
            && let Some(t) = self.thread.as_mut().filter(|t| t.channel == channel)
            && (t.root_ts == rec.ts || rec.thread_ts.as_deref() == Some(t.root_ts.as_str()))
        {
            insert_sorted(&mut t.messages, rec);
        }
    }

    /// The newest message of `channel` as far as known: the last loaded one when it is open,
    /// else the latest ts from counts.
    pub fn latest(&self, channel: &str) -> Option<String> {
        if self.selected.as_deref() == Some(channel) {
            if let Some(m) = self.messages.last() {
                return Some(m.ts.clone());
            }
            // A jumped window still loading: nothing is shown to be read.
            if self.window.newer {
                return None;
            }
        }
        self.convs
            .iter()
            .find(|c| c.id == channel)?
            .latest_ts
            .clone()
    }

    /// Whether marking `channel` read at `ts` changes anything: it is unread, has mentions,
    /// or its cursor is older than `ts`.
    pub fn needs_mark(&self, channel: &str, ts: &str) -> bool {
        self.convs
            .iter()
            .find(|c| c.id == channel)
            .is_some_and(|c| {
                c.unread
                    || c.mentions > 0
                    || c.last_read
                        .as_deref()
                        .is_none_or(|r| ts_num(r) < ts_num(ts))
            })
    }

    /// Marks `channel` read up to `ts`: no unread, no mentions. Returns the state before.
    pub fn mark(&mut self, channel: &str, ts: &str) -> Option<ReadState> {
        let c = self.convs.iter_mut().find(|c| c.id == channel)?;
        let before = (c.unread, c.mentions, c.last_read.clone());
        c.unread = false;
        c.mentions = 0;
        if c.last_read
            .as_deref()
            .is_none_or(|r| ts_num(r) < ts_num(ts))
        {
            c.last_read = Some(ts.to_string());
        }
        Some(before)
    }

    /// Undoes [`Model::mark`] at `ts` when nothing moved the cursor since.
    pub fn unmark(&mut self, channel: &str, ts: &str, before: ReadState) {
        if let Some(c) = self
            .convs
            .iter_mut()
            .find(|c| c.id == channel && c.last_read.as_deref() == Some(ts))
        {
            (c.unread, c.mentions, c.last_read) = before;
        }
    }

    pub fn has_older(&self) -> bool {
        !self.messages.is_empty() && (self.older.cached || self.older.on_server)
    }

    /// Opens `id` on `msgs` (its latest cached page) and fixes the divider at its read cursor.
    /// Ends a jump; a conversation the sidebar lacks stays shown while it is the one opened.
    pub fn open(&mut self, id: String, msgs: Vec<MessageRecord>, cached_older: bool) {
        self.window = Window {
            visiting: self.window.visiting.take().filter(|v| v.id == id),
            ..Window::default()
        };
        // Opened again: a mark unread no longer holds off the auto read.
        if self.selected.as_deref() != Some(id.as_str()) {
            self.reads.held.remove(&id);
        }
        self.divider_cursor = self
            .convs
            .iter()
            .find(|c| c.id == id)
            .and_then(|c| c.last_read.clone());
        self.selected = Some(id);
        self.messages.set(msgs);
        self.older = Older::opened(cached_older);
    }

    /// Merges the fetched latest page (oldest first) into the shown rows (D29): rows older
    /// than the page stay when the page reaches them; otherwise the page replaces them.
    /// `cached_older`: the cache holds rows older than the page. `arrived`: messages that came
    /// in while the page was fetched; they stay. Returns the rows of a jumped window the page
    /// joined, older than the page: the cache must take them, as it now backs the rows.
    pub fn merge_latest(
        &mut self,
        page: Vec<MessageRecord>,
        has_more: bool,
        cached_older: bool,
        arrived: Vec<MessageRecord>,
    ) -> Vec<MessageRecord> {
        let mut joined = Vec::new();
        if !has_more {
            // The whole history.
            self.messages.set(page);
            self.older.cached = false;
            self.older.on_server = false;
            self.window.active = false;
        } else if let Some(from) = page.first().map(|m| ts_num(&m.ts)) {
            let reaches = self.messages.last().is_some_and(|m| ts_num(&m.ts) >= from);
            if reaches {
                let keep = self.messages.partition_point(|m| ts_num(&m.ts) < from);
                if self.window.active {
                    joined = self.messages[..keep].to_vec();
                    self.window.active = false;
                }
                self.messages.splice(keep..self.messages.len(), page);
            } else {
                self.messages.set(page);
                self.older.cached = cached_older;
                self.older.on_server = true;
                self.window.active = false;
            }
        }
        for rec in arrived {
            insert_sorted(&mut self.messages, rec);
        }
        joined
    }

    /// Puts an older page (oldest first) before the shown rows when they still start at
    /// `before`. Returns whether it did.
    pub fn prepend(&mut self, before: &str, page: Vec<MessageRecord>) -> bool {
        if self.messages.first().is_none_or(|m| m.ts != before) {
            return false;
        }
        self.messages.splice(0..0, page);
        true
    }
}

/// Local rows of a conversation (`thread`: `None`) or of one of its threads.
pub(crate) fn local_rows<'a>(
    local: &'a [Local],
    channel: &str,
    thread: Option<&str>,
) -> Vec<(&'a MessageRecord, u64, SendState)> {
    local
        .iter()
        .filter(|l| {
            l.echo.is_none() && l.rec.channel == channel && l.rec.thread_ts.as_deref() == thread
        })
        .map(|l| {
            let state = if l.failed {
                SendState::Failed
            } else {
                SendState::Pending
            };
            (&l.rec, l.id, state)
        })
        .collect()
}

/// Known users by id. Counts its changes, so rows showing names know when to build again.
#[derive(Default)]
pub(crate) struct Users {
    map: HashMap<String, UserRecord>,
    /// Bumped by every insert that changed a user.
    pub generation: u64,
}

impl Users {
    pub fn get(&self, id: &str) -> Option<&UserRecord> {
        self.map.get(id)
    }

    pub fn contains_key(&self, id: &str) -> bool {
        self.map.contains_key(id)
    }

    pub fn values(&self) -> impl Iterator<Item = &UserRecord> {
        self.map.values()
    }

    /// The id of the user whose handle, display name or real name is `name` (any case); the
    /// lowest id when several are.
    pub fn find_by_name(&self, name: &str) -> Option<String> {
        self.map
            .values()
            .filter(|u| {
                [&u.name, &u.display_name, &u.real_name]
                    .into_iter()
                    .any(|n| !n.is_empty() && n.eq_ignore_ascii_case(name))
            })
            .map(|u| u.id.clone())
            .min()
    }

    pub fn insert(&mut self, id: String, u: UserRecord) {
        if self.map.get(&id) != Some(&u) {
            self.map.insert(id, u);
            self.generation += 1;
        }
    }
}

/// Whether `text` (mrkdwn as Slack sends it) mentions `me` or everyone: `<@me>`,
/// `<!channel>`, `<!here>` or `<!everyone>`, each also with a `|label`.
pub(crate) fn mentions(text: &str, me: &str) -> bool {
    let user = format!("@{me}");
    text.split('<').skip(1).any(|t| {
        let token = t.split(['>', '|']).next().unwrap_or("");
        token == user || matches!(token, "!channel" | "!here" | "!everyone")
    })
}

/// Inserts `rec` in ts order unless a message with its ts is there. Returns whether it did.
pub(crate) fn insert_sorted(rows: &mut Messages, rec: MessageRecord) -> bool {
    if rows.iter().any(|m| m.ts == rec.ts) {
        return false;
    }
    let key = ts_num(&rec.ts);
    let at = rows.partition_point(|m| ts_num(&m.ts) <= key);
    rows.insert(at, rec);
    true
}

/// Names from cached users and conversations. A user shows as display name,
/// then real name, then handle; `None` when nothing is known.
pub(crate) struct Names<'a> {
    users: &'a Users,
    channels: HashMap<&'a str, &'a str>,
    emoji: &'a CustomEmoji,
    me: Option<&'a str>,
}

impl<'a> Names<'a> {
    pub fn new(
        users: &'a Users,
        convs: &'a [ConversationRecord],
        emoji: &'a CustomEmoji,
        me: Option<&'a str>,
    ) -> Self {
        let channels = convs
            .iter()
            .filter(|c| !c.name.is_empty())
            .map(|c| (c.id.as_str(), c.name.as_str()))
            .collect();
        Self {
            users,
            channels,
            emoji,
            me,
        }
    }
}

impl NameLookup for Names<'_> {
    fn me(&self) -> Option<&str> {
        self.me
    }
    fn user(&self, id: &str) -> Option<String> {
        let u = self.users.get(id)?;
        [&u.display_name, &u.real_name, &u.name]
            .into_iter()
            .find(|s| !s.is_empty())
            .cloned()
    }
    fn channel(&self, id: &str) -> Option<String> {
        self.channels.get(id).map(|s| s.to_string())
    }
    fn avatar(&self, id: &str) -> Option<String> {
        self.users.get(id)?.avatar_url.clone()
    }
    fn custom_emoji(&self, name: &str) -> Option<CustomTarget> {
        self.emoji.resolve(name)
    }
}

/// `text` with each `<target>` token shown as its target and `<target|label>` as its label, to
/// match a sent text with its echo after Slack auto-links it.
fn unlinked(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        let Some(len) = rest[start..].find('>') else {
            break;
        };
        let inner = &rest[start + 1..start + len];
        out.push_str(inner.split_once('|').map_or(inner, |(_, label)| label));
        rest = &rest[start + len + 1..];
    }
    out.push_str(rest);
    out
}
