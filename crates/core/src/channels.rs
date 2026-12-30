//! Channel browser rows (D14), channel names for the create modal (D18) and the people picker
//! of a new message (D13). Pure; the commands live in `sync/channels.rs`.

mod browse;
pub(crate) use browse::browser_rows;
pub use browse::{BrowseChoices, BrowseKind, BrowseSort};

use crate::display::{NameForm, second_name};
use crate::media::MediaKey;
use crate::profile::edit::text;
use crate::status::StatusChip;
use slack_api::{ChannelInfo, Presence};
use slack_store::{ConversationKind, ConversationRecord, UserRecord};
use std::collections::HashMap;
use std::collections::HashSet;
use std::sync::Arc;

/// The longest channel name Slack takes, in characters.
pub const CHANNEL_NAME_MAX: usize = 80;
/// The most people [`crate::Command::PeopleSearch`] lists.
pub const PEOPLE_LIMIT: usize = 20;
/// The most people [`crate::Command::AddPeopleSearch`] lists.
pub const ADD_PEOPLE_LIMIT: usize = 5;

/// The channel browser: the channels matching the query and the choices, in the chosen order.
/// Its loading, error and partial state are those of the list the kind reads.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Browser {
    pub query: String,
    pub choices: BrowseChoices,
    pub rows: Vec<BrowserRow>,
    /// "14 channels"; empty while there is nothing to count.
    pub count: String,
    /// What the list says when `rows` is empty.
    pub empty: String,
    /// The list is still loading (the first time only: it is kept for the run).
    pub loading: bool,
    /// Plain words when the list could not load at all.
    pub error: Option<String>,
    /// Only part of the team's channels loaded: a page failed or the page cap was hit.
    /// [`crate::Command::BrowseMore`] reads on.
    pub partial: bool,
    /// The next pages are being read.
    pub loading_more: bool,
    /// Plain words when they could not all be read.
    pub more_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserRow {
    pub id: String,
    /// Without `#`.
    pub name: String,
    pub private: bool,
    /// Opens to be read, never joined.
    pub archived: bool,
    /// In your sidebar.
    pub joined: bool,
    /// "12 members"; empty when Slack did not say.
    pub members: String,
    /// The topic, else the purpose; empty when neither is set.
    pub topic: String,
}

impl BrowserRow {
    /// What a screen reader says: the name, what the row's glyphs and buttons show and, for a
    /// channel you are not in, what a press does.
    pub fn spoken(&self) -> String {
        let marks = [
            (self.private, "private"),
            (self.archived, "archived"),
            (self.joined, "joined"),
        ];
        let marks = marks.iter().filter(|m| m.0).map(|m| m.1);
        let press = (!self.joined).then_some("opens a preview");
        let name = std::iter::once(self.name.as_str());
        let words: Vec<&str> = name.chain(marks).chain(press).collect();
        words.join(", ")
    }

    /// The name of the row's button: "Join #music".
    pub fn action_label(&self, verb: &str) -> String {
        let hash = if self.private { "" } else { "#" };
        format!("{verb} {hash}{}", self.name)
    }
}

/// The create channel modal's core state: the last refusal and whether a create runs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CreateChannelState {
    pub error: Option<String>,
    pub busy: bool,
}

/// One person the new message picker or a search offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonRow {
    pub id: String,
    /// By the picked [`NameForm`].
    pub name: String,
    /// The line under `name` ([`second_name`]); empty when there is none.
    pub second_name: String,
    /// What they do; empty when unknown.
    pub title: String,
    pub avatar: Option<MediaKey>,
    pub presence: Option<Presence>,
    /// Their status emoji; only search results carry it.
    pub status: Option<StatusChip>,
}

/// One person the add people picker lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddPersonRow {
    pub person: PersonRow,
    /// Already in the channel: shown, not pickable.
    pub already_member: bool,
    /// A user group: `person` holds its id, `@handle` and name.
    pub group: bool,
}

