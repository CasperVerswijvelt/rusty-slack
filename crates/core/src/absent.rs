//! Who is mentioned in a message and is not in the channel, and what the question before the
//! send says. Only known data decides: a member list that is complete and fresh.

use crate::model::Model;
use crate::{Doc, Inline, ViewState};
use std::collections::HashSet;
use std::time::Duration;
use tokio::time::Instant;

/// A channel with more people than this has no member check.
pub(crate) const CHECK_UP_TO: u32 = 500;
/// How long a loaded list is trusted, and the least time between two loads.
pub(crate) const FRESH: Duration = Duration::from_secs(5 * 60);

/// A channel's people, as the member check sees them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Roster {
    /// The members, and you.
    members: HashSet<String>,
    loaded: Instant,
    can_invite: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AbsentPerson {
    pub user: String,
    pub name: String,
}

/// The mentioned people who are not in the channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Absent {
    pub people: Vec<AbsentPerson>,
    pub can_invite: bool,
}

/// The question's words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AbsentWords {
    pub title: String,
    pub body: String,
    /// Why "Invite and send" is disabled.
    pub reason: Option<String>,
}

/// How the invite of [`crate::Command::InviteAbsent`] stands.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum InviteState {
    #[default]
    Idle,
    Inviting,
    /// Why Slack refused.
    Failed(String),
    Done,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AbsentInvite {
    /// The command's number, so an older answer is not taken for a newer question's.
    pub request: u64,
    pub state: InviteState,
}

/// The people `doc` mentions, each once, in order.
fn mentioned(doc: &Doc) -> Vec<&str> {
    let mut out: Vec<&str> = Vec::new();
    for inline in crate::send_check::sent_inlines(doc) {
        if let Inline::User(id, _) = inline
            && !out.contains(&id.as_str())
        {
            out.push(id);
        }
    }
    out
}

/// The ids of the people `doc` mentions, for [`crate::Command::CheckMembers`].
pub fn mentioned_people(doc: &Doc) -> Vec<String> {
    mentioned(doc).into_iter().map(String::from).collect()
}

impl ViewState {
    /// Who to ask about before `doc` goes to `conversation`; `None` when it goes at once.
    pub fn absent_ask(&self, conversation: &str, doc: &Doc) -> Option<Absent> {
        let roster = self.audiences.get(conversation)?.roster.as_ref()?;
        if roster.loaded.elapsed() >= FRESH {
            return None;
        }
        let people: Vec<AbsentPerson> = mentioned(doc)
            .into_iter()
            .filter(|id| !roster.members.contains(*id))
            .filter_map(|id| {
                Some(AbsentPerson {
                    user: id.to_string(),
                    name: self.pill_names.person(id)?.to_string(),
                })
            })
            .collect();
        (!people.is_empty()).then_some(Absent {
            people,
            can_invite: roster.can_invite,
        })
    }

    /// The words about `absent` in `conversation`.
    pub fn absent_words(&self, conversation: &str, absent: &Absent) -> AbsentWords {
        let channel = self
            .audiences
            .get(conversation)
            .map_or("", |a| a.name.as_str());
        words(channel, absent)
    }
}

fn words(channel: &str, absent: &Absent) -> AbsentWords {
    let names: Vec<String> = (absent.people.iter())
        .map(|p| format!("@{}", p.name))
        .collect();
    let (who, verb, them) = match names.as_slice() {
        [one] => (one.clone(), "is", "them"),
        [first @ .., last] => (format!("{} and {last}", first.join(", ")), "are", "them"),
        [] => (String::new(), "is", "them"),
    };
    AbsentWords {
        title: format!("{who} {verb} not in #{channel}"),
        body: format!("They won't be notified of this message unless you invite {them}."),
        reason: (!absent.can_invite).then(|| "You can't add people to this channel.".into()),
    }
}

impl Model {
    /// Whether a fresh list of `channel` may still arrive: its size is on the way, or the
    /// list can be read and the last read did not fail.
    pub(crate) fn check_pending(&self, channel: &str) -> bool {
        let Some(f) = self.details.facts.get(channel) else {
            return !self.details.info_failed.contains(channel);
        };
        let fresh = f.complete_at.is_some_and(|at| at.elapsed() < FRESH);
        !fresh && (1..=CHECK_UP_TO).contains(&f.count) && !f.check_failed
    }

    /// What the member check knows of `channel`: nothing unless its list is complete.
    pub(crate) fn roster(&self, channel: &str) -> Option<Roster> {
        let f = self.details.facts.get(channel)?;
        let loaded = f.complete_at?;
        let list = f.members.as_ref()?;
        if f.count > CHECK_UP_TO || list.is_empty() {
            return None;
        }
        let me = self.self_id.as_deref().unwrap_or_default();
        Some(Roster {
            members: list.iter().cloned().chain([me.to_string()]).collect(),
            loaded,
            can_invite: crate::details::rights(f, me, self.self_admin, self.switches).invite,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn absent(names: &[&str]) -> Absent {
        Absent {
            people: names
                .iter()
                .map(|n| AbsentPerson {
                    user: n.to_string(),
                    name: n.to_string(),
                })
                .collect(),
            can_invite: true,
        }
    }

    #[test]
    fn everyone_absent_is_named() {
        let got = words("launch", &absent(&["ann", "bob", "cy"]));
        assert_eq!(got.title, "@ann, @bob and @cy are not in #launch");
        assert_eq!(
            words("launch", &absent(&["ann"])).title,
            "@ann is not in #launch"
        );
    }
}
