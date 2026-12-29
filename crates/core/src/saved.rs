//! Saved for later (D7): the saved set behind `MessageRow::saved`, and the Later view's items.
//! In memory only. Fetching and writes live in `sync/later.rs`.

use crate::in_turn::{InTurn, Wish};
use crate::model::{Model, Names};
use crate::mrkdwn::Span;
use crate::rows::EntryRows;
use crate::said::UNKNOWN_CONVERSATION;
use crate::view::{MessageRow, RowContext, title, ts_num};
use crate::view_sidebar::channel_row;
use crate::views::{LaterTab, ViewStatus};
use slack_store::MessageRecord;
use std::collections::{HashMap, HashSet};

/// The open saved messages by channel, then ts; the value says whether a reminder is set.
pub type OpenSet = HashMap<String, HashMap<String, bool>>;
use std::sync::Arc;

/// The shown tab of the Later view, ready to draw. In progress: with a due time first, soonest
/// first, then the newest saved. Completed: the last completed first. Archived: the newest
/// saved first.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LaterList {
    pub items: Vec<SavedItem>,
    /// Slack has more than the 100 items read; Completed and Archived only.
    pub more: bool,
}

/// One saved message of the Later view, ready to draw.
#[derive(Debug, Clone, PartialEq)]
pub struct SavedItem {
    pub channel: String,
    pub ts: String,
    /// `#name`, the person, or the group's people.
    pub title: String,
    /// `None` while its body is not known.
    pub message: Option<Arc<MessageRow>>,
    /// The reminder time, unix seconds; in progress only.
    pub due: Option<i64>,
    /// "Due in 3 hours", "Overdue by 2 hours"; `None` without a reminder.
    pub due_label: Option<String>,
    pub overdue: bool,
    pub completed: bool,
    /// The message's words in one line, under [`SavedItem::author`]; empty while its body is not
    /// known.
    pub preview: String,
}

impl SavedItem {
    /// The name to put above the preview: none for a `/me` message, whose preview starts with it.
    pub fn author(&self) -> &str {
        let said = self.message.as_ref().filter(|m| !m.me);
        said.map_or("", |m| m.author.as_str())
    }
}

