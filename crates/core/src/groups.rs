//! User groups: how a mention of one reads, and what the group dialog shows. Loading is in
//! `sync/groups.rs`.

use crate::details::{Loadable, MemberRow, id_rows, member_count};
use crate::model::Model;
use crate::mrkdwn::{NameLookup, Span, TextStyle};
use crate::profile::edit::text;
use std::collections::HashSet;

const LIST_FAILED: &str = "Couldn't load the members.";
const SOME_FAILED: &str = "Couldn't load all members.";
const GROUP_FAILED: &str = "Couldn't load this user group.";

/// The span of `<!subteam^id>` or `<!subteam^id|@label>`.
pub(crate) fn mention(
    id: &str,
    label: Option<&str>,
    names: &impl NameLookup,
    style: TextStyle,
) -> Span {
    let known = names.group(id);
    let is_self = known.as_ref().is_some_and(|(_, mine)| *mine);
    let name = known.map(|(handle, _)| handle).unwrap_or_else(|| {
        let label = label.map(|l| l.trim_start_matches('@'));
        label.filter(|l| !l.is_empty()).unwrap_or("group").into()
    });
    Span::GroupMention {
        id: id.into(),
        name,
        is_self,
        style,
    }
}

/// The group dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupView {
    pub id: String,
    /// Empty while unknown.
    pub name: String,
    /// "@handle · 3 members".
    pub line: String,
    pub description: String,
    /// No such group: deleted, disabled or never there.
    pub gone: bool,
    /// You first, then by name.
    pub members: Loadable<Vec<MemberRow>>,
    /// Members not looked up yet ([`crate::Command::MoreGroupMembers`]).
    pub more: usize,
    /// The list could not be read whole; the known members show.
    pub error: Option<String>,
}

/// The open group dialog, as the model holds it.
pub(crate) struct OpenGroup {
    pub id: String,
    /// Which opening this is, so a late answer is not taken for a newer one's.
    pub seq: u64,
    pub loading: bool,
    pub failed: bool,
    /// The group list, which this group is not in yet, could not be read.
    pub unlisted: bool,
    /// What `usergroups.users.list` answered.
    pub fetched: Option<Vec<String>>,
    /// The members whose names were asked for.
    pub asked: HashSet<String>,
}

impl Model {
    /// The ids of the open group's members, as far as they are known.
    pub(crate) fn group_ids(&self) -> &[String] {
        let Some(o) = &self.group else { return &[] };
        let listed = || self.groups.iter().find(|g| g.id == o.id);
        match &o.fetched {
            Some(ids) => ids,
            None => listed().map_or(&[], |g| &g.users),
        }
    }

    pub(crate) fn group_view(&self) -> Option<GroupView> {
        let o = self.group.as_ref()?;
        let Some(g) = self.groups.iter().find(|g| g.id == o.id) else {
            return Some(GroupView {
                id: o.id.clone(),
                name: String::new(),
                line: String::new(),
                description: String::new(),
                gone: !o.loading && !o.unlisted,
                members: if o.unlisted {
                    Loadable::Failed(GROUP_FAILED.into())
                } else {
                    Loadable::Loading
                },
                more: 0,
                error: None,
            });
        };
        let ids = self.group_ids();
        let shown: Vec<&String> = ids
            .iter()
            .filter(|id| self.users.contains_key(id) || o.asked.contains(*id))
            .collect();
        let more = ids.len() - shown.len();
        let count = ids.len().max(g.user_count as usize);
        let members = if ids.is_empty() && count > 0 && o.loading {
            Loadable::Loading
        } else if ids.is_empty() && o.failed {
            Loadable::Failed(LIST_FAILED.into())
        } else {
            let rows = id_rows(self, &self.names(), shown.into_iter(), "", |_| false);
            Loadable::Ready(rows)
        };
        Some(GroupView {
            id: g.id.clone(),
            name: text(&g.name),
            line: format!("@{} \u{b7} {}", g.handle, member_count(count)),
            description: text(&g.description),
            gone: false,
            error: (o.failed && !ids.is_empty()).then(|| SOME_FAILED.into()),
            members,
            more,
        })
    }
}