impl AddPersonRow {
    /// The row the arrow key moves the highlight to from `from`, wrapping and skipping members.
    /// `None` when no row can be picked.
    pub fn step(rows: &[AddPersonRow], from: usize, down: bool) -> Option<usize> {
        let count = rows.len();
        if count == 0 || rows.iter().all(|r| r.already_member) {
            return None;
        }
        let mut at = from.min(count - 1);
        loop {
            at = if down {
                (at + 1) % count
            } else {
                (at + count - 1) % count
            };
            if !rows[at].already_member {
                return Some(at);
            }
        }
    }

    /// The person Enter picks with the highlight at `at`: none for a member or no rows.
    pub fn pick_at(rows: &[AddPersonRow], at: usize) -> Option<&AddPersonRow> {
        let row = rows.get(at.min(rows.len().checked_sub(1)?))?;
        (!row.already_member).then_some(row)
    }
}

/// Why a channel name is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameError {
    Empty,
    TooLong,
    /// Uppercase, spaces or characters other than letters, digits, `-` and `_`.
    Invalid,
}

impl NameError {
    pub fn message(self) -> &'static str {
        match self {
            NameError::Empty => "Don't forget to name your channel.",
            NameError::TooLong => "Channel names can't be longer than 80 characters.",
            NameError::Invalid => {
                "Channel names can only contain lowercase letters, numbers, hyphens, and \
                 underscores."
            }
        }
    }
}

fn name_char(c: char) -> bool {
    c == '_' || c == '-' || (c.is_alphanumeric() && !c.is_uppercase())
}

/// `name` as Slack takes it: lowercase, every other character (spaces included) a `-`, no
/// repeated, leading or trailing `-`, at most [`CHANNEL_NAME_MAX`] characters.
pub fn normalize_channel_name(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars().flat_map(char::to_lowercase) {
        let c = if name_char(c) { c } else { '-' };
        if c == '-' && (out.is_empty() || out.ends_with('-')) {
            continue;
        }
        out.push(c);
    }
    let out: String = out.chars().take(CHANNEL_NAME_MAX).collect();
    out.trim_end_matches('-').to_string()
}

/// `raw` as the create field shows it while typing: [`normalize_channel_name`], but a trailing
/// separator stays as one `-`, so "plan " goes on as "plan-" and not "plan".
pub fn live_channel_name(raw: &str) -> String {
    let mut name = normalize_channel_name(&format!("{raw}x"));
    if name.chars().count() < CHANNEL_NAME_MAX {
        name.pop();
        name
    } else {
        normalize_channel_name(raw)
    }
}

/// Whether Slack would take `name` as it is.
pub fn validate_channel_name(name: &str) -> Result<(), NameError> {
    if name.is_empty() {
        Err(NameError::Empty)
    } else if name.chars().count() > CHANNEL_NAME_MAX {
        Err(NameError::TooLong)
    } else if !name.chars().all(name_char) {
        Err(NameError::Invalid)
    } else {
        Ok(())
    }
}

/// Your channels: id to name.
pub(crate) fn joined_names(convs: &[ConversationRecord]) -> HashMap<&str, &str> {
    let mine = convs.iter().filter(|c| c.kind == ConversationKind::Channel);
    mine.map(|c| (c.id.as_str(), c.name.as_str())).collect()
}

pub(crate) fn person_row(
    u: &UserRecord,
    presence: Option<Presence>,
    form: NameForm,
    status: Option<StatusChip>,
) -> PersonRow {
    let name = form.of(u);
    PersonRow {
        id: u.id.clone(),
        name: name.to_string(),
        second_name: second_name(u, name).to_string(),
        title: u.title.as_deref().map(text).unwrap_or_default(),
        avatar: u.avatar_url.clone().map(MediaKey),
        presence,
        status,
    }
}

