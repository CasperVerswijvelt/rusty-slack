//! In-memory state behind the view, and name lookup from it.

mod ac;
mod channel_admin;
mod dialog;
mod fetch;
mod local_changes;
mod menu;
mod messages;
#[cfg(test)]
mod names_tests;
mod owners;
mod unread;
mod view;

pub(crate) use channel_admin::Settled;
pub(crate) use local_changes::{Change, LEGACY_MUTES, LocalChanges};
pub(crate) use menu::takes_public;

use crate::bookmarks::{BookmarkAdd, Bookmarks};
use crate::compose::Outgoing;
use crate::custom_emoji::{CustomEmoji, CustomTarget};
use crate::display::{Display, HourClock, NameForm};
use crate::drafts::composer_key;
use crate::media::{DownloadState, MediaKey};
use crate::mrkdwn::{ANY_USER, NameLookup, UserMark, user_mark};
use crate::pins::{Pins, PinsView};
use crate::rows::{EntryRows, Messages, RowKey};
use crate::search_state::SearchState;
use crate::sync::{Status, ViewState};
use crate::typing::{Typing, TypingEntry};
use crate::view::{ChannelRow, RowContext, SendState, ThreadView, broadcast_label, title, ts_num};
use crate::view_sidebar::{SidebarLayout, channel_row, out_of_sight, sidebar};
use crate::window::Window;
pub(crate) use owners::{Owners, search_write};
use slack_api::{ConversationCounts, Counts, Presence};
use slack_store::{ConversationKind, ConversationRecord, MessageRecord, UserRecord};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::Arc;
use tokio::time::Instant;

/// How many posted messages are remembered to recognise their late echo (D33).
const RECENT_POSTS: usize = 64;

/// The newest link to the conversation being looked up.
pub(crate) struct Linking {
    pub channel: String,
    pub ts: Option<String>,
    pub thread_ts: Option<String>,
    /// The `nav_seq` it was asked at.
    pub asked: u64,
}

