//! Channel browser rows (D14), channel names for the create modal (D18) and the people picker
//! of a new message (D13). Pure; the commands live in `sync/channels.rs`.

use crate::display::{NameForm, second_name};
use crate::media::MediaKey;
use crate::profile::edit::text;
use crate::status::StatusChip;
use slack_api::{ChannelInfo, Presence};
use slack_store::{ConversationKind, ConversationRecord, UserRecord};
use std::collections::HashMap;
use std::sync::Arc;

/// The longest channel name Slack takes, in characters.
pub const CHANNEL_NAME_MAX: usize = 80;
/// The most people [`crate::Command::PeopleSearch`] lists.
pub const PEOPLE_LIMIT: usize = 20;
/// The most people [`crate::Command::AddPeopleSearch`] lists.
pub const ADD_PEOPLE_LIMIT: usize = 5;

/// The channel browser: public channels matching the query, by name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Browser {
    pub query: String,
    pub rows: Vec<BrowserRow>,
    /// The list is still loading (the first time only: it is kept for the run).
    pub loading: bool,
    /// Plain words when the list could not load at all.
    pub error: Option<String>,
    /// Only part of the team's channels loaded: a page failed or the page cap was hit.
    pub partial: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserRow {
    pub id: String,
    /// Without `#`.
    pub name: String,
    pub private: bool,
    /// In your sidebar.
    pub joined: bool,
    /// "12 members"; empty when Slack did not say.
    pub members: String,
    /// The topic, else the purpose; empty when neither is set.
    pub topic: String,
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
    pub fn pick_at(rows: &[AddPersonRow], at: usize) -> Option<&PersonRow> {
        let row = rows.get(at.min(rows.len().checked_sub(1)?))?;
        (!row.already_member).then_some(&row.person)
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

/// The browser rows of `list` for `query`: channels whose name contains it (any case) first,
/// then those whose topic or purpose does, each by name. One of yours goes by its name in
/// `joined`: `list` loads once and may hold an older one.
pub(crate) fn browser_rows<'a>(
    list: impl IntoIterator<Item = &'a ChannelInfo>,
    query: &str,
    joined: &HashMap<&str, &str>,
) -> Vec<BrowserRow> {
    let q = query.trim().to_lowercase();
    let has = |s: &Option<String>| s.as_ref().is_some_and(|s| s.to_lowercase().contains(&q));
    let mut hits: Vec<(bool, &str, &ChannelInfo)> = list
        .into_iter()
        .filter(|c| !c.is_archived)
        .filter_map(|c| {
            let known = joined.get(c.id.as_str()).filter(|n| !n.is_empty());
            let name = known.copied().unwrap_or(&c.name);
            if name.to_lowercase().contains(&q) {
                Some((false, name, c))
            } else if has(&c.topic) || has(&c.purpose) {
                Some((true, name, c))
            } else {
                None
            }
        })
        .collect();
    hits.sort_by(|a, b| (a.0, a.1, &a.2.id).cmp(&(b.0, b.1, &b.2.id)));
    hits.into_iter()
        .map(|(_, name, c)| BrowserRow {
            id: c.id.clone(),
            name: name.into(),
            private: c.is_private,
            joined: joined.contains_key(c.id.as_str()),
            members: match c.num_members {
                Some(1) => "1 member".into(),
                Some(n) => format!("{n} members"),
                None => String::new(),
            },
            topic: c
                .topic
                .clone()
                .or_else(|| c.purpose.clone())
                .unwrap_or_default(),
        })
        .collect()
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

/// What the channel commands keep in the model.
#[derive(Debug, Default)]
pub(crate) struct Channels {
    /// Channels whose join from the join bar runs.
    pub joining: std::collections::HashSet<String>,
    /// The team's public channels, loaded once per run. Every change bumps `list_gen`.
    list: Option<Vec<ChannelInfo>>,
    /// Bumped by every change of `list`.
    list_gen: u64,
    /// The browser rows of `list` for a (query, `list_gen`, channel names count): typing elsewhere
    /// and presence publish without filtering and sorting the list again.
    rows: Option<(String, u64, u64, Vec<BrowserRow>)>,
    pub loading: bool,
    pub error: Option<String>,
    pub partial: bool,
    /// The browser's query while it is open.
    pub query: Option<String>,
    /// The last browser built: kept while its rows are the same (P4).
    pub browser: Option<Arc<Browser>>,
    pub create: Option<CreateChannelState>,
    /// The people the last [`crate::Command::PeopleSearch`] found, best first.
    pub people: Vec<UserRecord>,
    /// The last [`crate::Command::AddPeopleSearch`]: the person and whether the channel has them.
    pub add_people: Vec<(UserRecord, bool)>,
    /// The cached users a people search reads, with the user generation they were read at;
    /// read again when users change, dropped when the picker opens a conversation.
    pub known: Option<(u64, Vec<UserRecord>)>,
}

impl Channels {
    /// Bumped by every change of the list.
    pub fn generation(&self) -> u64 {
        self.list_gen
    }

    pub fn list(&self) -> Option<&[ChannelInfo]> {
        self.list.as_deref()
    }

    pub fn list_mut(&mut self) -> &mut Option<Vec<ChannelInfo>> {
        self.list_gen += 1;
        &mut self.list
    }

    /// Names channel `id` of the list `name`; whether that changed it. The rows read it for
    /// channels you are not in.
    pub fn rename(&mut self, id: &str, name: &str) -> bool {
        let mut list = self.list.iter_mut().flatten();
        let Some(c) = list.find(|c| c.id == id && c.name != name) else {
            return false;
        };
        c.name = name.into();
        self.list_gen += 1;
        true
    }

    /// The open browser, rebuilt only when what it shows changed. `names_gen` counts the
    /// changes of the names in `joined`.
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
        let gens = (self.list_gen, names_gen);
        let fresh = !matches!(&self.rows, Some((q, g, n, _)) if q == query && (*g, *n) == gens);
        if fresh {
            let list = self.list.as_deref().unwrap_or_default();
            let rows = browser_rows(list, query, joined);
            self.rows = Some((query.clone(), self.list_gen, names_gen, rows));
        }
        let rows = &mut self.rows.as_mut().expect("rows set above").3;
        let mut changed = fresh;
        for r in rows.iter_mut() {
            let j = joined.contains_key(r.id.as_str());
            changed |= r.joined != j;
            r.joined = j;
        }
        let same_rest = |b: &Browser| {
            b.query == *query
                && b.loading == self.loading
                && b.error == self.error
                && b.partial == self.partial
        };
        let keep = match &self.browser {
            Some(b) => same_rest(b) && (!changed || b.rows == *rows),
            None => false,
        };
        if !keep {
            self.browser = Some(Arc::new(Browser {
                query: query.clone(),
                rows: rows.clone(),
                loading: self.loading,
                error: self.error.clone(),
                partial: self.partial,
            }));
        }
        self.browser.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