/// How well `names` fit `q` (trimmed, lower case): 0 when one starts with it, 1 when a word of
/// one does, 2 when one holds it, `None` when none does.
pub(crate) fn name_rank<'a>(names: impl IntoIterator<Item = &'a str>, q: &str) -> Option<u8> {
    let rank = |n: &str| {
        let n = n.to_lowercase();
        if n.starts_with(q) {
            Some(0)
        } else if n.split([' ', '-', '_', '.']).any(|w| w.starts_with(q)) {
            Some(1)
        } else {
            n.contains(q).then_some(2)
        }
    };
    names.into_iter().filter_map(rank).min()
}

/// People of `users` matching `query` by handle, display name or real name, without bots,
/// deleted accounts and `me`: a name starting with the query first, then a word of a name
/// starting with it, then the rest; by shown name within each. At most [`PEOPLE_LIMIT`]. A
/// blank query matches nobody.
pub(crate) fn match_people<'a>(
    users: impl IntoIterator<Item = &'a UserRecord>,
    query: &str,
    me: Option<&str>,
    form: NameForm,
) -> Vec<UserRecord> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let rank = |u: &UserRecord| {
        let names = [&u.display_name, &u.real_name, &u.name];
        name_rank(names.into_iter().map(String::as_str), &q)
    };
    let mut hits: Vec<(u8, String, &UserRecord)> = users
        .into_iter()
        .filter(|u| !u.is_bot && !u.deleted && Some(u.id.as_str()) != me)
        .filter_map(|u| Some((rank(u)?, form.of(u).to_lowercase(), u)))
        .collect();
    hits.sort_by(|a, b| (a.0, &a.1, &a.2.id).cmp(&(b.0, &b.1, &b.2.id)));
    hits.into_iter()
        .take(PEOPLE_LIMIT)
        .map(|(_, _, u)| u.clone())
        .collect()
}

/// One `conversations.list` load: the channels and how it went.
#[derive(Debug, Default)]
pub(crate) struct ChannelList {
    /// Loaded once per run.
    pub list: Option<Vec<ChannelInfo>>,
    pub loading: bool,
    pub error: Option<String>,
    /// Where the next pages start, while part of the list is missing.
    pub next: Option<String>,
    /// The cursors seen: one that comes again ends the list.
    pub seen: HashSet<String>,
    pub loading_more: bool,
    pub more_error: Option<String>,
}

impl ChannelList {
    /// Only part of the list loaded.
    pub fn partial(&self) -> bool {
        self.next.is_some()
    }
}

/// What the cached rows were built for.
#[derive(Debug, PartialEq, Eq)]
struct RowsKey {
    query: String,
    choices: BrowseChoices,
    list: u64,
    /// Changes with your channels and their names.
    names: u64,
}

/// What the channel commands keep in the model.
#[derive(Debug, Default)]
pub(crate) struct Channels {
    /// Channels whose join from the join bar runs.
    pub joining: std::collections::HashSet<String>,
    /// Channels whose unarchive runs.
    pub unarchiving: std::collections::HashSet<String>,
    /// The team's channels that are not archived: the public ones and your private ones.
    pub open: ChannelList,
    /// The archived ones, loaded when the browser first asks for them.
    pub archived: ChannelList,
    /// Bumped by every change of either list.
    list_gen: u64,
    /// The browser's rows: typing elsewhere and presence publish without filtering and sorting
    /// the list again.
    rows: Option<(RowsKey, Vec<BrowserRow>)>,
    /// The browser's sort and filters; kept when it closes.
    pub choices: BrowseChoices,
    /// The browser's query while it is open.
    pub query: Option<String>,
    /// The last browser built: kept while its rows are the same (P4).
    pub browser: Option<Arc<Browser>>,
    pub create: Option<CreateChannelState>,
    /// The people the last [`crate::Command::PeopleSearch`] found, best first.
    pub people: Vec<UserRecord>,
    /// The query `people` answers.
    pub people_for: String,
    /// The last [`crate::Command::AddPeopleSearch`]: the person and whether the channel has them.
    pub add_people: Vec<(UserRecord, bool)>,
    /// The query `add_people` answers.
    pub add_people_for: String,
    /// The user groups that answer it: (id, handle, name).
    pub add_groups: Vec<(String, String, String)>,
    /// The last list or group looked up.
    pub many: Option<crate::add_list::PeopleMany>,
    /// The lookup under way.
    pub many_run: Option<tokio::task::AbortHandle>,
    /// The cached users a people search reads, with the user generation they were read at;
    /// read again when users change, dropped when the picker opens a conversation.
    pub known: Option<(u64, Vec<UserRecord>)>,
}

