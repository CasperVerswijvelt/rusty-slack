//! [`crate::Command::AddPeopleMany`]: a pasted list or a user group, as people to pick.

use super::details::{PAGES, changes, fetch_members, member_ids};
use super::serve::Ctx;
use super::users::user_record;
use crate::add_list::{AddMany, Found, ManyFrom, PeopleMany, find_name, group_line, is_email};
use crate::add_list::{list_entries, sort_found};
use crate::source::SlackSource;
use slack_store::UserRecord;
use std::collections::HashMap;
use std::sync::Arc;

pub(super) fn handle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, ask: AddMany) {
    stop(ctx);
    let task = ctx.clone();
    let run = tokio::spawn(async move {
        let ctx = task;
        let done = match &ask.from {
            ManyFrom::List(text) => list(&ctx, &ask, text).await,
            ManyFrom::Group(id) => group(&ctx, &ask, id).await,
        };
        let Some((ids, rest, line)) = done else {
            return;
        };
        let mut m = ctx.model.lock().unwrap();
        let names = m.display.names;
        let added = ids.iter().filter_map(|id| m.users.get(id));
        let added = added
            .map(|u| crate::channels::person_row(u, None, names, None))
            .collect();
        m.channels.many = Some(PeopleMany {
            seq: ask.seq,
            added,
            rest,
            line,
        });
        drop(m);
        ctx.publish();
    });
    ctx.model.lock().unwrap().channels.many_run = Some(run.abort_handle());
}

/// Ends the lookup under way, if any: one runs at a time, and none once its picker closed.
pub(super) fn stop<S>(ctx: &Ctx<S>) {
    if let Some(run) = ctx.model.lock().unwrap().channels.many_run.take() {
        run.abort();
    }
}

/// Ids to pick, what stays in the field and the line; `None` when signed out.
type Done = Option<(Vec<String>, String, String)>;

async fn list<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, ask: &AddMany, text: &str) -> Done {
    super::channels::load_known(ctx);
    let (users, emails, me) = {
        let m = ctx.model.lock().unwrap();
        let known = m.channels.known.as_ref().map_or(&[][..], |k| &k.1[..]);
        let mut users: HashMap<String, UserRecord> =
            known.iter().map(|u| (u.id.clone(), u.clone())).collect();
        users.extend(m.users.values().map(|u| (u.id.clone(), u.clone())));
        // The profiles read this run are the emails held.
        let emails: HashMap<String, String> = (m.full_profile.known.iter())
            .filter_map(|(id, k)| Some((k.profile.email.as_ref()?.to_lowercase(), id.clone())))
            .collect();
        (users, emails, m.self_id.clone())
    };
    let mut found = Vec::new();
    // Once a lookup fails for another reason than "no such person", no more are asked.
    let mut broken = false;
    for entry in list_entries(text) {
        let one = if !is_email(&entry) {
            find_name(users.values(), &entry, me.as_deref())
        } else if let Some(id) = emails.get(&entry.to_lowercase()) {
            Found::One(id.clone())
        } else if broken {
            Found::Unchecked
        } else {
            // One at a time; the client waits out Retry-After.
            match ctx.source.lookup_by_email(&entry).await {
                Ok(u) if u.deleted || u.is_bot || Some(&u.id) == me.as_ref() => Found::Nobody,
                Ok(u) => {
                    let id = u.id.clone();
                    match ctx.add_listed_users(vec![user_record(u)]) {
                        Ok(()) => Found::One(id),
                        Err(_) => Found::Unchecked,
                    }
                }
                Err(slack_api::Error::Slack { code }) if code == "users_not_found" => Found::Nobody,
                Err(slack_api::Error::InvalidAuth) => {
                    ctx.fail(slack_api::Error::InvalidAuth.into());
                    return None;
                }
                Err(_) => {
                    broken = true;
                    Found::Unchecked
                }
            }
        };
        found.push((entry, one));
    }
    let members = all_members(ctx, &ask.conversation).await;
    load(ctx, &mut found, me.as_deref());
    let out = sort_found(found, &ask.picked, &members);
    Some((out.add, out.rest.join(", "), out.line))
}

