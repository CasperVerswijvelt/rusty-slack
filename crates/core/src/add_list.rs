//! "Add people" from a pasted list of names and emails, or from a user group: which entries are
//! exactly one known person. Two people of one name are never guessed.

use crate::channels::PersonRow;
use slack_store::UserRecord;

/// A list or group for the add people picker ([`crate::Command::AddPeopleMany`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddMany {
    pub conversation: String,
    pub from: ManyFrom,
    /// The people already picked.
    pub picked: Vec<String>,
    /// Comes back with the answer.
    pub seq: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManyFrom {
    /// [`list_text`] of what was pasted or typed.
    List(String),
    /// A user group's id.
    Group(String),
}

/// What an [`AddMany`] came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeopleMany {
    pub seq: u64,
    /// The people to pick.
    pub added: Vec<PersonRow>,
    /// The entries that are nobody's or more than one person's: they stay in the field.
    pub rest: String,
    /// Says what was left out; empty when nothing was.
    pub line: String,
}

/// At most two groups whose handle or name starts with what is typed, the rest of the rows
/// being people.
pub(crate) fn match_groups(
    groups: &[slack_api::UserGroup],
    query: &str,
) -> Vec<(String, String, String)> {
    let q = query.trim().trim_start_matches('@').to_lowercase();
    let starts = |s: &str| s.to_lowercase().starts_with(&q);
    let hits = groups.iter().filter(|_| !q.is_empty());
    hits.filter(|g| starts(&g.handle) || starts(&g.name))
        .take(2)
        .map(|g| (g.id.clone(), g.handle.clone(), g.name.clone()))
        .collect()
}

const SEPARATORS: [char; 5] = [',', ';', '\n', '\r', '\t'];

/// The entries of `text`, split at commas, semicolons and line breaks.
fn entries(text: &str) -> impl Iterator<Item = &str> {
    let parts = text.split(SEPARATORS);
    parts.map(str::trim).filter(|e| !e.is_empty()).map(address)
}

/// The email of "Ann Lee <ann@x.com>"; any other entry as it is.
fn address(entry: &str) -> &str {
    let named = entry.strip_suffix('>').and_then(|e| e.rsplit_once('<'));
    let email = named.map(|(_, email)| email.trim());
    email.filter(|e| is_email(e)).unwrap_or(entry)
}

pub(crate) fn is_email(entry: &str) -> bool {
    let Some((name, domain)) = entry.split_once('@') else {
        return false;
    };
    !name.is_empty() && domain.contains('.') && !entry.contains(char::is_whitespace)
}

/// `text` as one line, when it is a list to look up: it has a separator, or is one email
/// address. `None` for anything else, which is typed text.
pub fn list_text(text: &str) -> Option<String> {
    let all: Vec<&str> = entries(text).collect();
    let separated = text.trim().contains(SEPARATORS);
    let list = separated || all.first().is_some_and(|e| is_email(e));
    (list && !all.is_empty()).then(|| all.join(", "))
}

/// The field after `pasted` went into `current`, when either is a list to look up: the pasted
/// entries stand on their own, where the caret is or else after the entry it is in. `selection`
/// is its two ends, in bytes, which the paste replaces. `None` leaves it to the editor.
pub fn list_paste(current: &str, selection: (usize, usize), pasted: &str) -> Option<String> {
    let (start, end) = (selection.0.min(selection.1), selection.0.max(selection.1));
    let head = current.get(..start)?;
    let rest = [head, current.get(end..)?].concat();
    if list_text(pasted).is_none() && !rest.contains(SEPARATORS) {
        return None;
    }
    let before = head.trim_end_matches(' ');
    let after = rest[start..].trim_start_matches(' ');
    let between = before.is_empty()
        || before.ends_with(SEPARATORS)
        || after.is_empty()
        || after.starts_with(SEPARATORS);
    let at = match between {
        true => start,
        false => rest[start..]
            .find(SEPARATORS)
            .map_or(rest.len(), |i| start + i),
    };
    let all: Vec<&str> = entries(&rest[..at])
        .chain(entries(pasted))
        .chain(entries(&rest[at..]))
        .collect();
    (!all.is_empty()).then(|| all.join(", "))
}

/// The field once a lookup of `sent` left `rest`, when more was added to make `current`
/// meanwhile: what was left, then what was added.
pub fn list_rest(sent: &str, rest: &str, current: &str) -> String {
    let asked: Vec<&str> = entries(sent).collect();
    let added = entries(current).filter(|e| !asked.contains(e));
    let all: Vec<&str> = entries(rest).chain(added).collect();
    all.join(", ")
}

pub(crate) fn list_entries(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for entry in entries(text) {
        if !out.iter().any(|e| e.to_lowercase() == entry.to_lowercase()) {
            out.push(entry.into());
        }
    }
    out
}

/// Whom one entry stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Found {
    One(String),
    Nobody,
    Many,
    /// The email could not be asked about.
    Unchecked,
}

/// The person whose handle, display name or real name is `entry`, case and a leading `@` aside.
/// Bots, deactivated accounts and `me` are nobody.
pub(crate) fn find_name<'a>(
    users: impl IntoIterator<Item = &'a UserRecord>,
    entry: &str,
    me: Option<&str>,
) -> Found {
    let wanted = entry.trim_start_matches('@').to_lowercase();
    let mut hits = users.into_iter().filter(|u| {
        let names = [&u.name, &u.display_name, &u.real_name];
        !u.is_bot
            && !u.deleted
            && Some(u.id.as_str()) != me
            && names.iter().any(|n| n.to_lowercase() == wanted)
    });
    match (hits.next(), hits.next()) {
        (None, _) => Found::Nobody,
        (Some(u), None) => Found::One(u.id.clone()),
        _ => Found::Many,
    }
}