impl Channels {
    /// Bumped by every change of the list.
    pub fn generation(&self) -> u64 {
        self.list_gen
    }

    /// The channels that are not archived, once loaded.
    pub fn list(&self) -> Option<&[ChannelInfo]> {
        self.open.list.as_deref()
    }

    /// One list's state, to start or finish its load.
    pub fn load_mut(&mut self, archived: bool) -> &mut ChannelList {
        self.list_gen += 1;
        if archived {
            &mut self.archived
        } else {
            &mut self.open
        }
    }

    /// Channel `id` of either list.
    pub fn find(&self, id: &str) -> Option<&ChannelInfo> {
        let lists = [&self.open, &self.archived];
        let mut all = lists.into_iter().flat_map(|l| l.list.iter().flatten());
        all.find(|c| c.id == id)
    }

    /// Puts `info` in the loaded list it belongs to, and out of the other.
    pub fn place(&mut self, info: ChannelInfo) {
        self.list_gen += 1;
        let (to, from) = match info.is_archived {
            true => (&mut self.archived, &mut self.open),
            false => (&mut self.open, &mut self.archived),
        };
        if let Some(list) = &mut from.list {
            list.retain(|c| c.id != info.id);
        }
        let Some(list) = &mut to.list else { return };
        match list.iter_mut().find(|c| c.id == info.id) {
            Some(c) => *c = info,
            None => list.push(info),
        }
    }

    /// Channel `id` cannot be found any more.
    pub fn forget(&mut self, id: &str) {
        self.list_gen += 1;
        for list in [&mut self.open, &mut self.archived] {
            list.list.iter_mut().for_each(|l| l.retain(|c| c.id != id));
        }
    }

    /// Names channel `id` of the list `name`; whether that changed it. The rows read it for
    /// channels you are not in.
    pub fn rename(&mut self, id: &str, name: &str) -> bool {
        let mut list = self.open.list.iter_mut().flatten();
        let Some(c) = list.find(|c| c.id == id && c.name != name) else {
            return false;
        };
        c.name = name.into();
        self.list_gen += 1;
        true
    }