#[derive(Default)]
pub(crate) struct Model {
    pub workspace_name: String,
    /// The team url as Slack gave it (`https://acme.slack.com/`); empty while unknown.
    pub workspace_url: String,
    pub status: Status,
    pub convs: Vec<ConversationRecord>,
    /// The channel the last userBoot flags `is_general`; `None`: the name decides.
    pub general: Option<String>,
    pub users: Users,
    /// Channel names (id, name, private) as last seen, and a count bumped when they change.
    pub channel_names: (Vec<(String, String, bool)>, u64),
    /// The pill names and the (users, channel names) generations they were built for.
    pub pill_names: ((u64, u64, u64, u64), Arc<crate::PillNames>),
    /// How labels are written, and a count bumped when it changes: cached labels are keyed
    /// on it.
    pub display: Display,
    pub display_gen: u64,
    pub selected: Option<String>,
    /// Messages of the selected conversation, oldest first.
    pub messages: Messages,
    /// The signed-in user (D28).
    pub self_id: Option<String>,
    /// The selected conversation's read cursor as it was when it opened (D10).
    pub divider_cursor: Option<String>,
    /// The unread bar was seen or read, until the conversation opens again.
    pub bar_done: bool,
    /// What lies before the oldest of `messages` (D32).
    pub older: Older,
    /// The open thread pane.
    pub thread: Option<Thread>,
    /// Messages not sent yet, of every conversation (D7, D29), oldest first.
    pub local: Vec<Local>,
    pub next_local: u64,
    /// Outbox rows of messages no longer in `local`, to delete ([`crate::outbox::clear`]).
    pub outbox_gone: Vec<i64>,
    /// The mark waiting out the viewing delay (D9): (channel, ts).
    pub pending_mark: Option<(String, String)>,
    /// What viewing does, and a count bumped when it changes: a mark waiting out the delay
    /// from before is not its business any more.
    pub choices: crate::on_view::Choices,
    pub choices_gen: u64,
    /// The mark the opened conversation waits for, and its running timer.
    pub open_mark: Option<crate::on_view::OpenMark>,
    pub open_timer: u64,
    /// The conversation in the user's sight, as the app last reported.
    pub seen: Option<String>,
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
    /// The open conversation as the link went down, until a catch-up page is in
    /// ([`Model::note_gap`]).
    pub gap: Option<crate::unread_bar::Gap>,
    /// Missed messages a catch-up brought to a focused window, until the app says which rows
    /// are on screen.
    pub missed: Option<crate::unread_bar::Missed>,
    /// Numbers the asks of [`crate::ViewState::rows_asked`].
    pub rows_ask: u64,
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
    /// Unnamed reactors a tooltip already asked for: in flight, or `users.info` could not
    /// answer. Cleared on reconnect.
    pub reactors_asked: HashSet<String>,
    /// Downloads by file id.
    pub downloads: HashMap<String, DownloadState>,
    /// Where each `Done` download was saved. Only these paths are ever opened.
    pub download_paths: HashMap<String, Arc<std::path::Path>>,
    /// The clip loading or ready to play.
    pub clips: crate::media::Clips,
    /// The team's custom emoji, and a count bumped when the list changes.
    pub emoji: Arc<CustomEmoji>,
    pub emoji_gen: u64,
    /// Composer drafts by [`crate::composer_key`], as last edited (written later, `drafts.rs`).
    /// Shared with the views until the next edit (copy on write).
    pub drafts: Arc<HashMap<String, String>>,
    /// When each draft changed, and the recordings not sent.
    pub draft_meta: crate::drafts_view::DraftMeta,
    /// Opened conversations, most recent first.
    pub recents: Vec<String>,
    /// Searches typed, newest first, at most [`slack_store::MAX_SEARCHES`].
    pub searches: Vec<String>,
    /// See [`crate::autocomplete::AcData::cached_names`]. Read once, with the cache.
    pub cached_names: Arc<HashSet<String>>,
    /// The window lost focus (the app says so with `Command::WindowFocus`).
    pub unfocused: bool,
    /// When the demo's live events last notified.
    pub demo_notified: Option<Instant>,
    /// The (channel, ts) of the latest notified messages: a message delivered again (after a
    /// reconnect) does not notify twice.
    pub notified: VecDeque<(String, String)>,
    /// The threads you follow, as far as known.
    pub follows: crate::follows::Follows,
    /// Known presence by user id, from `presence_change` events.
    pub presence: HashMap<String, Presence>,
    /// Your own presence; its dot is in [`Model::presence`] too.
    pub own: crate::presence::Own,
    /// The ids this connection's last `presence_sub` named; `None` until one is sent.
    pub presence_sub: Option<Vec<String>>,
    /// Who is typing where, oldest first.
    pub typing: Vec<Typing>,
    /// When our last `typing` frame went out, by (channel, thread).
    pub typing_sent: HashMap<(String, Option<String>), Instant>,
    /// What Slack last said of the mutes, notification prefs, schedule, pause and sort, with
    /// the changes made here. It sets `muted`, `notify`, `layout.sort`, and `dnd`'s schedule
    /// and snooze: nothing else does.
    pub changes: LocalChanges,
    /// Muted conversations (#14) by the pref that lists them (`muted_channels`,
    /// `all_notifications_prefs`; one from the cache before the first sync). Muted when any
    /// lists it: never notifies, not bold for plain unreads.
    pub muted: BTreeMap<String, HashSet<String>>,
    /// DMs and group DMs closed here or elsewhere: hidden from the sidebar until a newer
    /// message, or until they are opened.
    pub closed: crate::sync::ClosedDms,
    /// Sections, sort and collapse: what arranges the sidebar.
    pub layout: SidebarLayout,
    /// Where Slack has the conversations whose moves it has not answered yet.
    pub held: crate::sync::HeldMap,
    /// The same for the names of the sections being renamed or deleted.
    pub held_names: crate::sync::HeldNames,
    /// Section creates and deletes on their way.
    pub(crate) section_writes: crate::sync::InFlight,
    /// What the layout's filters come from.
    pub(crate) filters: crate::sync::FilterChoices,
    /// The DMs and Activity lists' filters.
    pub(crate) side_choices: crate::views::SideChoices,
    /// The shown toast (P1).
    pub toast: crate::sync::ToastState,
    /// The open search.
    pub search: Option<SearchState>,
    /// The last closed search, for Back and Forward to the search page.
    pub search_closed: Option<SearchState>,
    /// Numbers search requests: a tab shows only its newest one's answer.
    pub search_seq: u64,
    /// Numbers jumps: a second jump to the same message starts its flash again.
    pub jump_seq: u64,
    /// Counts the commands that go somewhere, so a late answer can tell you went elsewhere.
    pub nav_seq: u64,
    /// The link being looked up.
    pub linking: Option<Linking>,
    /// A looked-up conversation the sidebar lacks, until it opens: the shown one stays as it
    /// is until then.
    pub entering: Option<ConversationRecord>,
    /// The previews opened, so Back and Forward can open them again.
    pub previewed: HashSet<String>,
    /// Numbers day jumps: each one scrolls, also to the same row.
    pub day_seq: u64,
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
    /// The "Files and links" tab of the open conversation.
    pub channel_files: crate::channel_files::ChannelFiles,
    /// The shown view and what the views hold.
    pub views: crate::views::Views,
    /// Channel browser, create modal and people picker state.
    pub channels: crate::channels::Channels,
    /// Files waiting in composers.
    pub uploads: crate::uploads::Uploads,
    pub snippets: crate::snippet::Snippets,
    /// Expanded text files and the one in the large view.
    pub texts: crate::text_files::TextFiles,
    pub pdf: crate::sync::Pdfs,
    /// The files Slack said were deleted this run.
    pub deleted_files: Arc<HashSet<String>>,
    /// Edits Slack refused.
    pub failed_edits: crate::failed_edits::FailedEdits,
    /// [`crate::ViewState::failed_load`].
    pub failed_load: Option<(String, u64)>,
    /// Edits on their way.
    pub pending_edits: crate::pending_edits::PendingEdits,
    /// The user whose profile popover is open.
    pub profile: Option<String>,
    /// The open full profile and the profiles read this run.
    pub full_profile: crate::profile::full::State,
    /// Conversation facts and the open details modal (T8).
    pub details: crate::details::Details,
    /// You are a workspace admin or owner.
    pub self_admin: bool,
    /// Pins per channel, and the rows of the pinned list.
    pub pins: Pins,
    pub pin_rows: EntryRows<(String, String)>,
    /// Bookmarks per channel, and the last add's result for the form.
    pub bookmarks: Bookmarks,
    pub bookmark_add: Option<BookmarkAdd>,
    /// What the source takes, set once at the start.
    pub switches: crate::ChannelSwitches,
    /// The forward modal's query; `None` until [`crate::Command::ForwardQuery`].
    pub forward_query: Option<String>,
    /// The quick reaction names the last sync read; empty until then (the defaults show).
    pub quick_reactions: Vec<String>,
    /// Scheduled messages (D21) and the composer-cleared signal.
    pub scheduled: crate::scheduled::Scheduled,
    /// The team's user groups (`usergroups.list` with members) and a count bumped when they
    /// change; empty until loaded.
    pub groups: Vec<slack_api::UserGroup>,
    pub groups_gen: u64,
    /// The open group dialog, and how many were opened.
    pub group: Option<crate::groups::OpenGroup>,
    pub group_seq: u64,
    /// The `preferred_skin_tone` pref as a tone from 2 to 6.
    pub skin_tone: Option<u8>,
    /// The id edge API paths are scoped by, from `client.userBoot`; `None` until the first sync.
    pub edge_scope: Option<String>,
    /// Bumped by every `presence_change` that changed something.
    pub presence_gen: u64,
    /// The last composer people search answer.
    pub ac_search: Option<Arc<crate::autocomplete::AcSearchResult>>,
    pub ac_cache: ac::AcCache,
    /// The GIF picker's results, and a count of its searches: only the newest one's answer
    /// shows.
    pub gifs: Option<Arc<crate::gifs::GifResults>>,
    pub gif_seq: u64,
    /// The workspace has the GIF picker on; false until a sync says so.
    pub gifs_allowed: bool,
    /// The slash command list, and the ephemeral rows (T6).
    pub slash: crate::slash::State,
    /// What was done with the controls of app messages.
    pub uses: crate::interact::Uses,
    pub dialogs: crate::dialogs::stack::Dialogs,
    /// The dialog as published last.
    pub dialog_view: Option<Arc<crate::dialogs::view_data::DialogView>>,
    /// Notification levels, keywords and sound (T10a).
    pub notify: crate::notify_prefs::NotifyPrefs,
    /// Counts pause and resume commands: only the newest one's answer says whose the pause is.
    pub snooze_gen: u64,
    /// Counts `dnd_updated` events: a `dnd.info` answer asked for before one is dropped.
    pub dnd_events: u64,
    /// Do Not Disturb: the snooze and the schedule (T10b).
    pub dnd: crate::notify_prefs::DndState,
    /// The pause of the open DM's other person.
    pub dm_pause: crate::dm_notice::DmPause,
    pub vip: crate::vip::Vips,
    pub emoji_add: crate::emoji_add::EmojiAdd,
    /// The DND badge as last published, so the minute tick publishes when it turns.
    pub dnd_badge_shown: bool,
    /// Your recent statuses, and the pause that is your status's.
    pub status_kept: crate::status_dialog::Kept,
}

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

