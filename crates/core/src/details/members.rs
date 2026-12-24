//! The Members and Integrations rows: names from the users cache, you first, the query
//! applied here and not in the app.

use super::perms::can_remove;
use super::{AppRow, Facts, MemberRow};
use crate::display::second_name;
use crate::media::MediaKey;
use crate::model::Model;
use crate::mrkdwn::NameLookup;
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
    names: &impl NameLookup,
    f: &Facts,
    is_dm: bool,
    private: bool,
    query: &str,
) -> Vec<MemberRow> {
    let me = m.self_id.as_deref().unwrap_or_default();
    let removable = |id: &str| !is_dm && can_remove(f, private, me, m.self_admin, id);
    id_rows(m, names, f.members.iter().flatten(), query, removable)
}

/// The rows of the people `ids` matching `query`, as [`person_rows`] gives them.
pub(crate) fn id_rows<'a>(
    m: &Model,
    names: &impl NameLookup,
    ids: impl Iterator<Item = &'a String>,
    query: &str,
    removable: impl Fn(&str) -> bool,
) -> Vec<MemberRow> {
    let mut rows: Vec<MemberRow> = ids
        .filter_map(|id| {
            let user = m.users.get(id);
            if user.is_some_and(|u| u.deleted)
                || !user.map_or(query.trim().is_empty(), |u| matches(u, query))
            {
                return None;
            }
            Some(MemberRow {
                can_remove: removable(id),
                ..member_row(m, names, id)
            })
        })
        .collect();
    rows.sort_by_cached_key(|r| (!r.is_self, r.name.to_lowercase()));
    rows
}

/// The row of person `id`, by id until they are known; nothing to remove.
pub(crate) fn member_row(m: &Model, names: &impl NameLookup, id: &str) -> MemberRow {
    record_row(m, names, id, m.users.get(id))
}

/// [`member_row`] from `user`, the record held for them.
pub(crate) fn record_row(
    m: &Model,
    names: &impl NameLookup,
    id: &str,
    user: Option<&UserRecord>,
) -> MemberRow {
    let name = user
        .map(|u| m.display.names.of(u))
        .filter(|n| !n.is_empty())
        .unwrap_or(id)
        .to_string();
    let second = user.map_or("", |u| second_name(u, &name));
    MemberRow {
        user: id.into(),
        second_name: second.to_string(),
        name,
        avatar: user.and_then(|u| u.avatar_url.clone()).map(MediaKey),
        presence: m.presence.get(id).copied(),
        status: names.status(id),
        is_self: m.self_id.as_deref() == Some(id),
        can_remove: false,
    }
}

/// "1 member", "3 members".
pub(crate) fn member_count(n: usize) -> String {
    let noun = if n == 1 { "member" } else { "members" };
    format!("{n} {noun}")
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