    /// The open browser, rebuilt only when what it shows changed. `names_gen` counts the
    /// changes of your channels and their names, which `joined` holds.
    pub fn browser_view(
        &mut self,
        joined: &HashMap<&str, &str>,
        names_gen: u64,
    ) -> Option<Arc<Browser>> {
        let Some(query) = &self.query else {
            self.browser = None;
            self.rows = None;
            return None;
        };
        let choices = self.choices;
        let from = match choices.kind {
            BrowseKind::Archived => &self.archived,
            _ => &self.open,
        };
        let key = RowsKey {
            query: query.clone(),
            choices,
            list: self.list_gen,
            names: names_gen,
        };
        let fresh = !matches!(&self.rows, Some((k, _)) if *k == key);
        if fresh {
            let list = from.list.as_deref().unwrap_or_default();
            let rows = browser_rows(list, query, joined, choices);
            self.rows = Some((key, rows));
        }
        let rows = &self.rows.as_ref().expect("rows set above").1;
        let same_rest = |b: &Browser| {
            b.query == *query
                && b.choices == choices
                && b.loading == from.loading
                && b.error == from.error
                && b.partial == from.partial()
                && b.loading_more == from.loading_more
                && b.more_error == from.more_error
        };
        let keep = match &self.browser {
            Some(b) => same_rest(b) && (!fresh || b.rows == *rows),
            None => false,
        };
        if !keep {
            let known = from.list.is_some();
            self.browser = Some(Arc::new(Browser {
                query: query.clone(),
                choices,
                rows: rows.clone(),
                count: if known {
                    browse::count_label(rows.len())
                } else {
                    String::new()
                },
                empty: choices.empty_line(query),
                loading: from.loading,
                error: from.error.clone(),
                partial: from.partial(),
                loading_more: from.loading_more,
                more_error: from.more_error.clone(),
            }));
        }
        self.browser.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_you_are_not_in_says_it_opens_a_preview() {
        let mut row = BrowserRow {
            id: "C1".into(),
            name: "music".into(),
            private: false,
            archived: false,
            joined: false,
            members: String::new(),
            topic: String::new(),
        };
        assert_eq!(row.spoken(), "music, opens a preview");
        row.archived = true;
        assert_eq!(row.spoken(), "music, archived, opens a preview");
        (row.archived, row.joined) = (false, true);
        assert_eq!(row.spoken(), "music, joined");
        assert_eq!(row.action_label("Leave"), "Leave #music");
        row.private = true;
        assert_eq!(row.action_label("Join"), "Join music");
    }

    #[test]
    fn a_person_row_unescapes_the_title() {
        let user = UserRecord {
            title: Some("Sales &amp; Support".into()),
            ..Default::default()
        };
        let row = person_row(&user, None, NameForm::default(), None);
        assert_eq!(row.title, "Sales & Support");
    }

    #[test]
    fn normalize_channel_name_cases() {
        assert_eq!(normalize_channel_name("Design Team"), "design-team");
        assert_eq!(normalize_channel_name("  #Launch!! Plan  "), "launch-plan");
        assert_eq!(normalize_channel_name("a -- b__c"), "a-b__c");
        assert_eq!(normalize_channel_name("---"), "");
        assert_eq!(normalize_channel_name("Café Ünïcode"), "café-ünïcode");
        let long = "x".repeat(79) + " yz";
        // Cut at 80, then no trailing `-`.
        assert_eq!(normalize_channel_name(&long), "x".repeat(79));
        assert_eq!(normalize_channel_name(&"ab".repeat(50)).chars().count(), 80);
    }

    #[test]
    fn live_channel_name_keeps_a_trailing_separator() {
        assert_eq!(live_channel_name("Plan "), "plan-");
        assert_eq!(live_channel_name("Plan Budget"), "plan-budget");
        assert_eq!(live_channel_name("plan-"), "plan-");
        assert_eq!(live_channel_name("plan  "), "plan-");
        assert_eq!(live_channel_name(" "), "");
        assert_eq!(live_channel_name("--"), "");
        assert_eq!(live_channel_name(""), "");
        assert_eq!(live_channel_name(&"a".repeat(90)).chars().count(), 80);
    }

    #[test]
    fn validate_channel_name_cases() {
        assert_eq!(validate_channel_name("release-2_0"), Ok(()));
        assert_eq!(validate_channel_name(""), Err(NameError::Empty));
        assert_eq!(
            validate_channel_name(&"a".repeat(81)),
            Err(NameError::TooLong)
        );
        assert_eq!(validate_channel_name(&"a".repeat(80)), Ok(()));
        assert_eq!(validate_channel_name("Design"), Err(NameError::Invalid));
        assert_eq!(validate_channel_name("two words"), Err(NameError::Invalid));
        assert_eq!(validate_channel_name("a.b"), Err(NameError::Invalid));
        // What normalising gives is always valid.
        for raw in ["Design Team", "  #x!! ", "Café"] {
            assert_eq!(validate_channel_name(&normalize_channel_name(raw)), Ok(()));
        }
    }
}
