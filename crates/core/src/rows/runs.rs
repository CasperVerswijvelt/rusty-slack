//! Runs of join and leave lines collapse into one row, as Slack does. Only the view collapses:
//! the messages and the unread counts stay as they are.

use crate::view::{MessageRow, SendState};
use slack_store::MessageRecord;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// The most people the full sentence names.
const NAMED_MAX: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Membership {
    Joined,
    Left,
}

impl Membership {
    pub(crate) fn of(m: &MessageRecord) -> Option<Membership> {
        match m.subtype.as_deref()? {
            "channel_join" | "group_join" => Some(Membership::Joined),
            "channel_leave" | "group_leave" => Some(Membership::Left),
            _ => None,
        }
    }
}

/// What a row that stands for several join and leave lines shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JoinRun {
    /// The ts of one of its messages, the same one for as long as it is in the run.
    pub key: String,
    /// The ts of the messages before the row's own `ts`, oldest first.
    pub older: Vec<String>,
    /// "ada, linus and 3 others joined #general".
    pub text: String,
    /// The same with every name (up to 20): the tooltip and the spoken sentence.
    pub names: String,
}

/// The runs' rows, kept between publishes.
#[derive(Default)]
pub(crate) struct Runs {
    /// The keys of the last publish's join and leave rows.
    keys: HashSet<String>,
    /// Each run's row and what it was built from, by its newest ts.
    built: HashMap<String, Built>,
}

struct Built {
    channel: String,
    members: Vec<Arc<MessageRow>>,
    row: Arc<MessageRow>,
}

/// Whether `r` may be part of a run: a line nothing was done with.
fn joins(r: &MessageRow) -> bool {
    r.membership.is_some()
        && r.send_state == SendState::Sent
        && r.thread_ts.is_none()
        && r.reply_count == 0
        && r.reactions.is_empty()
        && r.pinned_by.is_none()
        && !r.saved
}

impl Runs {
    /// `rows` with each run of two or more join and leave lines as one row. A day line and the
    /// "New" divider break a run. `channel` is the conversation as its title names it.
    pub fn collapse(&mut self, rows: Vec<Arc<MessageRow>>, channel: &str) -> Vec<Arc<MessageRow>> {
        let mut out = Vec::with_capacity(rows.len());
        let mut keys = HashSet::new();
        let mut built = HashMap::new();
        let mut at = 0;
        while at < rows.len() {
            let mut end = at + 1;
            if joins(&rows[at]) {
                while (rows.get(end)).is_some_and(|r| joins(r) && r.day.is_none() && !r.new_divider)
                {
                    end += 1;
                }
            }
            let members = &rows[at..end];
            at = end;
            let [first, .., last] = members else {
                if joins(&members[0]) {
                    keys.insert(members[0].ts.clone());
                }
                out.push(members[0].clone());
                continue;
            };
            let key = (members.iter())
                .find(|r| self.keys.contains(&r.ts))
                .unwrap_or(last);
            let kept = self.built.remove(&last.ts).filter(|b| {
                b.channel == channel
                    && b.row.key() == key.ts
                    && b.members.len() == members.len()
                    && (b.members.iter().zip(members)).all(|(a, b)| Arc::ptr_eq(a, b))
            });
            let row = match kept {
                Some(kept) => kept.row,
                None => Arc::new(merged(first, last, members, key.ts.clone(), channel)),
            };
            keys.insert(key.ts.clone());
            let kept = Built {
                channel: channel.to_string(),
                members: members.to_vec(),
                row: row.clone(),
            };
            built.insert(last.ts.clone(), kept);
            out.push(row);
        }
        (self.keys, self.built) = (keys, built);
        out
    }
}

/// The one row of `members`, the first and last of which are `first` and `last`.
fn merged(
    first: &MessageRow,
    last: &MessageRow,
    members: &[Arc<MessageRow>],
    key: String,
    channel: &str,
) -> MessageRow {
    let people = people(members);
    let run = JoinRun {
        key,
        older: (members[..members.len() - 1].iter())
            .map(|r| r.ts.clone())
            .collect(),
        text: sentence(&people, channel, 3),
        names: sentence(&people, channel, NAMED_MAX),
    };
    MessageRow {
        day: first.day,
        new_divider: first.new_divider,
        show_header: false,
        author: String::new(),
        author_id: None,
        author_status: None,
        avatar: None,
        avatar_emoji: None,
        app: false,
        spans: Vec::new(),
        only_emoji: false,
        edited: false,
        is_own: false,
        edit_text: None,
        edit_doc: None,
        keyword_hits: Vec::new(),
        theme: None,
        membership: None,
        run: Some(Box::new(run)),
        ..last.clone()
    }
}

/// What one person did in a run.
struct Person<'a> {
    name: &'a str,
    first: Membership,
    last: Membership,
}

/// The people of `members` in the order they appear, each once.
fn people(members: &[Arc<MessageRow>]) -> Vec<Person<'_>> {
    let mut out: Vec<Person> = Vec::new();
    let mut seen = HashMap::new();
    for r in members {
        let Some(did) = r.membership else { continue };
        let who = r.author_id.as_deref().unwrap_or(&r.author);
        match seen.get(who) {
            Some(&i) => {
                let p: &mut Person = &mut out[i];
                p.last = did;
            }
            None => {
                seen.insert(who, out.len());
                out.push(Person {
                    name: &r.author,
                    first: did,
                    last: did,
                });
            }
        }
    }
    out
}

/// "ada and linus joined, grace left", naming up to `max` people of each kind (3 stands for
/// the short form: two names and "N others" from four on).
fn sentence(people: &[Person], channel: &str, max: usize) -> String {
    use Membership::{Joined, Left};
    if let [p] = people
        && p.first != p.last
    {
        let did = match p.first {
            Joined => "joined and left",
            Left => "left and joined",
        };
        return format!("{} {did}", p.name);
    }
    let of = |kind| -> Vec<&str> {
        let who = people.iter().filter(|p| p.last == kind);
        who.map(|p| p.name).collect()
    };
    let (joined, left) = (of(Joined), of(Left));
    let one_kind = joined.is_empty() || left.is_empty();
    let parts = [(joined, "joined"), (left, "left")];
    let parts = parts.iter().filter(|p| !p.0.is_empty());
    let mut s = parts
        .map(|(who, did)| format!("{} {did}", listed(who, max)))
        .collect::<Vec<_>>()
        .join(", ");
    // The channel is named where one verb can carry it.
    if one_kind && !channel.is_empty() {
        s.push(' ');
        s.push_str(channel);
    }
    s
}

/// "a", "a and b", "a, b and c"; past `max` names the first ones (two for the short form) and
/// "N others".
fn listed(names: &[&str], max: usize) -> String {
    if names.len() > max {
        let shown = if max == 3 { 2 } else { max };
        let others = names.len() - shown;
        let noun = if others == 1 { "other" } else { "others" };
        return format!("{} and {others} {noun}", names[..shown].join(", "));
    }
    match names {
        [all @ .., last] if !all.is_empty() => format!("{} and {last}", all.join(", ")),
        _ => names.concat(),
    }
}