/// The entries of a list sorted by what was found.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Sorted {
    /// Ids to pick.
    pub add: Vec<String>,
    pub rest: Vec<String>,
    pub line: String,
}

/// Picks each entry that is one person, drops those picked already and names the members.
pub(crate) fn sort_found(
    found: Vec<(String, Found)>,
    picked: &[String],
    members: &[String],
) -> Sorted {
    let mut out = Sorted::default();
    let [mut none, mut many, mut unchecked, mut already] = [const { Vec::<String>::new() }; 4];
    for (entry, found) in found {
        match found {
            Found::One(id) if members.contains(&id) => already.push(entry),
            Found::One(id) if picked.contains(&id) || out.add.contains(&id) => {}
            Found::One(id) => out.add.push(id),
            Found::Nobody => none.push(entry),
            Found::Many => many.push(entry),
            Found::Unchecked => unchecked.push(entry),
        }
    }
    out.rest = [&none, &many, &unchecked]
        .into_iter()
        .flatten()
        .cloned()
        .collect();
    let parts = [
        ("No match", none),
        ("More than one person", many),
        ("Couldn't look up", unchecked),
        ("Already in this channel", already),
    ];
    let parts = parts.into_iter().filter(|(_, names)| !names.is_empty());
    let parts: Vec<String> = parts
        .map(|(why, names)| format!("{why}: {}.", names.join(", ")))
        .collect();
    out.line = parts.join(" ");
    out
}

/// The line under the field for a picked group `handle` of whose people `already` are members.
pub(crate) fn group_line(handle: &str, people: usize, already: usize) -> String {
    match already {
        0 => String::new(),
        n if n == people => format!("Everyone in @{handle} is already in this channel."),
        1 => format!("1 person in @{handle} is already in this channel."),
        n => format!("{n} people in @{handle} are already in this channel."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user(id: &str, handle: &str, real: &str) -> UserRecord {
        UserRecord {
            id: id.into(),
            name: handle.into(),
            real_name: real.into(),
            ..Default::default()
        }
    }

    #[test]
    fn only_separated_text_and_emails_are_a_list() {
        assert_eq!(list_text("Ann Lee"), None);
        assert_eq!(list_text(" , \n"), None);
        assert_eq!(list_text("a@x.com").as_deref(), Some("a@x.com"));
        let pasted = "Ann Lee;bo\r\n c@x.com,\n";
        assert_eq!(list_text(pasted).as_deref(), Some("Ann Lee, bo, c@x.com"));
        let named = "Ann Lee <ann@x.com>";
        assert_eq!(list_text(named).as_deref(), Some("ann@x.com"));
        assert_eq!(list_entries("Bo, bo, Ann"), ["Bo", "Ann"]);
    }

    #[test]
    fn a_paste_is_never_glued_to_what_is_there() {
        let paste = |now: &str, at: usize, new: &str| list_paste(now, (at, at), new);
        let got = |s: &str| Some(s.to_string());
        assert_eq!(paste("zed", 3, "b@x.com"), got("zed, b@x.com"));
        assert_eq!(paste("ann, zed", 1, "bo;cy"), got("ann, bo, cy, zed"));
        assert_eq!(paste("ann, zed", 5, "b@x.com"), got("ann, b@x.com, zed"));
        assert_eq!(paste("zed", 0, "b@x.com"), got("b@x.com, zed"));
        assert_eq!(
            list_paste("ann, zed", (8, 5), "b@x.com"),
            got("ann, b@x.com")
        );
        assert_eq!(paste("zed", 3, "x"), None);
        assert_eq!(list_rest("a, b", "b", "a, b, c"), "b, c");
    }

    #[test]
    fn a_name_is_one_exact_person_or_nobody() {
        let mut bot = user("B", "robo", "Robo");
        bot.is_bot = true;
        let users = [
            user("U1", "sam", "Sam Fox"),
            user("U2", "sfox2", "Sam Fox"),
            user("ME", "me", "My Self"),
            bot,
        ];
        let find = |e: &str| find_name(&users, e, Some("ME"));
        assert_eq!(find("@SAM"), Found::One("U1".into()));
        assert_eq!(find("sam fox"), Found::Many);
        assert_eq!(find("Sa"), Found::Nobody);
        assert_eq!(find("me"), Found::Nobody);
        assert_eq!(find("robo"), Found::Nobody);
    }

    #[test]
    fn what_is_not_picked_stays_and_is_said() {
        let found = [
            ("a", Found::One("U1".into())),
            ("a too", Found::One("U1".into())),
            ("m", Found::One("U2".into())),
            ("x", Found::Nobody),
            ("sam", Found::Many),
        ];
        let found = found.map(|(e, f)| (e.to_string(), f)).to_vec();
        let out = sort_found(found, &[], &["U2".into()]);
        assert_eq!(out.add, ["U1"]);
        assert_eq!(out.rest, ["x", "sam"]);
        let line = "No match: x. More than one person: sam. Already in this channel: m.";
        assert_eq!(out.line, line);
    }
}