/// A message being sent, or one that failed.
pub(crate) struct Local {
    pub id: u64,
    /// `ts`: when it was written; `text`: as it will be sent; `user`: the signed-in user.
    pub rec: MessageRecord,
    pub broadcast: bool,
    pub failed: bool,
    /// Its composer's draft generation at Send: a post, also a retry, deletes the draft only
    /// when the composer had no edit since. `None` once the outbox has it.
    pub draft: Option<u64>,
    /// Its row in the outbox; `None` when that could not be written.
    pub stored: Option<i64>,
    /// What its composer gets back should Slack refuse it as archived.
    pub out: Option<Outgoing>,
    /// The ts of the gateway echo that arrived before Slack answered (D33): the real row is
    /// shown, so this one is hidden.
    pub echo: Option<String>,
    /// Whether `echo` matched by `client_msg_id` or text. A fallback match may be another
    /// client's message, so a failed send then stays as a failed row instead of being dropped.
    pub echo_by_text: bool,
    /// A document send: what each post, also a retry, sends. `None` for a text send.
    pub rich: Option<RichSend>,
}

/// A document send (phase 8 D1): its blocks (the whole document, also in `rec.rich_text`) are
/// made once, so a retry sends the same blocks with the same `client_msg_id`.
#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct RichSend {
    pub blocks: Vec<slack_api::RichTextBlock>,
    /// GIFs from the picker, sent as attachments (also in `rec.attachments`).
    pub gifs: Vec<slack_api::Gif>,
    pub client_msg_id: String,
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

