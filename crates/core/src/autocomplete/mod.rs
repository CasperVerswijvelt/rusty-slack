//! Composer autocomplete (phase 8 T4): what the field text says is being typed (`trigger`), the
//! rows for it (`people`, `channels`, `emoji`, `commands`) and the list's state (`Autocomplete`:
//! selection, accept, the people search). Pure: the app feeds it the field and an [`AcData`]
//! snapshot from the view, and draws the rows.

mod channels;
mod commands;
mod emoji;
mod people;

pub use channels::AcChannel;
pub use commands::{AcCommand, CommandSource, NoCommands, all_commands, builtin_commands};
pub use emoji::parse_skin_tone;
pub use people::{AcGroup, AcPerson};

use crate::a11y::{ListCount, ListNoun, spoken_emoji};
use crate::custom_emoji::CustomEmoji;
use crate::media::MediaKey;
use crate::status::StatusChip;
use slack_api::Presence;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

/// The most rows the list shows, and the people one search asks for.
pub const MAX_ROWS: usize = slack_api::EDGE_SEARCH_COUNT as usize;
/// The char standing for a pill in [`FieldText::text`].
pub const PILL: char = '\u{FFFC}';
/// How far back from the caret a trigger is looked for.
const SCAN: usize = 40;
/// The longest `@` query: past it the trigger is gone, so no more people searches.
const AT_MAX: usize = 24;

/// The composer field as the trigger rules see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldText {
    /// The field's text, each pill one [`PILL`] char.
    pub text: String,
    /// The caret as a char index.
    pub caret: usize,
    /// The caret is inside a code mark or a code block: nothing triggers.
    pub in_code: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriggerKind {
    /// `@`: people, user groups, `@here`, `@channel`, `@everyone`.
    People,
    /// `#`
    Channel,
    /// `:name`
    Emoji,
    /// `/` at the start of the field.
    Command,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trigger {
    pub kind: TriggerKind,
    /// What follows the trigger character up to the caret (an emoji's without the colon).
    pub query: String,
    /// The char index of the trigger character.
    pub start: usize,
}

/// What `field` is asking to complete: `@` and `#` at once after whitespace or at the start of
/// the field (the query may hold spaces, [`Autocomplete`] closes on a miss), an `@` query at
/// most [`AT_MAX`] chars; `:` after two characters, not inside a word; `/` only as the field's
/// first char and while it is one word. Nothing inside code.
pub fn trigger(field: &FieldText) -> Option<Trigger> {
    if field.in_code {
        return None;
    }
    let chars: Vec<char> = field.text.chars().collect();
    let caret = field.caret.min(chars.len());
    let before = &chars[..caret];
    if before.first() == Some(&'/') && !before[1..].iter().any(|c| c.is_whitespace() || *c == PILL)
    {
        return Some(Trigger {
            kind: TriggerKind::Command,
            query: before[1..].iter().collect(),
            start: 0,
        });
    }
    let mut i = caret;
    while i > caret.saturating_sub(SCAN) {
        i -= 1;
        let c = before[i];
        if c == '\n' || c == PILL {
            return None;
        }
        let query = &before[i + 1..];
        let after_space = i == 0 || before[i - 1].is_whitespace();
        let kind = match c {
            '@' if after_space && query.len() > AT_MAX => return None,
            '@' if after_space => TriggerKind::People,
            '#' if after_space => TriggerKind::Channel,
            ':' if (i == 0 || !before[i - 1].is_alphanumeric())
                && query.len() >= 2
                && query.iter().all(|c| emoji_char(*c))
                // `:-D` is an emoticon, not a search for flags that Enter would take.
                && !(after_space && is_emoticon(&before[i..])) =>
            {
                TriggerKind::Emoji
            }
            _ => continue,
        };
        return Some(Trigger {
            kind,
            query: query.iter().collect(),
            start: i,
        });
    }
    None
}

fn is_emoticon(word: &[char]) -> bool {
    crate::emoticons::name_of(&word.iter().collect::<String>()).is_some()
}

pub(crate) fn emoji_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '+' | '-' | '\'')
}

