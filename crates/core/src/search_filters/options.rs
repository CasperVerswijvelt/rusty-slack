//! What the From and In pickers list. Each option carries the edit that picking it makes, so a
//! checked one clears.

use super::edit::{Token, filter_tokens, named};
use super::{FilterEdit, FilterKind, Known};
use crate::channels::match_people;
use crate::jump::{JUMP_LIMIT, JumpKind, jump_results};
use crate::media::MediaKey;
use crate::model::{Model, Owners, search_write};
use crate::search_ui::{prefill_of, quoted};
use crate::sync::ViewState;
use crate::view::initial;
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

/// The person of a direct message, as the In picker filters by them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DmPerson {
    /// The `in:` token picking them writes.
    token: String,
    names: Vec<String>,
    checked: bool,
}

/// The people listed for `text`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeopleOptions {
    pub text: String,
    pub options: Arc<Vec<PickOption>>,
    /// By conversation id.
    pub dms: Arc<HashMap<String, DmPerson>>,
}

/// A person in a people list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonOption {
    pub id: String,
    /// The shown name; "Me" for you.
    pub name: String,
    pub avatar: Option<MediaKey>,
    /// The avatar tile's text when there is no picture.
    pub tile: String,
}

pub(crate) fn person_option(u: &UserRecord, known: &Known) -> PersonOption {
    PersonOption {
        id: u.id.clone(),
        tile: initial(known.form.of(u)),
        name: if Some(u.id.as_str()) == known.me {
            "Me".to_string()
        } else {
            known.form.of(u).to_string()
        },
        avatar: u.avatar_url.clone().map(MediaKey),
    }
}

/// The loaded and cached users by id.
fn everyone<'a>(m: &'a Model, known: &Known<'a>) -> HashMap<&'a str, &'a UserRecord> {
    let mut all: HashMap<&str, &UserRecord> =
        known.cached.iter().map(|u| (u.id.as_str(), u)).collect();
    // Loaded users are the newest.
    all.extend(m.users.values().map(|u| (u.id.as_str(), u)));
    all
}

/// Whom a people list offers for `text`, you first; the one source of the search's From
/// picker and the Files view's person filter. Without text, the people of recent direct
/// messages.
fn listed(
    m: &Model,
    known: &Known,
    all: &HashMap<&str, &UserRecord>,
    text: &str,
) -> Vec<UserRecord> {
    let needle = text.trim().to_lowercase();
    let self_user = known.me.and_then(|id| all.get(id).copied());
    let others: Vec<UserRecord> = if needle.is_empty() {
        recent_people(m, all)
    } else {
        match_people(all.values().copied(), &needle, None, m.display.names)
    };
    // "Me" comes first.
    let myself = self_user.filter(|u| {
        needle.is_empty() || "me".starts_with(&needle) || others.iter().any(|o| o.id == u.id)
    });
    let rest = others
        .into_iter()
        .filter(|u| Some(u.id.as_str()) != known.me);
    myself.cloned().into_iter().chain(rest).collect()
}

/// The person list for `text`, with no search open.
pub(crate) fn people_list(m: &Model, text: &str) -> Vec<PersonOption> {
    let known = Known::of(m);
    listed(m, &known, &everyone(m, &known), text)
        .iter()
        .map(|u| person_option(u, &known))
        .collect()
}

/// The positive tokens of `kind` in `query`.
fn typed(query: &str, kind: FilterKind) -> Vec<Token> {
    filter_tokens(query)
        .into_iter()
        .filter(|t| t.kind == kind && !t.negate)
        .collect()
}

/// The edit of an option: a checked one drops its `names`.
fn edit(kind: FilterKind, checked: bool, names: Vec<String>, token: String) -> FilterEdit {
    if checked {
        FilterEdit::Remove(kind, names)
    } else {
        FilterEdit::Pick(kind, token, names)
    }
}

/// How one person may be named and what to write for them.
struct Identity {
    /// The name to write: the shown one, else their id when another user shares it or it
    /// means someone else.
    write: String,
    /// Every name, their id and "me" that mean them.
    names: Vec<String>,
}

fn identity(u: &UserRecord, known: &Known, owners: &Owners) -> Identity {
    let means = |n: &str| !n.is_empty() && known.id(n).as_deref() == Some(u.id.as_str());
    let write = search_write(u, known.form, &[owners], means);
    let names = [&u.name, &u.display_name, &u.real_name]
        .into_iter()
        .map(String::as_str)
        .chain(["me"])
        .filter(|n| means(n))
        .chain([u.id.as_str()])
        .map(Into::into)
        .collect();
    Identity {
        write: write.to_string(),
        names,
    }
}

/// Keeps the answer for `text` in the open search. Nobody is loaded into the model: only a
/// picked person is, by the search that names them.
pub(crate) fn answer_people(m: &mut Model, text: String) {
    let Some(query) = m.search.as_ref().map(|s| s.query().to_string()) else {
        return;
    };
    let known = Known::of(m);
    let all = everyone(m, &known);
    let owners = Owners::of(all.values().copied());
    let from = typed(&query, FilterKind::From);
    let options = listed(m, &known, &all, &text)
        .iter()
        .map(|u| {
            let who = identity(u, &known, &owners);
            let checked = from.iter().any(|t| named(t, &who.names));
            let token = format!("from:@{}", quoted(&who.write));
            let p = person_option(u, &known);
            PickOption {
                id: p.id,
                tile: p.tile,
                name: p.name,
                avatar: p.avatar,
                prefix: "",
                private: false,
                checked,
                edit: edit(FilterKind::From, checked, who.names, token),
            }
        })
        .collect();

    let places = typed(&query, FilterKind::In);
    let dms = (m.convs.iter())
        .filter(|c| c.kind == ConversationKind::Im)
        .filter_map(|c| {
            let u = all.get(c.dm_peer.as_deref()?)?;
            let who = identity(u, &known, &owners);
            let names: Vec<String> = who.names.iter().map(|n| format!("@{n}")).collect();
            let person = DmPerson {
                token: format!("in:@{}", quoted(&who.write)),
                checked: places.iter().any(|t| named(t, &names)),
                names,
            };
            Some((c.id.clone(), person))
        })
        .collect();

    if let Some(s) = m.search.as_mut() {
        s.set_people_options(PeopleOptions {
            text,
            options: Arc::new(options),
            dms: Arc::new(dms),
        });
    }
}

/// The people of the direct messages, recently opened ones first; no bots.
pub(super) fn recent_people(m: &Model, all: &HashMap<&str, &UserRecord>) -> Vec<UserRecord> {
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
        let search = self.search.as_ref();
        let set = typed(search.map_or("", |s| s.query.as_str()), FilterKind::In);
        let dms = search
            .and_then(|s| s.people_options.as_ref())
            .map(|p| &p.dms);
        jump_results(text, &items, &self.recents, JUMP_LIMIT)
            .into_iter()
            .map(|row| {
                let i = row.item;
                let (checked, names, token) = if i.kind == JumpKind::Dm {
                    match dms.and_then(|d| d.get(&i.id)) {
                        Some(p) => (p.checked, p.names.clone(), p.token.clone()),
                        // Not answered yet, or a person nothing is known of.
                        None => (false, Vec::new(), prefill_of(&i).trim_end().to_string()),
                    }
                } else {
                    let names = vec![i.label.clone()];
                    let checked = set.iter().any(|t| named(t, &names));
                    (checked, names, prefill_of(&i).trim_end().to_string())
                };
                PickOption {
                    checked,
                    edit: edit(FilterKind::In, checked, names, token),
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