/// The newest message of `me` among `msgs` (oldest first) that Up in an empty composer may edit:
/// a plain post with something to edit. Local pending and failed rows are not in `msgs`; system
/// subtypes (joins, topic changes), tombstones of deleted thread roots and empty bodies are
/// skipped.
fn last_own(msgs: &[MessageRecord], me: Option<&str>) -> Option<String> {
    let me = me?;
    msgs.iter()
        .rev()
        .find(|m| m.user.as_deref() == Some(me) && editable(m))
        .map(|m| m.ts.clone())
}

/// A post someone wrote, not a system message (a join, a topic change).
pub(crate) fn written(subtype: Option<&str>) -> bool {
    matches!(
        subtype,
        None | Some("thread_broadcast" | "file_share" | "me_message")
    )
}

fn editable(m: &MessageRecord) -> bool {
    written(m.subtype.as_deref())
        && m.blocks.is_empty()
        && !(m.text.trim().is_empty() && m.rich_text.is_empty())
}

#[cfg(test)]
mod last_own_tests;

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

    /// Replaces the custom emoji; rows rebuild only when the list differs.
    pub fn set_emoji(&mut self, emoji: CustomEmoji) {
        if *self.emoji != emoji {
            self.emoji = Arc::new(emoji);
            self.emoji_gen += 1;
        }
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

/// Changed users remembered: after more, what shows users is built again whole.
const RECENT_CHANGES: usize = 64;

/// Known users by id. Counts its changes, so rows showing names know when to build again.
#[derive(Default)]
pub(crate) struct Users {
    map: HashMap<String, UserRecord>,
    /// Who carries each name, built when first asked, then kept up to date.
    owners: std::sync::OnceLock<Owners>,
    /// The same among the cached users, loaded or not ([`Users::set_cached`]).
    cached_owners: Owners,
    /// Bumped by every insert that changed a user.
    pub generation: u64,
    /// Who the last [`RECENT_CHANGES`] of those inserts changed, newest last.
    recent: VecDeque<String>,
    /// Bumped when a status ends (D10), so rows showing its emoji are built again.
    pub expired: u64,
    /// The computer's zone, for labels while your Slack zone is not known.
    pub tz: Option<chrono_tz::Tz>,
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

    /// The id of the user `name` means (any case): the one with that handle, else the lowest
    /// id with that display or real name.
    pub fn find_by_name(&self, name: &str) -> Option<String> {
        let handle = |id: &str| {
            let u = self.map.get(id);
            u.is_some_and(|u| u.name.eq_ignore_ascii_case(name))
        };
        // Handles go first: unique in a workspace, though not across organisations.
        let ids = self.owners().of_name(name);
        ids.min_by_key(|id| (!handle(id), *id)).cloned()
    }

    fn owners(&self) -> &Owners {
        let of_all = || Owners::of(self.map.values());
        self.owners.get_or_init(of_all)
    }

    /// What to write into a search to mean `id`: the name shown, else their id
    /// ([`search_write`]). `None` for a user not loaded.
    pub fn search_name(&self, id: &str, form: NameForm) -> Option<String> {
        let u = self.map.get(id)?;
        let owners = self.owners();
        // A name no one shares means them.
        let means = |n: &str| !n.is_empty();
        Some(search_write(u, form, &[owners, &self.cached_owners], means).to_string())
    }

    /// The users in the cache, so a name one of them has too is shared before they load.
    pub fn set_cached(&mut self, users: &[UserRecord]) {
        self.cached_owners = Owners::of(users);
    }

    /// The soonest end of a status after `now`, unix seconds.
    pub fn next_expiry(&self, now: i64) -> Option<i64> {
        self.map
            .values()
            .filter_map(|u| u.status_expiration)
            .filter(|&e| e > now)
            .min()
    }

    pub fn insert(&mut self, id: String, u: UserRecord) {
        let old = self.map.get(&id);
        if old != Some(&u) {
            if let Some(owners) = self.owners.get_mut() {
                owners.change(old, &u);
            }
            if self.recent.len() == RECENT_CHANGES {
                self.recent.pop_front();
            }
            self.recent.push_back(id.clone());
            self.map.insert(id, u);
            self.generation += 1;
        }
    }

    /// Who changed since `generation`; `None` after more changes than are worth following.
    pub fn changed_since(&self, generation: u64) -> Option<Vec<&str>> {
        let n = usize::try_from(self.generation.checked_sub(generation)?).ok()?;
        let from = self.recent.len().checked_sub(n)?;
        Some(self.recent.range(from..).map(String::as_str).collect())
    }
}

/// Whether `text` (mrkdwn as Slack sends it) mentions `me` or everyone: `<@me>`,
/// `<!channel>`, `<!here>` or `<!everyone>`, each also with a `|label`.
pub(crate) fn mentions(text: &str, me: &str) -> bool {
    mentions_user(text, me)
        || text.split('<').skip(1).any(|t| {
            let token = t.split(['>', '|']).next().unwrap_or("");
            matches!(token, "!channel" | "!here" | "!everyone")
        })
}

/// Whether `text` names `me`: not only `@channel`, `@here` or `@everyone`.
pub(crate) fn mentions_user(text: &str, me: &str) -> bool {
    let user = format!("@{me}");
    text.split('<')
        .skip(1)
        .any(|t| t.split(['>', '|']).next() == Some(user.as_str()))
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

/// Names from cached users and conversations. A user shows by [`NameForm`]; `None` when
/// nothing is known.
pub(crate) struct Names<'a> {
    users: &'a Users,
    convs: &'a [ConversationRecord],
    groups: &'a [slack_api::UserGroup],
    channels: HashMap<&'a str, &'a str>,
    emoji: &'a CustomEmoji,
    me: Option<&'a str>,
    pins: Option<&'a Pins>,
    display: Display,
    /// Who was asked about since [`NameLookup::noting`] began; `None` outside it.
    asked: RefCell<Option<Vec<UserMark>>>,
}

impl Model {
    /// Changes whenever a status ends, and with the day in your zone: labels say "Until 15:30"
    /// only on the day itself.
    pub(crate) fn status_key(&self, fallback: chrono_tz::Tz) -> (u64, i64) {
        let today = crate::schedule::local(crate::saved::now_secs(), self.self_tz(fallback));
        let day = today.date_naive().to_epoch_days();
        (self.users.expired, i64::from(day))
    }

    /// The cached users, as of `generation` of the loaded ones.
    pub(crate) fn set_known(&mut self, generation: u64, users: Vec<UserRecord>) {
        self.users.set_cached(&users);
        self.channels.known = Some((generation, users));
    }

    /// Names as every label of this workspace shows them.
    pub(crate) fn names(&self) -> Names<'_> {
        Names::new(
            &self.users,
            &self.convs,
            &self.groups,
            &self.emoji,
            self.self_id.as_deref(),
            self.display,
        )
    }
}