/// What the lists draw from, for the open conversation. Rebuilt by the core when users,
/// channels, groups, emoji or prefs change; the app passes the view's copy to [`Autocomplete`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AcData {
    /// Every user the core knows, without deleted accounts, by name.
    pub people: Arc<Vec<Arc<AcPerson>>>,
    /// The deleted accounts: never offered, still names a search can filter on.
    pub former_people: Arc<Vec<Arc<AcPerson>>>,
    /// Every name of every user the disk cache held at launch, lowercased. Most of them are not
    /// loaded and never offered, but a search can filter on them.
    pub cached_names: Arc<HashSet<String>>,
    pub groups: Vec<AcGroup>,
    /// Channels (not DMs): the ones you are in, and the public ones the browser loaded.
    pub channels: Vec<AcChannel>,
    /// Built-ins and the loaded command list.
    pub commands: Vec<AcCommand>,
    pub presence: Arc<HashMap<String, Presence>>,
    /// The status emoji of the people who have one now, by user id.
    pub statuses: Arc<HashMap<String, StatusChip>>,
    pub custom_emoji: Arc<CustomEmoji>,
    /// Frequently used emoji names, most used first.
    pub frequent_emoji: Vec<String>,
    /// The preferred skin tone: 2 (light) to 6 (dark); `None` is the default yellow.
    pub skin_tone: Option<u8>,
    /// The open conversation is the workspace's #general (`@everyone` is offered there only).
    pub in_general: bool,
    /// [`AcPerson::member`] says who is in the open conversation; false when unknown (no
    /// "Not in channel" label then).
    pub members_known: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AcKind {
    Person,
    Group,
    /// `@here`, `@channel`, `@everyone`.
    Broadcast,
    Channel,
    Emoji,
    Command,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AcIcon {
    Avatar {
        avatar: Option<MediaKey>,
        /// The letter when there is no picture.
        tile: String,
        presence: Option<Presence>,
    },
    Channel {
        private: bool,
    },
    /// A standard emoji's glyph, or a custom emoji's image; neither draws the name.
    Emoji {
        unicode: Option<String>,
        image: Option<MediaKey>,
    },
    Group,
    Broadcast,
    Command,
}

/// One row of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcRow {
    /// Stable across rebuilds: the selection follows it.
    pub key: String,
    pub kind: AcKind,
    /// A person's name, a group's name, `@here`, a channel's name, `:name:`, `/name`.
    pub primary: String,
    /// A person's real name, a group's `@handle`, a broadcast's or command's description.
    pub secondary: Option<String>,
    pub icon: AcIcon,
    /// A person's status emoji.
    pub status: Option<StatusChip>,
    /// "Not in channel", "Not a member", "Archived", a command's app.
    pub context: Option<String>,
    /// A command's usage hint.
    pub hint: Option<String>,
}

/// What accepting a row puts into the field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Insertion {
    /// A pill with the app's id (`user:U..`, `channel:C..`, `group:S..`, `broadcast:here`,
    /// `emoji:<name>:<tone>`) and its shown text.
    Pill {
        id: String,
        label: String,
        trailing_space: bool,
    },
    Text(String),
}

/// An accepted row: replace the chars in `range` with `insertion`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Accept {
    pub range: Range<usize>,
    pub insertion: Insertion,
}

/// A row and what it inserts.
#[derive(Debug, Clone)]
pub(crate) struct Entry {
    pub row: AcRow,
    pub insertion: Insertion,
}