/// The words of `spans` as one line: mentions with their sign, emoji as the character (or
/// `:name:`), a code block as its text.
pub(crate) fn plain_line(spans: &[Span]) -> String {
    let mut out = String::new();
    for s in spans {
        match s {
            Span::QuoteStart | Span::QuoteEnd => out.push(' '),
            Span::Text { text, .. } | Span::Link { text, .. } | Span::CodeBlock(text) => {
                out.push_str(text)
            }
            Span::UserMention { name, .. } => {
                out.push('@');
                out.push_str(name);
            }
            Span::ChannelMention { name, .. } => {
                out.push('#');
                out.push_str(name);
            }
            Span::Broadcast { name, .. } | Span::GroupMention { name, .. } => {
                out.push('@');
                out.push_str(name);
            }
            Span::Emoji(e) => match &e.unicode {
                Some(u) => out.push_str(u),
                None => out.push_str(&format!(":{}:", e.name)),
            },
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// One saved item as Slack has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Entry {
    pub channel: String,
    pub ts: String,
    /// When it was saved, unix seconds.
    pub created: i64,
    pub due: Option<i64>,
    /// When it was completed; 0 when Slack does not say.
    pub completed: Option<i64>,
    pub archived: bool,
}

impl Entry {
    pub fn from_api(i: slack_api::SavedItem) -> Option<Entry> {
        let completed = i.state.as_deref() == Some("completed");
        (i.item_type == "message").then(|| Entry {
            created: i.date_created.unwrap_or_default(),
            channel: i.channel,
            ts: i.ts,
            due: i.date_due,
            completed: i.date_completed.or(completed.then_some(0)),
            archived: i.is_archived,
        })
    }

    /// The tab that lists it.
    fn tab(&self) -> LaterTab {
        match self.completed {
            _ if self.archived => LaterTab::Archived,
            Some(_) => LaterTab::Completed,
            None => LaterTab::InProgress,
        }
    }

    fn is(&self, channel: &str, ts: &str) -> bool {
        self.channel == channel && self.ts == ts
    }
}

/// A message, as something to save.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct SavedOf {
    pub channel: String,
    pub ts: String,
}

/// The loads of one Later tab.
#[derive(Default)]
pub(crate) struct TabLoad {
    pub state: ViewStatus,
    /// A load has ended, in success or failure (quiet loads too).
    pub loaded: bool,
    /// Slack's list was taken at least once.
    pub arrived: bool,
    /// Numbers list loads: an answer for an older one is dropped.
    pub seq: u64,
    /// Slack has more items than were read.
    more: bool,
}

/// Where the lists have one message. Two are equal when Slack would call them the same.
#[derive(Debug, Clone, Default)]
pub(crate) struct Placed {
    entry: Option<Entry>,
    completed: Option<Entry>,
    archived: Option<Entry>,
}

impl Placed {
    pub fn item(&self) -> Option<&Entry> {
        let lists = [&self.entry, &self.completed, &self.archived];
        lists.into_iter().find_map(|e| e.as_ref())
    }

    fn with_due(mut self, due: Option<i64>) -> Self {
        let lists = [&mut self.entry, &mut self.completed, &mut self.archived];
        for e in lists.into_iter().flatten() {
            e.due = due;
        }
        self
    }
}

impl PartialEq for Placed {
    fn eq(&self, other: &Self) -> bool {
        let state = |p: &Self| p.item().map(|e| (e.due, e.tab()));
        state(self) == state(other)
    }
}

impl Wish for Placed {
    fn merge(base: &Self, mine: &Self, theirs: &Self) -> Self {
        if theirs == base {
            return mine.clone();
        }
        if mine == base {
            return theirs.clone();
        }
        match (base.item(), mine.item(), theirs.item()) {
            (Some(b), Some(m), Some(t)) => {
                let due = if m.due == b.due { t.due } else { m.due };
                let tab = if m.tab() == b.tab() { theirs } else { mine };
                tab.clone().with_due(due)
            }
            // The save was refused: what was changed of it since went with it.
            (Some(_), Some(_), None) => theirs.clone(),
            _ => mine.clone(),
        }
    }

    /// One of: save, remove, set the time, complete, reopen.
    fn step(&self, wish: &Self) -> Self {
        match (self.item().filter(|e| !e.archived), wish.item()) {
            (None, Some(w)) if w.completed.is_some() => Placed {
                entry: Some(Entry {
                    completed: None,
                    ..w.clone()
                }),
                ..Placed::default()
            },
            (Some(now), Some(w)) if now.due != w.due && now.tab() != w.tab() => match w.completed {
                Some(_) => self.clone().with_due(w.due),
                None => wish.clone().with_due(now.due),
            },
            _ => wish.clone(),
        }
    }
}

/// Saved state in the model.
#[derive(Default)]
pub(crate) struct Saved {
    /// What messages show as saved comes from here: the open items, and completed ones that
    /// were completed here or came with them.
    entries: Vec<Entry>,
    /// The other tabs' items, each as last read; empty until its tab was opened.
    completed: Vec<Entry>,
    archived: Vec<Entry>,
    /// Changes on their way.
    pub turns: InTurn<SavedOf, Placed>,
    /// The last item completed here, for Undo: a reread may drop it from `entries`.
    undoable: Option<Entry>,
    /// The open (not completed) items by channel, then ts: what rows show as saved.
    open: OpenSet,
    /// Bumped when `open` changes: rows are built again ([`crate::rows::RowKey`]).
    pub generation: u64,
    /// The list load after the first sync was started.
    pub started: bool,
    loads: [TabLoad; 3],
    /// When Slack's open items were last read.
    pub read_at: Option<tokio::time::Instant>,
    /// Bodies fetched for items not loaded elsewhere, by (channel, ts).
    pub bodies: HashMap<(String, String), MessageRecord>,
    /// Bodies being fetched.
    pub fetching: HashSet<(String, String)>,
    /// The rows of the Later view, kept between publishes.
    pub rows: EntryRows,
}

impl Saved {
    pub fn open(&self) -> &OpenSet {
        &self.open
    }

    /// Slack's open items arrived at least once.
    pub fn known(&self) -> bool {
        self.tab(LaterTab::InProgress).arrived
    }

    /// The items in progress with a reminder, each with its time.
    pub fn reminders(&self) -> impl Iterator<Item = (i64, &Entry)> {
        let open = |e: &&Entry| e.tab() == LaterTab::InProgress;
        self.entries
            .iter()
            .filter(open)
            .filter_map(|e| Some((e.due?, e)))
    }

    /// `channel`/`ts` is in progress with a reminder at `due`.
    pub fn due_at(&self, channel: &str, ts: &str, due: i64) -> bool {
        self.reminders().any(|(d, e)| d == due && e.is(channel, ts))
    }

    /// How many reminders are due or overdue at `now`.
    pub fn due_count(&self, now: i64) -> u32 {
        self.reminders().filter(|(d, _)| *d <= now).count() as u32
    }

    pub fn tab(&self, tab: LaterTab) -> &TabLoad {
        &self.loads[tab as usize]
    }

    pub fn tab_mut(&mut self, tab: LaterTab) -> &mut TabLoad {
        &mut self.loads[tab as usize]
    }

    /// The entry behind the message's saved mark. An item only the other tabs have is none.
    pub fn entry(&self, channel: &str, ts: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.is(channel, ts))
    }

    /// The completed item, also when only the Completed tab has it, or no list does since a
    /// reread but it can still be undone.
    pub fn completed_entry(&self, channel: &str, ts: &str) -> Option<&Entry> {
        let mut all = self.entries.iter().chain(&self.completed);
        let found = all.find(|e| e.completed.is_some() && e.is(channel, ts));
        let gone = || self.entry(channel, ts).is_none();
        let undoable = self.undoable.as_ref().filter(|e| e.is(channel, ts));
        found.or_else(|| undoable.filter(|_| gone()))
    }

    /// Replaces the items of `tab` with Slack's; `more`: it has more than these. One that
    /// belongs to another tab is dropped, but for completed ones among those in progress: they
    /// are kept, not listed, so saving the message again reopens it.
    pub fn set_all(&mut self, tab: LaterTab, entries: Vec<Entry>, more: bool) {
        let mut list: Vec<Entry> = Vec::new();
        for e in entries {
            let ours = match tab {
                LaterTab::InProgress => !e.archived,
                _ => e.tab() == tab,
            };
            if ours {
                list.retain(|o| !o.is(&e.channel, &e.ts));
                list.push(e);
            }
        }
        *self.list_mut(tab) = list;
        self.tab_mut(tab).more = more;
        self.reindex();
    }

    fn list_mut(&mut self, tab: LaterTab) -> &mut Vec<Entry> {
        match tab {
            LaterTab::InProgress => &mut self.entries,
            LaterTab::Completed => &mut self.completed,
            LaterTab::Archived => &mut self.archived,
        }
    }

    /// Where `channel`/`ts` is now.
    pub fn placed(&self, channel: &str, ts: &str) -> Placed {
        let at = |list: &[Entry]| list.iter().find(|e| e.is(channel, ts)).cloned();
        Placed {
            entry: at(&self.entries),
            completed: at(&self.completed),
            archived: at(&self.archived),
        }
    }

    /// Where `entry` belongs, for [`Self::put`] (`None`: in no tab). A Completed tab not read yet
    /// gets it from Slack.
    pub fn place_of(&self, entry: Option<Entry>) -> Placed {
        let listed = self.tab(LaterTab::Completed).arrived;
        match entry {
            Some(e) if e.archived => Placed {
                archived: Some(e),
                ..Placed::default()
            },
            entry => Placed {
                completed: entry.clone().filter(|e| listed && e.completed.is_some()),
                entry,
                archived: None,
            },
        }
    }

    /// Puts `channel`/`ts` where `to` says.
    pub fn put(&mut self, channel: &str, ts: &str, to: Placed) {
        for (tab, entry) in [
            (LaterTab::InProgress, to.entry),
            (LaterTab::Completed, to.completed),
            (LaterTab::Archived, to.archived),
        ] {
            let list = self.list_mut(tab);
            list.retain(|e| !e.is(channel, ts));
            list.extend(entry);
        }
        self.reindex();
    }

    /// [`Self::completed_entry`] finds `entry` until another replaces it; `None` forgets
    /// `channel`/`ts`.
    pub fn undoable(&mut self, channel: &str, ts: &str, entry: Option<&Entry>) {
        if entry.is_some() || self.undoable.as_ref().is_some_and(|e| e.is(channel, ts)) {
            self.undoable = entry.cloned();
        }
    }

    /// Rebuilds the open set; bumps the generation when it changed.
    fn reindex(&mut self) {
        let mut open = OpenSet::new();
        for e in self.entries.iter().filter(|e| e.completed.is_none()) {
            open.entry(e.channel.clone())
                .or_default()
                .insert(e.ts.clone(), e.due.is_some());
        }
        if open != self.open {
            self.open = open;
            self.generation += 1;
        }
    }

    /// The items of `tab`, in the order of [`LaterList`].
    pub fn listed(&self, tab: LaterTab) -> Vec<&Entry> {
        let list = match tab {
            LaterTab::InProgress => &self.entries,
            LaterTab::Completed => &self.completed,
            LaterTab::Archived => &self.archived,
        };
        let mut list: Vec<&Entry> = list.iter().filter(|e| e.tab() == tab).collect();
        list.sort_by_key(|e| {
            let (due, completed) = match tab {
                LaterTab::InProgress => (e.due, None),
                LaterTab::Completed => (None, e.completed),
                LaterTab::Archived => (None, None),
            };
            (
                due.is_none(),
                due.unwrap_or_default(),
                std::cmp::Reverse(completed),
                std::cmp::Reverse(e.created),
                std::cmp::Reverse(ts_num(&e.ts)),
            )
        });
        list
    }
}

