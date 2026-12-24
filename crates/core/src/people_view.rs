//! The People view: the people and user groups a find text matches. Loading is in
//! `sync/people.rs`.

use crate::channels::match_people;
use crate::details::{MemberRow, member_row};
use crate::model::Model;
use crate::views::ViewStatus;
use slack_store::UserRecord;
use std::collections::{HashMap, HashSet};

const SERVER_FAILED: &str = "Slack couldn't be searched. Only people already known here are shown.";
const GROUPS_FAILED: &str = "Couldn't load the user groups.";

/// The tabs of the People view.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum PeopleTab {
    #[default]
    People,
    Groups,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonHit {
    pub person: MemberRow,
    /// Their job title, empty when unknown.
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupRow {
    pub id: String,
    pub name: String,
    pub handle: String,
    /// "3 members, then the description".
    pub about: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeopleView {
    pub tab: PeopleTab,
    pub query: String,
    /// The People tab's rows: known matches first, then what Slack added.
    pub people: Vec<PersonHit>,
    pub groups: Vec<GroupRow>,
    /// The line over the people; empty on the groups tab.
    pub note: String,
    /// What the shown tab says when it is ready and has no rows.
    pub empty: String,
}

/// What Slack was asked for the find text.
#[derive(Default)]
pub(crate) enum Server {
    #[default]
    Idle,
    Asking,
    Found(Vec<String>),
    Failed,
}

/// The People view, as the model holds it: it outlives the view, so Back finds it again.
#[derive(Default)]
pub(crate) struct PeopleState {
    pub tab: PeopleTab,
    pub query: String,
    /// Numbers searches: an answer for an older one is dropped.
    pub seq: u64,
    pub server: Server,
    /// `None` while the user groups were not answered yet.
    pub groups_ok: Option<bool>,
}

impl Model {
    pub(crate) fn people_view(&self) -> (ViewStatus, PeopleView) {
        let p = &self.views.people;
        let query = p.query.trim();
        let mut view = PeopleView {
            tab: p.tab,
            query: p.query.clone(),
            people: Vec::new(),
            groups: Vec::new(),
            note: String::new(),
            empty: String::new(),
        };
        let status = match p.tab {
            PeopleTab::People => {
                view.people = self.people_hits(query);
                view.note = self.people_note(query);
                view.empty = match query {
                    "" => "No people yet".into(),
                    q => format!("No one matches \u{201c}{q}\u{201d}."),
                };
                match p.server {
                    Server::Asking if view.people.is_empty() => ViewStatus::Loading,
                    _ => ViewStatus::Ready,
                }
            }
            PeopleTab::Groups => {
                view.groups = self.group_hits(query);
                view.empty = match query {
                    "" => "No user groups".into(),
                    q => format!("No user group matches \u{201c}{q}\u{201d}."),
                };
                match p.groups_ok {
                    _ if !self.groups.is_empty() => ViewStatus::Ready,
                    None => ViewStatus::Loading,
                    Some(false) => ViewStatus::Error(GROUPS_FAILED.into()),
                    Some(true) => ViewStatus::Ready,
                }
            }
        };
        (status, view)
    }

    fn people_note(&self, query: &str) -> String {
        let team = match self.workspace_name.as_str() {
            "" => "your workspace",
            name => name,
        };
        match self.views.people.server {
            _ if query.is_empty() => {
                format!("People you have come across. Search to find anyone in {team}.")
            }
            Server::Failed => SERVER_FAILED.into(),
            Server::Asking => format!("Searching {team}\u{2026}"),
            _ => format!("Matches in {team}"),
        }
    }

    /// Without a query everyone known, by name. With one, the known matches as autocomplete
    /// ranks them, then Slack's others.
    fn people_hits(&self, query: &str) -> Vec<PersonHit> {
        let known = self.channels.known.as_ref().map_or(&[][..], |k| &k.1[..]);
        let mut all: HashMap<&str, &UserRecord> =
            known.iter().map(|u| (u.id.as_str(), u)).collect();
        // Loaded users are the newest.
        all.extend(self.users.values().map(|u| (u.id.as_str(), u)));
        let me = self.self_id.as_deref();
        let listed = |u: &UserRecord| !u.is_bot && !u.deleted && Some(u.id.as_str()) != me;
        let ids: Vec<String> = if query.is_empty() {
            let mut shown: Vec<(String, &str)> = all
                .values()
                .filter(|u| listed(u))
                .map(|u| (self.display.names.of(u).to_lowercase(), u.id.as_str()))
                .filter(|(name, _)| !name.is_empty())
                .collect();
            shown.sort_unstable();
            shown.into_iter().map(|(_, id)| id.into()).collect()
        } else {
            let local = match_people(all.values().copied(), query, me, self.display.names);
            let mut ids: Vec<String> = local.into_iter().map(|u| u.id).collect();
            if let Server::Found(found) = &self.views.people.server {
                let mut seen: HashSet<String> = ids.iter().cloned().collect();
                for id in found {
                    if all.get(id.as_str()).is_some_and(|u| listed(u)) && seen.insert(id.clone()) {
                        ids.push(id.clone());
                    }
                }
            }
            ids
        };
        let names = self.names();
        ids.iter()
            .map(|id| {
                let mut person = member_row(self, &names, id);
                let user = all.get(id.as_str());
                // A cached person may not be among the loaded ones.
                if let Some(u) = user.filter(|_| !self.users.contains_key(id)) {
                    person.name = self.display.names.of(u).to_string();
                    person.second_name = crate::display::second_name(u, &person.name).into();
                    person.avatar = u.avatar_url.clone().map(crate::media::MediaKey);
                }
                PersonHit {
                    person,
                    title: user.and_then(|u| u.title.clone()).unwrap_or_default(),
                }
            })
            .collect()
    }

    fn group_hits(&self, query: &str) -> Vec<GroupRow> {
        let q = query.trim_start_matches('@').to_lowercase();
        let mut rows: Vec<GroupRow> = self
            .groups
            .iter()
            .filter(|g| {
                [&g.name, &g.handle]
                    .iter()
                    .any(|n| n.to_lowercase().contains(&q))
            })
            .map(|g| {
                let count = g.users.len().max(g.user_count as usize);
                let noun = if count == 1 { "member" } else { "members" };
                let mut about = format!("{count} {noun}");
                if !g.description.is_empty() {
                    about = format!("{about} \u{b7} {}", g.description);
                }
                GroupRow {
                    id: g.id.clone(),
                    name: g.name.clone(),
                    handle: format!("@{}", g.handle),
                    about,
                }
            })
            .collect();
        rows.sort_by_cached_key(|g| (g.name.to_lowercase(), g.id.clone()));
        rows
    }
}