impl AcRow {
    /// The row's name for a screen reader: all the row shows, in the order it shows it. An
    /// emoji's is its name without colons and underscores.
    pub fn spoken(&self) -> Cow<'_, str> {
        if self.kind == AcKind::Emoji {
            return spoken_emoji(&self.primary).into();
        }
        // A person says presence and status, as their DM row does.
        let presence = match &self.icon {
            AcIcon::Avatar { presence, .. } => crate::a11y::rows::presence(*presence),
            _ => "",
        };
        let status = crate::a11y::rows::status(self.status.as_ref());
        let more = [&self.hint, &self.secondary, &self.context];
        let mut said = Cow::Borrowed(self.primary.as_str());
        let more = more.into_iter().flatten().map(String::as_str);
        for part in [presence, status.as_str()].into_iter().chain(more) {
            if !part.is_empty() {
                let said = said.to_mut();
                said.push_str(", ");
                said.push_str(part);
            }
        }
        said
    }

    pub(crate) fn new(key: String, kind: AcKind, primary: String, icon: AcIcon) -> Self {
        AcRow {
            key,
            kind,
            primary,
            secondary: None,
            icon,
            status: None,
            context: None,
            hint: None,
        }
    }
}

/// How well one of `names` matches `q` (lower case): 0 exact, 1 prefix, 2 a word start, 3
/// contained (only with `contains`). `None` for no match; an empty `q` matches everything.
pub(crate) fn score(q: &str, names: &[&str], contains: bool) -> Option<u8> {
    if q.is_empty() {
        return Some(0);
    }
    names
        .iter()
        .filter(|n| !n.is_empty())
        .filter_map(|n| {
            let n = n.to_lowercase();
            if n == q {
                Some(0)
            } else if n.starts_with(q) {
                Some(1)
            } else if n
                .match_indices(q)
                .any(|(i, _)| n[..i].ends_with([' ', '-', '_', '.']))
            {
                Some(2)
            } else {
                (contains && n.contains(q)).then_some(3)
            }
        })
        .min()
}

/// A people search to send as [`crate::Command::AutocompleteSearch`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchRequest {
    pub composer: String,
    pub seq: u64,
    pub query: String,
}

/// The answer to a [`SearchRequest`], in [`crate::ViewState::autocomplete_search`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AcSearchResult {
    pub composer: String,
    pub seq: u64,
    pub query: String,
    pub people: Vec<AcPerson>,
    /// The call failed: the list keeps its local rows.
    pub failed: bool,
}

/// One composer's list. Feed it with [`Autocomplete::update`] after every text or caret change.
#[derive(Debug, Clone)]
pub struct Autocomplete {
    key: String,
    trigger: Option<Trigger>,
    /// Esc closed the list for the trigger at this char index; it stays closed until the
    /// trigger goes away.
    dismissed: Option<(usize, TriggerKind)>,
    entries: Vec<Entry>,
    rows: Vec<AcRow>,
    selected: Option<String>,
    remote: Vec<AcPerson>,
    remote_query: Option<String>,
    seq: u64,
    in_flight: Option<u64>,
    searched: Option<String>,
    count: ListCount,
}

