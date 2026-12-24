//! Saved for later (D7): the saved set behind `MessageRow::saved`, and the Later view's items.
//! In memory only. Fetching and writes live in `sync/later.rs`.

use crate::model::{Model, Names};
use crate::mrkdwn::Span;
use crate::rows::EntryRows;
use crate::view::{MessageRow, RowContext, title, ts_num};
use crate::view_sidebar::channel_row;
use crate::views::ViewStatus;
use slack_store::MessageRecord;
use std::collections::{HashMap, HashSet};

/// The open saved messages by channel, then ts; the value says whether a reminder is set.
pub type OpenSet = HashMap<String, HashMap<String, bool>>;
use std::sync::Arc;

/// One saved message of the Later view, ready to draw.
#[derive(Debug, Clone, PartialEq)]
pub struct SavedItem {
    pub channel: String,
    pub ts: String,
    /// `#name`, the person, or the group's people.
    pub title: String,
    /// `None` while its body is not known.
    pub message: Option<Arc<MessageRow>>,
    /// The reminder time, unix seconds.
    pub due: Option<i64>,
    /// "Due in 3 hours", "Overdue by 2 hours"; `None` without a reminder.
    pub due_label: Option<String>,
    pub overdue: bool,
    pub completed: bool,
    /// The message's words in one line (its author is `message.author`); empty while its body is
    /// not known.
    pub preview: String,
}

/// The words of `spans` as one line: mentions with their sign, emoji as the character (or
/// `:name:`), a code block as its text.
pub(crate) fn plain_line(spans: &[Span]) -> String {
    let mut out = String::new();
    for s in spans {
        match s {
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
            Span::Broadcast { name, .. } => {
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
    pub completed: Option<i64>,
}

impl Entry {
    pub fn from_api(i: slack_api::SavedItem) -> Option<Entry> {
        (!i.is_archived && i.item_type == "message").then(|| Entry {
            created: i.date_created.unwrap_or_default(),
            channel: i.channel,
            ts: i.ts,
            due: i.date_due,
            completed: i.date_completed,
        })
    }
}

/// Saved state in the model.
#[derive(Default)]
pub(crate) struct Saved {
    entries: Vec<Entry>,
    /// The open (not completed) items by channel, then ts: what rows show as saved.
    open: OpenSet,
    /// Bumped when `open` changes: rows are built again ([`crate::rows::RowKey`]).
    pub generation: u64,
    pub state: ViewStatus,
    /// The list load after the first sync was started.
    pub started: bool,
    /// A list load has ended, in success or failure (quiet loads too).
    pub loaded: bool,
    /// Slack's list was taken at least once.
    pub arrived: bool,
    /// Numbers list loads: an answer for an older one is dropped.
    pub seq: u64,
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

    pub fn entry(&self, channel: &str, ts: &str) -> Option<&Entry> {
        self.entries
            .iter()
            .find(|e| e.channel == channel && e.ts == ts)
    }

    /// Replaces the list with Slack's.
    pub fn set_all(&mut self, entries: Vec<Entry>) {
        self.entries.clear();
        for e in entries {
            self.put(e);
        }
        self.reindex();
    }

    /// Sets `channel`/`ts` to `entry` (`None` removes it); returns the entry before.
    pub fn set(&mut self, channel: &str, ts: &str, entry: Option<Entry>) -> Option<Entry> {
        let at = self
            .entries
            .iter()
            .position(|e| e.channel == channel && e.ts == ts);
        let before = at.map(|i| self.entries.remove(i));
        if let Some(e) = entry {
            self.entries.push(e);
        }
        self.reindex();
        before
    }

    fn put(&mut self, e: Entry) {
        self.entries
            .retain(|o| o.channel != e.channel || o.ts != e.ts);
        self.entries.push(e);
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

    /// The open items: those with a due time first, soonest first, then the newest saved.
    pub fn listed(&self) -> Vec<&Entry> {
        let mut list: Vec<&Entry> = self
            .entries
            .iter()
            .filter(|e| e.completed.is_none())
            .collect();
        list.sort_by_key(|e| {
            (
                e.due.is_none(),
                e.due.unwrap_or_default(),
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

    /// The Later view's items at `now`.
    pub(crate) fn later_rows(&mut self, now: i64, tz: chrono_tz::Tz) -> Vec<SavedItem> {
        let key = self.row_parts(tz);
        let mut cache = std::mem::take(&mut self.views.saved.rows);
        cache.start(&key);
        let names = Names::new(
            &self.users,
            &self.convs,
            &self.emoji,
            self.self_id.as_deref(),
            self.display,
        );
        let ctx = RowContext {
            self_id: self.self_id.as_deref(),
            read_cursor: None,
            saved: Some(self.views.saved.open()),
            uses: None,
        };
        let items = self
            .views
            .saved
            .listed()
            .into_iter()
            .map(|e| {
                let title = match self.convs.iter().find(|c| c.id == e.channel) {
                    Some(c) => title(&channel_row(c, &names)),
                    None => crate::mrkdwn::NameLookup::channel(&names, &e.channel)
                        .map_or_else(|| e.channel.clone(), |n| format!("#{n}")),
                };
                let message = self
                    .saved_body(&e.channel, &e.ts)
                    .map(|m| cache.row((e.channel.clone(), e.ts.clone()), m, &names, tz, ctx));
                let preview = message
                    .as_ref()
                    .map_or_else(String::new, |m| plain_line(&m.spans));
                SavedItem {
                    channel: e.channel.clone(),
                    ts: e.ts.clone(),
                    title,
                    message,
                    preview,
                    due: e.due,
                    due_label: e
                        .due
                        .map(|d| crate::due::due_label(now, d, tz, self.display.clock)),
                    overdue: e.due.is_some_and(|d| d <= now),
                    completed: e.completed.is_some(),
                }
            })
            .collect();
        cache.finish();
        self.views.saved.rows = cache;
        items
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mrkdwn::{TextStyle, emoji_ref};

    #[test]
    fn open_set_tracks_reminders() {
        let mut s = Saved::default();
        s.set_all(vec![
            new_entry("C1", "1.0", 10, Some(99)),
            new_entry("C1", "2.0", 10, None),
        ]);
        assert!(s.open()["C1"]["1.0"]);
        assert!(!s.open()["C1"]["2.0"]);
        let gen_before = s.generation;
        // Clearing a reminder keeps it saved and rebuilds the rows.
        s.set("C1", "1.0", Some(new_entry("C1", "1.0", 10, None)));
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