impl<'a> Names<'a> {
    /// The status of `u`, loaded or not, as you see it now: only its end depends on your zone.
    pub(crate) fn status_of(&self, u: &UserRecord) -> Option<crate::StatusChip> {
        let fallback = self.users.tz.unwrap_or(chrono_tz::Tz::UTC);
        let ends = u.status_expiration.is_some_and(|e| e > 0);
        let me = self.me.filter(|_| ends).and_then(|me| self.get(me));
        let tz = me.map_or(fallback, |me| crate::status::user_tz(me, fallback));
        let now = crate::saved::now_secs();
        crate::status::chip(u, now, tz, self.display.clock, |n| self.emoji.resolve(n))
    }

    pub fn new(
        users: &'a Users,
        convs: &'a [ConversationRecord],
        groups: &'a [slack_api::UserGroup],
        emoji: &'a CustomEmoji,
        me: Option<&'a str>,
        display: Display,
    ) -> Self {
        let channels = convs
            .iter()
            .filter(|c| !c.name.is_empty())
            .map(|c| (c.id.as_str(), c.name.as_str()))
            .collect();
        Self {
            users,
            convs,
            groups,
            channels,
            emoji,
            me,
            pins: None,
            display,
            asked: RefCell::default(),
        }
    }

    /// User `id`. Every answer about a user comes through here, so what shows them is known.
    fn get(&self, id: &str) -> Option<&'a UserRecord> {
        self.note(user_mark(id));
        self.users.get(id)
    }

    fn note(&self, mark: UserMark) {
        if let Some(asked) = &mut *self.asked.borrow_mut() {
            asked.push(mark);
        }
    }

    /// Which name people are called by.
    pub fn form(&self) -> NameForm {
        self.display.names
    }

    /// Rows then say who pinned a message.
    pub fn with_pins(mut self, pins: &'a Pins) -> Self {
        self.pins = Some(pins);
        self
    }
}

