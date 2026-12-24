//! The full profile's calls: reading a profile and the team's fields, and saving your own.
//!
//! [`crate::Command::OpenFullProfile`] closes the popover, the details and the thread, shows what is known
//! and reads the profile again when it is older than [`FRESH`], changed since or failed. The
//! team's fields are read once per run. Bots are shown from the user cache.

use super::Command;
use super::serve::Ctx;
use crate::profile::edit::{NOT_SAVED, NOT_TAKEN, SaveState, UNSURE, save_error};
use crate::profile::full::{Known, Open, ids};
use crate::source::SlackSource;
use slack_api::{Error, FieldKind, FullProfile, ProfileChange};
use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;
use tokio::time::Instant;

/// How long a profile read counts as current.
const FRESH: Duration = Duration::from_secs(60);

/// The full profile commands; others are not sent here.
pub(super) fn handle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, cmd: Command) {
    match cmd {
        Command::OpenFullProfile { user_id } => open(ctx, user_id),
        Command::CloseFullProfile => {
            let was = ctx.model.lock().unwrap().full_profile.open.take();
            if was.is_some() {
                ctx.publish();
            }
        }
        Command::SaveProfile(form) => save(ctx, form),
        _ => {}
    }
}

fn open<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, id: String) {
    let (read, team) = {
        let mut m = ctx.model.lock().unwrap();
        m.profile = None;
        m.details.open = None;
        // It takes the thread's place, also that of one still on its way.
        m.thread = None;
        m.thread_seq += 1;
        m.window.thread_highlight = None;
        let app = m.is_app(&id);
        let state = &mut m.full_profile;
        let failed = state
            .open
            .as_ref()
            .is_some_and(|o| o.user_id == id && o.profile_failed);
        if !state.is_open(&id) && state.save != SaveState::Saving {
            state.save = SaveState::Idle;
        }
        state.open = Some(Open {
            user_id: id.clone(),
            profile_failed: false,
            team_failed: false,
        });
        let old = state
            .known
            .get(&id)
            .is_none_or(|k| k.stale || k.read.elapsed() >= FRESH);
        let read = !app && (failed || old) && state.loading.insert(id.clone());
        let team = !app && state.team.is_none() && !state.team_loading;
        state.team_loading |= team;
        (read, team)
    };
    ctx.publish();
    super::profile::fetch_user(ctx, &id);
    if read {
        tokio::spawn(read_profile(ctx.clone(), id));
    } else {
        name_people(ctx);
    }
    if team {
        tokio::spawn(read_team(ctx.clone()));
    }
}

/// Signed out: an answer still on its way is not kept.
fn gone<S>(ctx: &Ctx<S>) -> bool {
    ctx.shared.signed_out.load(Ordering::SeqCst)
}

/// Reads the profile of `id`, which the caller put in `loading`.
async fn read_profile<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, id: String) {
    let answer = loop {
        ctx.model.lock().unwrap().full_profile.changed.remove(&id);
        let answer = ctx.source.profile_get(&id).await;
        if gone(&ctx) {
            return;
        }
        // Changed while the call ran: the answer may be older.
        if !ctx.model.lock().unwrap().full_profile.changed.contains(&id) {
            break answer;
        }
    };
    ctx.model.lock().unwrap().full_profile.loading.remove(&id);
    match answer {
        Ok(p) => keep(&ctx, &id, p),
        Err(e @ Error::InvalidAuth) => return ctx.write_failed(e, None),
        Err(_) => {
            let mut m = ctx.model.lock().unwrap();
            if let Some(o) = m.full_profile.open.as_mut().filter(|o| o.user_id == id) {
                o.profile_failed = true;
            }
        }
    }
    ctx.publish();
    name_people(&ctx);
}

async fn read_team<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>) {
    let answer = ctx.source.team_profile().await;
    if gone(&ctx) {
        return;
    }
    {
        let mut m = ctx.model.lock().unwrap();
        let state = &mut m.full_profile;
        state.team_loading = false;
        match answer {
            Ok(team) => state.team = Some(team),
            Err(Error::InvalidAuth) => {
                drop(m);
                return ctx.write_failed(Error::InvalidAuth, None);
            }
            Err(_) => {
                if let Some(o) = state.open.as_mut() {
                    o.team_failed = true;
                }
            }
        }
    }
    ctx.publish();
    name_people(&ctx);
}

/// Holds the profile of `id`, and puts its names and title in the user record. Contact data
/// stays here.
fn keep<S>(ctx: &Ctx<S>, id: &str, p: FullProfile) {
    let user = ctx.model.lock().unwrap().users.get(id).cloned();
    if let Some(mut user) = user.filter(|_| p.real_name.is_some()) {
        user.real_name = p.real_name.clone().unwrap_or_default();
        user.display_name = p.display_name.clone().unwrap_or_default();
        // A cleared title is left out of the answer.
        user.title = p
            .title
            .clone()
            .or_else(|| user.title.map(|_| String::new()));
        if let Err(e) = ctx.update_users(vec![user]) {
            return ctx.fail(e);
        }
    }
    let known = Known {
        profile: p,
        read: Instant::now(),
        stale: false,
    };
    let mut m = ctx.model.lock().unwrap();
    m.full_profile.known.insert(id.into(), known);
}