/// Loads the people found, so each gets a pill: one the app cannot load stays in the field.
fn load<S>(ctx: &Ctx<S>, found: &mut [(String, Found)], me: Option<&str>) {
    let ids = found.iter().filter_map(|(_, f)| match f {
        Found::One(id) => Some(id.clone()),
        _ => None,
    });
    // A cache that cannot be read leaves them unloaded, which is said below.
    let _ = ctx.known_users(ids.collect());
    let m = ctx.model.lock().unwrap();
    for (_, found) in found {
        let Found::One(id) = found else { continue };
        match m.users.get(id) {
            None => *found = Found::Unchecked,
            Some(u) if u.deleted || u.is_bot || Some(u.id.as_str()) == me => *found = Found::Nobody,
            Some(_) => {}
        }
    }
}

fn held_members<S>(ctx: &Ctx<S>, conversation: &str) -> Vec<String> {
    let m = ctx.model.lock().unwrap();
    let facts = m.details.facts.get(conversation);
    facts.and_then(|f| f.members.clone()).unwrap_or_default()
}

/// Everyone in the channel: what is held when it is whole, else read again.
async fn all_members<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    conversation: &str,
) -> Vec<String> {
    let held = held_members(ctx, conversation);
    let whole = {
        let m = ctx.model.lock().unwrap();
        let facts = m.details.facts.get(conversation);
        facts.is_some_and(|f| f.complete_at.is_some())
    };
    if whole || changes(ctx, conversation) > 0 {
        return held;
    }
    let read = fetch_members(ctx, conversation, PAGES).await;
    let ids = read.ok().and_then(|(found, _)| member_ids(ctx, found).ok());
    ids.unwrap_or(held)
}

async fn group<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, ask: &AddMany, id: &str) -> Done {
    let (handle, listed) = {
        let m = ctx.model.lock().unwrap();
        let g = m.groups.iter().find(|g| g.id == id)?;
        (g.handle.clone(), g.users.clone())
    };
    let failed = || format!("Couldn't load @{handle}. Try again.");
    let ids = match ctx.source.usergroup_users(id).await {
        Ok(ids) => ids,
        Err(slack_api::Error::InvalidAuth) => {
            ctx.fail(slack_api::Error::InvalidAuth.into());
            return None;
        }
        Err(_) if !listed.is_empty() => listed,
        Err(_) => return Some((Vec::new(), String::new(), failed())),
    };
    if ctx.know_users(ids.clone()).await.is_err() {
        return Some((Vec::new(), String::new(), failed()));
    }
    let members = all_members(ctx, &ask.conversation).await;
    let m = ctx.model.lock().unwrap();
    let me = m.self_id.as_deref();
    let people: Vec<&String> = ids
        .iter()
        .filter(|id| m.users.get(id).is_none_or(|u| !u.is_bot && !u.deleted))
        .collect();
    let already = people.iter().filter(|id| members.contains(id)).count();
    let wanted = people
        .iter()
        .filter(|id| !members.contains(id) && !ask.picked.contains(id))
        .filter(|id| Some(id.as_str()) != me);
    // One who could not be loaded gets no pill: the line counts them.
    let (add, lost): (Vec<&&String>, Vec<&&String>) =
        wanted.partition(|id| m.users.get(id).is_some());
    let mut line = group_line(&handle, people.len(), already);
    if !lost.is_empty() {
        let lost = format!("Couldn't load {} of @{handle}. Try again.", lost.len());
        line = [line, lost].join(" ").trim().to_string();
    }
    let add = add.into_iter().map(|id| (**id).clone()).collect();
    Some((add, String::new(), line))
}