impl NameLookup for Names<'_> {
    fn noting<R>(&self, build: impl FnOnce() -> R) -> (R, Option<Box<[UserMark]>>) {
        self.asked.replace(Some(Vec::new()));
        let built = build();
        let mut asked = self.asked.take().unwrap_or_default();
        asked.sort_unstable();
        asked.dedup();
        (built, Some(asked.into()))
    }
    fn changed_since(&self, generation: u64) -> Option<Vec<UserMark>> {
        let ids = self.users.changed_since(generation)?;
        Some(ids.into_iter().map(user_mark).chain([ANY_USER]).collect())
    }
    fn clock(&self) -> HourClock {
        self.display.clock
    }
    fn group(&self, id: &str) -> Option<(String, bool)> {
        let g = self
            .groups
            .iter()
            .find(|g| g.id == id && !g.handle.is_empty())?;
        let mine = self.me.is_some_and(|me| g.users.iter().any(|u| u == me));
        Some((g.handle.clone(), mine))
    }
    fn me(&self) -> Option<&str> {
        self.me
    }
    fn user(&self, id: &str) -> Option<String> {
        let name = self.display.names.of(self.get(id)?);
        Some(name.to_string()).filter(|s| !s.is_empty())
    }
    fn channel(&self, id: &str) -> Option<String> {
        self.channels.get(id).map(|s| s.to_string())
    }
    fn conversation(&self, id: &str) -> Option<String> {
        let c = self.convs.iter().find(|c| c.id == id);
        let peers = |c: &ConversationRecord| c.dm_peer.is_some() || !c.mpim_members.is_empty();
        if c.is_none_or(|c| c.kind != ConversationKind::Channel && !peers(c)) {
            // Whose it is can come later, with a user not known by now.
            self.note(ANY_USER);
        }
        Some(crate::view::conversation_name(c?, self)).filter(|n| !n.is_empty())
    }
    fn second_name(&self, id: &str) -> Option<String> {
        let u = self.get(id)?;
        let second = crate::display::second_name(u, self.display.names.of(u));
        Some(second.to_string()).filter(|s| !s.is_empty())
    }
    fn search_name(&self, id: &str) -> Option<String> {
        // Another user taking the name changes it too.
        self.note(ANY_USER);
        self.users.search_name(id, self.display.names)
    }
    fn aliases(&self, id: &str) -> Vec<String> {
        let Some(u) = self.get(id) else {
            return Vec::new();
        };
        let shown = self.display.names.of(u);
        [&u.display_name, &u.real_name, &u.name]
            .into_iter()
            .filter(|n| !n.is_empty() && *n != shown)
            .cloned()
            .collect()
    }
    fn avatar(&self, id: &str) -> Option<String> {
        self.get(id)?.avatar_url.clone()
    }
    fn is_bot(&self, id: &str) -> bool {
        self.get(id).is_some_and(|u| u.is_bot)
    }
    fn status(&self, id: &str) -> Option<crate::StatusChip> {
        self.status_of(self.get(id)?)
    }
    fn custom_emoji(&self, name: &str) -> Option<CustomTarget> {
        self.emoji.resolve(name)
    }
    fn pinner(&self, channel: &str, ts: &str) -> Option<String> {
        self.pins?.pinner(channel, ts).map(str::to_string)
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
