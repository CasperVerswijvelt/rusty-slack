//! What the From and In pickers list. Each option carries the edit that picking it makes, so a
//! checked one clears.

use super::edit::filter_tokens;
use super::{FilterEdit, FilterKind, Known};
use crate::channels::match_people;
use crate::jump::{JUMP_LIMIT, JumpItem, JumpKind, jump_results};
use crate::media::MediaKey;
use crate::model::Model;
use crate::search::Filter;
use crate::search_ui::{prefill_of, quoted};
use crate::sync::ViewState;
use slack_store::{ConversationKind, UserRecord};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// A person, channel or direct message to filter by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickOption {
    /// The user's or conversation's id.
    pub id: String,
    pub name: String,
    pub avatar: Option<MediaKey>,
    /// The avatar tile's text when there is no picture.
    pub tile: String,
    /// "#" before a public channel.
    pub prefix: &'static str,
    pub private: bool,
    pub checked: bool,
    /// What picking it does: [`crate::set_filter`].
    pub edit: FilterEdit,
}

/// The people listed for `text`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeopleOptions {
    pub text: String,
    pub options: Arc<Vec<PickOption>>,
}

/// The positive tokens of `kind` in `query`, each with the name it holds (`@` kept off).
fn typed(query: &str, kind: FilterKind) -> Vec<(&str, String)> {
    filter_tokens(query)
        .into_iter()
        .filter(|t| t.kind == kind && !t.negate)
        .filter_map(|t| match t.filter {
            Filter::From { name, .. } => Some((&query[t.span], name)),
            Filter::In { name, .. } => Some((&query[t.span], name.trim_start_matches('@').into())),
            _ => None,
        })
        .collect()
}

/// The edit of an option: `typed` holds the tokens of its kind, `mine` the one naming it.
fn edit(kind: FilterKind, mine: Option<&str>, typed: usize, token: String) -> FilterEdit {
    match mine {
        None => FilterEdit::Pick(kind, token),
        Some(raw) if typed > 1 => FilterEdit::Remove(kind, raw.into()),
        Some(_) => FilterEdit::Clear(kind),
    }
}

/// Keeps the answer for `text` in the open search. Everyone listed is loaded into the model,
/// and everyone sharing a name with them, so the token written means that person alone.
pub(crate) fn answer_people(m: &mut Model, text: String) {
    if m.search.is_none() {
        return;
    }
    let cached = m.channels.known.as_ref().map_or(&[][..], |k| &k.1[..]);
    let mut all: HashMap<&str, &UserRecord> = cached.iter().map(|u| (u.id.as_str(), u)).collect();
    // Loaded users are the newest.
    all.extend(m.users.values().map(|u| (u.id.as_str(), u)));
    let me = m.self_id.as_deref();
    let needle = text.trim().to_lowercase();
    let self_user = me.and_then(|id| all.get(id).copied());
    let others: Vec<UserRecord> = if needle.is_empty() {
        recent_people(m, &all)
    } else {
        match_people(all.values().copied(), &needle, None, m.display.names)
    };
    // "Me" comes first.
    let myself = self_user.filter(|u| {
        needle.is_empty() || "me".starts_with(&needle) || others.iter().any(|o| o.id == u.id)
    });
    let listed: Vec<UserRecord> = myself
        .into_iter()
        .cloned()
        .chain(others.into_iter().filter(|u| Some(u.id.as_str()) != me))
        .collect();

    let names =
        |u: &UserRecord| [&u.name, &u.display_name, &u.real_name].map(|n| n.to_ascii_lowercase());
    let wanted: HashSet<String> = listed.iter().flat_map(names).collect();
    let load: Vec<UserRecord> = all
        .values()
        .filter(|u| !m.users.contains_key(&u.id))
        .filter(|u| {
            listed.iter().any(|l| l.id == u.id)
                || names(u).iter().any(|n| !n.is_empty() && wanted.contains(n))
        })
        .map(|u| (*u).clone())
        .collect();
    for u in load {
        m.users.insert(u.id.clone(), u);
    }

    let Some(query) = m.search.as_ref().map(|s| s.query().to_string()) else {
        return;
    };
    let known = Known {
        users: &m.users,
        convs: &m.convs,
        form: m.display.names,
        me,
    };
    let from = typed(&query, FilterKind::From);
    let options = listed
        .iter()
        .filter_map(|u| {
            let token = m.users.search_name(&u.id, known.form)?;
            let mine = Some(u.id.as_str()) == known.me;
            let raw = from.iter().find(|(_, name)| {
                known.id(name).as_deref() == Some(u.id.as_str())
                    || (mine && name.eq_ignore_ascii_case("me"))
            });
            let name = if mine {
                "Me".to_string()
            } else {
                known.form.of(u).to_string()
            };
            Some(PickOption {
                id: u.id.clone(),
                tile: known
                    .form
                    .of(u)
                    .chars()
                    .take(1)
                    .flat_map(char::to_uppercase)
                    .collect(),
                name,
                avatar: u.avatar_url.clone().map(MediaKey),
                prefix: "",
                private: false,
                checked: raw.is_some(),
                edit: edit(
                    FilterKind::From,
                    raw.map(|r| r.0),
                    from.len(),
                    format!("from:@{}", quoted(&token)),
                ),
            })
        })
        .collect();
    if let Some(s) = m.search.as_mut() {
        s.set_people_options(PeopleOptions {
            text,
            options: Arc::new(options),
        });
    }
}