impl Autocomplete {
    /// The list of composer `key` ([`crate::composer_key`]).
    pub fn new(key: impl Into<String>) -> Self {
        Autocomplete {
            key: key.into(),
            trigger: None,
            dismissed: None,
            entries: Vec::new(),
            rows: Vec::new(),
            selected: None,
            remote: Vec::new(),
            remote_query: None,
            seq: 0,
            in_flight: None,
            searched: None,
            count: ListCount::default(),
        }
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    /// The list shows: a trigger with at least one row. Enter, Tab, Up, Down and Esc belong
    /// to it only then.
    pub fn is_open(&self) -> bool {
        self.trigger.is_some() && !self.rows.is_empty()
    }

    pub fn trigger(&self) -> Option<&Trigger> {
        self.trigger.as_ref()
    }

    /// Opens on `trigger` (as [`Autocomplete::update`]).
    pub fn open(&mut self, trigger: Trigger, data: &AcData) {
        self.update(Some(trigger), data);
    }

    /// The field changed: `trigger` is [`trigger`]'s answer for it. `None` closes the list;
    /// a trigger opens or updates it, resetting the selection to the first row when the query
    /// changed. A miss closes `@` and `#` lists ([`Autocomplete::is_open`] is false) while
    /// the search may still bring rows. An `@` query with whitespace whose own search found no
    /// rows closes for good, as on Esc: no more searches for it.
    pub fn update(&mut self, trigger: Option<Trigger>, data: &AcData) {
        let Some(t) = trigger else {
            self.reset();
            self.dismissed = None;
            return;
        };
        match self.dismissed {
            Some(d) if d == (t.start, t.kind) => return,
            _ => self.dismissed = None,
        }
        let same = self
            .trigger
            .as_ref()
            .is_some_and(|o| o.kind == t.kind && o.start == t.start);
        if !same {
            self.reset();
        }
        if self.trigger.as_ref().map(|o| &o.query) != Some(&t.query) {
            self.selected = None;
        }
        self.trigger = Some(t);
        self.rebuild(data);
    }

    /// The data changed under an open list: rows are built again, the selection kept by key.
    pub fn refresh(&mut self, data: &AcData) {
        self.rebuild(data);
    }

    fn rebuild(&mut self, data: &AcData) {
        let Some(t) = &self.trigger else {
            return;
        };
        let remote_exact = self.remote_query.as_deref() == Some(t.query.trim());
        let mut entries = match t.kind {
            TriggerKind::People => people::entries(&t.query, data, &self.remote, remote_exact),
            TriggerKind::Channel => channels::entries(&t.query, data),
            TriggerKind::Emoji => emoji::entries(&t.query, data),
            TriggerKind::Command => commands::entries(&t.query, data),
        };
        // Every command is listed: the list scrolls.
        if t.kind != TriggerKind::Command {
            entries.truncate(MAX_ROWS);
        }
        self.rows = entries.iter().map(|e| e.row.clone()).collect();
        self.entries = entries;
        if !self
            .selected
            .as_ref()
            .is_some_and(|k| self.rows.iter().any(|r| &r.key == k))
        {
            self.selected = self.rows.first().map(|r| r.key.clone());
        }
        self.stop_if_dead();
    }

    /// An `@` query with whitespace that matches nothing locally nor in its own search answer:
    /// the mention was not meant, so the list closes as on Esc and asks no more. A stale or
    /// failed answer is not its own, so the query stays live and is searched.
    fn stop_if_dead(&mut self) {
        let dead = self.trigger.as_ref().is_some_and(|t| {
            t.kind == TriggerKind::People
                && t.query.contains(char::is_whitespace)
                && self.remote_query.as_deref() == Some(t.query.trim())
        }) && self.rows.is_empty();
        if dead {
            self.close();
        }
    }

    pub fn rows(&self) -> &[AcRow] {
        &self.rows
    }

    /// The selected row's index (0 on open).
    pub fn selected(&self) -> usize {
        self.selected
            .as_ref()
            .and_then(|k| self.rows.iter().position(|r| &r.key == k))
            .unwrap_or(0)
    }

    pub fn selected_row(&self) -> Option<&AcRow> {
        self.rows.get(self.selected())
    }

    pub fn move_down(&mut self) {
        self.step(1);
    }

    pub fn move_up(&mut self) {
        self.step(self.rows.len().saturating_sub(1));
    }

    fn step(&mut self, by: usize) {
        if self.rows.is_empty() {
            return;
        }
        let next = (self.selected() + by) % self.rows.len();
        self.selected = Some(self.rows[next].key.clone());
    }

    /// Accepts the selected row: what to put where; the list closes.
    pub fn accept(&mut self) -> Option<Accept> {
        let at = self.selected();
        self.accept_at(at)
    }

    /// Accepts row `index` (a click).
    pub fn accept_at(&mut self, index: usize) -> Option<Accept> {
        if !self.is_open() {
            return None;
        }
        let t = self.trigger.as_ref()?;
        let insertion = self.entries.get(index)?.insertion.clone();
        let range = t.start..t.start + 1 + t.query.chars().count();
        self.reset();
        Some(Accept { range, insertion })
    }

    /// Esc: closes the list until the trigger changes.
    pub fn close(&mut self) {
        self.dismissed = self.trigger.as_ref().map(|t| (t.start, t.kind));
        self.reset();
    }

    /// Closed: nothing shown, nothing in flight counts any more.
    fn reset(&mut self) {
        self.trigger = None;
        self.entries.clear();
        self.rows.clear();
        self.selected = None;
        self.remote.clear();
        self.remote_query = None;
        self.in_flight = None;
        self.searched = None;
        self.count = ListCount::default();
    }

    /// The row count to tell a screen reader, when it has settled on a new one. Ask after
    /// every change, once any search is sent.
    pub fn announcement(&mut self) -> Option<String> {
        let rows = self.trigger.is_some().then_some(self.rows.len());
        self.count
            .say(rows, self.in_flight.is_some(), ListNoun::Suggestions)
    }

    /// The people search to send now, if one is wanted: an `@` query not yet asked and none
    /// in flight (the web client asks only for a non-empty query).
    pub fn search_request(&mut self) -> Option<SearchRequest> {
        let t = self.trigger.as_ref()?;
        let q = t.query.trim();
        if t.kind != TriggerKind::People
            || q.is_empty()
            || self.in_flight.is_some()
            || self.searched.as_deref() == Some(q)
        {
            return None;
        }
        self.seq += 1;
        self.in_flight = Some(self.seq);
        self.searched = Some(q.to_string());
        Some(SearchRequest {
            composer: self.key.clone(),
            seq: self.seq,
            query: q.to_string(),
        })
    }

    /// The answer to a [`SearchRequest`]: its people join the rows, without duplicates and
    /// with the selection kept. An answer nobody asked for, for another composer, or for a
    /// query the field has left is dropped; a failed one changes nothing. Either way
    /// [`Autocomplete::search_request`] may then ask for the current query.
    pub fn apply_search(&mut self, result: &AcSearchResult, data: &AcData) {
        if result.composer != self.key || self.in_flight != Some(result.seq) {
            return;
        }
        self.in_flight = None;
        let current = self.trigger.as_ref().map(|t| t.query.trim());
        if result.failed || current != Some(result.query.as_str()) {
            return;
        }
        self.remote = result.people.clone();
        self.remote_query = Some(result.query.clone());
        self.rebuild(data);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A row's name starts with what the row shows and goes on in the order it shows it.
    #[test]
    fn a_row_says_all_it_shows() {
        let mut row = AcRow::new(
            "command:poll".into(),
            AcKind::Command,
            "/poll".into(),
            AcIcon::Broadcast,
        );
        assert_eq!(row.spoken(), "/poll");
        row.hint = Some("[question]".into());
        row.secondary = Some("Create a poll".into());
        row.context = Some("Pollster".into());
        assert_eq!(row.spoken(), "/poll, [question], Create a poll, Pollster");

        let mut emoji = AcRow::new(
            "emoji:sweat_smile".into(),
            AcKind::Emoji,
            ":sweat_smile:".into(),
            AcIcon::Broadcast,
        );
        emoji.secondary = Some("not drawn".into());
        assert_eq!(emoji.spoken(), "sweat smile");

        // A person's row says what their DM row says.
        let icon = AcIcon::Avatar {
            avatar: None,
            tile: "A".into(),
            presence: Some(Presence::Away),
        };
        let mut person = AcRow::new("p".into(), AcKind::Person, "ada".into(), icon);
        person.secondary = Some("Ada Lovelace".into());
        person.status = Some(StatusChip {
            emoji: crate::EmojiRef {
                name: "palm_tree".into(),
                unicode: None,
                custom: None,
            },
            label: "Holiday".into(),
        });
        assert_eq!(person.spoken(), "ada, away, status: Holiday, Ada Lovelace");
    }
}
