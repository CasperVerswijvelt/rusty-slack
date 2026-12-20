//! The Members and Integrations rows: names from the users cache, you first, the query
//! applied here and not in the app.

use super::perms::can_remove;
use super::{AppRow, Facts, MemberRow};
use crate::channels::person_name;
use crate::media::MediaKey;
use crate::model::Model;
use slack_store::UserRecord;

/// Whether `u` answers `query` (trimmed, any case) by name, real name or handle.
fn matches(u: &UserRecord, query: &str) -> bool {
    let q = query.trim().to_lowercase();
    q.is_empty()
        || [&u.display_name, &u.real_name, &u.name]
            .into_iter()
            .any(|n| n.to_lowercase().contains(&q))
}

/// The rows of the people in `f` matching `query`: you first, then by name. A person not
/// known yet shows by id.
pub(crate) fn person_rows(
    m: &Model,
    f: &Facts,
    is_dm: bool,
    private: bool,
    query: &str,
) -> Vec<MemberRow> {
    let me = m.self_id.as_deref().unwrap_or_default();
    let mut rows: Vec<MemberRow> = f
        .members
        .iter()
        .flatten()
        .filter_map(|id| {
            let user = m.users.get(id);
            if user.is_some_and(|u| u.deleted)
                || !user.map_or(query.trim().is_empty(), |u| matches(u, query))
            {
                return None;
            }
            let name = user
                .map(person_name)
                .filter(|n| !n.is_empty())
                .unwrap_or(id)
                .to_string();
            let real = user.map(|u| u.real_name.clone()).unwrap_or_default();
            Some(MemberRow {
                user: id.clone(),
                real_name: if real == name { String::new() } else { real },
                name,
                avatar: user.and_then(|u| u.avatar_url.clone()).map(MediaKey),
                presence: m.presence.get(id).copied(),
                is_self: id == me,
                can_remove: !is_dm && can_remove(f, private, me, m.self_admin, id),
            })
        })
        .collect();
    rows.sort_by_cached_key(|r| (!r.is_self, r.name.to_lowercase()));
    rows
}

/// An app of the Integrations tab.
pub(crate) fn app_row(u: &UserRecord) -> AppRow {
    let name = [&u.real_name, &u.display_name, &u.name]
        .into_iter()
        .find(|n| !n.is_empty())
        .cloned()
        .unwrap_or_default();
    AppRow {
        name,
        icon: u.avatar_url.clone().map(MediaKey),
        tagline: u.title.clone().unwrap_or_default(),
    }
}