/// Loads the people the open profile's `user` fields name.
fn name_people<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    let named: BTreeSet<String> = {
        let m = ctx.model.lock().unwrap();
        let state = &m.full_profile;
        let open = state.open.as_ref();
        let known = open.and_then(|o| state.known.get(&o.user_id));
        let Some((known, team)) = known.zip(state.team.as_ref()) else {
            return;
        };
        team.fields
            .iter()
            .filter(|f| f.kind == FieldKind::User && !f.is_hidden)
            .filter_map(|f| known.profile.fields.get(&f.id))
            .flat_map(|v| ids(&v.value).map(str::to_string))
            .collect()
    };
    if named.is_empty() {
        return;
    }
    let unknown = match ctx.known_users(named) {
        Ok(unknown) => unknown,
        Err(e) => return ctx.fail(e),
    };
    ctx.publish();
    if unknown.is_empty() {
        return;
    }
    let ctx = ctx.clone();
    tokio::spawn(async move {
        match super::fetch_users(&ctx.source, unknown).await {
            Ok(users) if !gone(&ctx) => match ctx.add_users(users) {
                Ok(()) => ctx.publish(),
                Err(e) => ctx.fail(e),
            },
            Ok(_) => {}
            Err(e) => ctx.write_failed(e, None),
        }
    });
}

/// `user_change` of `id`: what is held is old, and an open view reads it again. A form
/// already open keeps what it started from.
pub(crate) fn changed<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, id: &str) {
    {
        let mut m = ctx.model.lock().unwrap();
        let app = m.is_app(id);
        let state = &mut m.full_profile;
        if let Some(k) = state.known.get_mut(id) {
            k.stale = true;
        }
        if state.loading.contains(id) {
            state.changed.insert(id.into());
            return;
        }
        if app || !state.is_open(id) {
            return;
        }
        state.loading.insert(id.into());
    }
    tokio::spawn(read_profile(ctx.clone(), id.into()));
}

fn save<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, mut form: crate::ProfileEdit) {
    form.allow_custom(ctx.source.fields_editable());
    let change = {
        let mut m = ctx.model.lock().unwrap();
        let mine = m.self_id.as_deref() == Some(form.user_id.as_str());
        let state = &mut m.full_profile;
        if !mine || state.save == SaveState::Saving {
            return;
        }
        state.save_seq += 1;
        // Closed just before: the form still waits for an answer.
        if !state.is_open(&form.user_id) {
            state.answer_save(SaveState::Failed(NOT_SAVED.into()));
            drop(m);
            return ctx.publish();
        }
        let change = form.diff();
        let (next, send) = match form.check().into_iter().next() {
            Some((_, words)) => (SaveState::Failed(words), None),
            None if change == ProfileChange::default() => (SaveState::Saved, None),
            None => (SaveState::Saving, Some(change)),
        };
        match next {
            SaveState::Saving => state.save = next,
            answered => state.answer_save(answered),
        }
        send
    };
    ctx.publish();
    let Some(change) = change else { return };
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let answer = ctx.source.profile_set(&change).await;
        let id = form.user_id.clone();
        // The answer never came: what Slack holds now tells.
        let (answer, lost) = match answer {
            Err(e) if e.may_have_run() => (ctx.source.profile_get(&id).await, true),
            answer => (answer, false),
        };
        if gone(&ctx) {
            return;
        }
        let next = match answer {
            Ok(p) => {
                let next = if form.not_taken(&change, &p) {
                    SaveState::Failed(NOT_TAKEN.into())
                } else {
                    SaveState::Saved
                };
                // Newer than a `users.info` or a profile read still on its way.
                ctx.user_refresh.changed_live(&id);
                keep(&ctx, &id, p);
                let mut m = ctx.model.lock().unwrap();
                if m.full_profile.loading.contains(&id) {
                    m.full_profile.changed.insert(id.clone());
                }
                next
            }
            Err(e @ Error::InvalidAuth) => return ctx.write_failed(e, None),
            Err(_) if lost => SaveState::Failed(UNSURE.into()),
            Err(e) => {
                if matches!(&e, Error::Slack { code } if code == "partial_profile_set_failed") {
                    changed(&ctx, &id);
                }
                SaveState::Failed(save_error(&e).into())
            }
        };
        ctx.model.lock().unwrap().full_profile.answer_save(next);
        ctx.publish();
    });
}