/// The people of the direct messages, recently opened ones first; no bots.
fn recent_people(m: &Model, all: &HashMap<&str, &UserRecord>) -> Vec<UserRecord> {
    let ims = || m.convs.iter().filter(|c| c.kind == ConversationKind::Im);
    let recent = m
        .recents
        .iter()
        .filter_map(|id| ims().find(|c| c.id == *id));
    let mut seen = HashSet::new();
    recent
        .chain(ims())
        .filter_map(|c| all.get(c.dm_peer.as_deref()?).copied())
        .filter(|u| !u.is_bot && !u.deleted && seen.insert(&u.id))
        .take(JUMP_LIMIT)
        .cloned()
        .collect()
}

impl ViewState {
    /// The In picker's channels and direct messages for `text`, as "Jump to" ranks them; no
    /// group DMs, which Slack documents no filter for.
    pub fn place_options(&self, text: &str) -> Vec<PickOption> {
        let mut items = self.jump_items();
        items.retain(|i| i.kind != JumpKind::GroupDm);
        let query = self.search.as_ref().map_or("", |s| s.query.as_str());
        let set = typed(query, FilterKind::In);
        let written = |i: &JumpItem, name: &str| {
            i.kind == JumpKind::Dm && i.search_name.eq_ignore_ascii_case(name)
        };
        let means = |i: &JumpItem, token: &str, name: &str| {
            if i.kind != JumpKind::Dm {
                return !token.contains('@') && i.label.eq_ignore_ascii_case(name);
            }
            // The name the picker writes is one person's; other names only without it.
            token.contains('@')
                && (written(i, name)
                    || !items.iter().any(|o| written(o, name))
                        && [&i.label, &i.second_name]
                            .into_iter()
                            .chain(&i.aliases)
                            .any(|n| n.eq_ignore_ascii_case(name)))
        };
        jump_results(text, &items, &self.recents, JUMP_LIMIT)
            .into_iter()
            .map(|row| {
                let i = row.item;
                let raw = set.iter().find(|(token, name)| means(&i, token, name));
                PickOption {
                    checked: raw.is_some(),
                    edit: edit(
                        FilterKind::In,
                        raw.map(|r| r.0),
                        set.len(),
                        prefill_of(&i).trim_end().to_string(),
                    ),
                    prefix: if i.kind == JumpKind::Channel { "#" } else { "" },
                    private: i.kind == JumpKind::PrivateChannel,
                    id: i.id,
                    name: i.label,
                    avatar: i.avatar,
                    tile: i.tile,
                }
            })
            .collect()
    }
}