/// A saved entry made here at `now`.
pub(crate) fn new_entry(channel: &str, ts: &str, now: i64, due: Option<i64>) -> Entry {
    Entry {
        channel: channel.into(),
        ts: ts.into(),
        created: now,
        due,
        completed: None,
        archived: false,
    }
}

thread_local! {
    /// Test-only offset of the clock; see [`crate::status::advance_test_clock`].
    pub(crate) static CLOCK_SKEW: std::cell::Cell<i64> = const { std::cell::Cell::new(0) };
}

/// Now, unix seconds, from the wall clock.
pub(crate) fn now_secs() -> i64 {
    chrono::Utc::now().timestamp() + CLOCK_SKEW.with(|c| c.get())
}

impl Model {
    /// The body of saved message `channel`/`ts`: loaded, else fetched for Later.
    pub(crate) fn saved_body(&self, channel: &str, ts: &str) -> Option<&MessageRecord> {
        self.find(channel, ts).or_else(|| {
            self.views
                .saved
                .bodies
                .get(&(channel.to_string(), ts.to_string()))
        })
    }

    /// The items of the Later view's `tab` at `now`.
    pub(crate) fn later_rows(&mut self, tab: LaterTab, now: i64, tz: chrono_tz::Tz) -> LaterList {
        let key = self.row_parts(tz);
        let mut cache = std::mem::take(&mut self.views.saved.rows);
        let names = Names::new(
            &self.users,
            &self.convs,
            &self.groups,
            &self.emoji,
            self.self_id.as_deref(),
            self.display,
        );
        cache.start(&key, &names);
        let ctx = RowContext {
            self_id: self.self_id.as_deref(),
            read_cursor: None,
            saved: Some(self.views.saved.open()),
            uses: None,
            texts: None,
            hidden_files: Some(&self.hidden_files),
        };
        let items = self
            .views
            .saved
            .listed(tab)
            .into_iter()
            .map(|e| {
                let title = match self.convs.iter().find(|c| c.id == e.channel) {
                    Some(c) => title(&channel_row(c, &names)),
                    None => crate::mrkdwn::NameLookup::channel(&names, &e.channel)
                        .map_or_else(|| UNKNOWN_CONVERSATION.into(), |n| format!("#{n}")),
                };
                let body = self.saved_body(&e.channel, &e.ts);
                let message =
                    body.map(|m| cache.row((e.channel.clone(), e.ts.clone()), m, &names, tz, ctx));
                let mut preview = message
                    .as_ref()
                    .map_or_else(String::new, |m| plain_line(&m.spans));
                // The row of a deleted file says so itself; one without text says nothing.
                if preview.is_empty()
                    && let Some(body) = body
                {
                    preview = crate::stand_in::line(body, &names, &self.hidden_files.deleted);
                }
                if let Some(body) = body
                    && let subtype = body.subtype.as_deref()
                    && crate::said::is_me(subtype)
                {
                    let who = crate::said::sender(body, &names);
                    preview = crate::said::attributed(&who, &preview, subtype);
                }
                let due = e.due.filter(|_| tab == LaterTab::InProgress);
                SavedItem {
                    channel: e.channel.clone(),
                    ts: e.ts.clone(),
                    title,
                    message,
                    preview,
                    due,
                    due_label: due.map(|d| crate::due::due_label(now, d, tz, self.display.clock)),
                    overdue: due.is_some_and(|d| d <= now),
                    completed: e.completed.is_some(),
                }
            })
            .collect();
        cache.finish();
        self.views.saved.rows = cache;
        LaterList {
            items,
            more: self.views.saved.tab(tab).more,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mrkdwn::{TextStyle, emoji_ref};

    #[test]
    fn open_set_tracks_reminders() {
        let mut s = Saved::default();
        let entries = vec![
            new_entry("C1", "1.0", 10, Some(99)),
            new_entry("C1", "2.0", 10, None),
        ];
        s.set_all(LaterTab::InProgress, entries, false);
        assert!(s.open()["C1"]["1.0"]);
        assert!(!s.open()["C1"]["2.0"]);
        let gen_before = s.generation;
        // Clearing a reminder keeps it saved and rebuilds the rows.
        let to = s.place_of(Some(new_entry("C1", "1.0", 10, None)));
        s.put("C1", "1.0", to);
        assert!(!s.open()["C1"]["1.0"]);
        assert!(s.generation > gen_before);
    }

    #[test]
    fn plain_line_reads_spans_as_one_line() {
        let text = |t: &str| Span::Text {
            text: t.into(),
            style: TextStyle::default(),
        };
        let spans = vec![
            Span::UserMention {
                id: "U1".into(),
                name: "ana".into(),
                is_self: false,
                style: Default::default(),
            },
            text(" ship it\n"),
            Span::ChannelMention {
                id: "C1".into(),
                name: "dev".into(),
                style: Default::default(),
            },
            text("  "),
            Span::Emoji(emoji_ref("+1")),
            Span::Emoji(emoji_ref("no_such_emoji_zz")),
            Span::Broadcast {
                name: "here".into(),
                style: Default::default(),
            },
        ];
        assert_eq!(
            plain_line(&spans),
            "@ana ship it #dev \u{1f44d}:no_such_emoji_zz:@here"
        );
    }
}
