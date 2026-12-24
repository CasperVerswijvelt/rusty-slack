//! The group dialog's loads: the member list when the group came without all of it, and the
//! members' names, [`NAMES`] at a time.

use super::Command;
use super::ac::refresh_groups;
use super::serve::Ctx;
use super::users::fetch_users;
use crate::groups::OpenGroup;
use crate::source::SlackSource;
use std::collections::HashSet;
use std::sync::Arc;

/// Most unknown members looked up at once.
const NAMES: usize = 50;

pub(super) fn handle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, cmd: Command) {
    match cmd {
        Command::OpenGroup { id } => open(ctx, id),
        Command::CloseGroup if ctx.model.lock().unwrap().group.take().is_some() => {
            ctx.publish();
        }
        Command::MoreGroupMembers => {
            let Some(seq) = ctx.model.lock().unwrap().group.as_ref().map(|o| o.seq) else {
                return;
            };
            tokio::spawn(name_some(ctx.clone(), seq));
        }
        _ => {}
    }
}

fn open<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, id: String) {
    let seq = {
        let mut m = ctx.model.lock().unwrap();
        m.group_seq += 1;
        let seq = m.group_seq;
        m.group = Some(OpenGroup {
            id,
            seq,
            loading: true,
            failed: false,
            unlisted: false,
            fetched: None,
            asked: HashSet::new(),
        });
        seq
    };
    ctx.publish();
    tokio::spawn(load(ctx.clone(), seq));
}

/// The id of the group of opening `seq`, while it is the one shown.
fn shown<S>(ctx: &Ctx<S>, seq: u64) -> Option<String> {
    let m = ctx.model.lock().unwrap();
    let o = m.group.as_ref().filter(|o| o.seq == seq)?;
    Some(o.id.clone())
}

/// Changes the dialog of opening `seq`, if it still shows.
fn set<S>(ctx: &Ctx<S>, seq: u64, f: impl FnOnce(&mut OpenGroup)) {
    let mut m = ctx.model.lock().unwrap();
    if let Some(o) = m.group.as_mut().filter(|o| o.seq == seq) {
        f(o);
    }
}

async fn load<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, seq: u64) {
    let Some(id) = shown(&ctx, seq) else { return };
    // How many of the members the group came with, and how many it has.
    let held = |ctx: &Ctx<S>| {
        let m = ctx.model.lock().unwrap();
        let g = m.groups.iter().find(|g| g.id == id)?;
        Some((g.users.len(), g.user_count as usize))
    };
    if held(&ctx).is_none() && !refresh_groups(ctx.clone()).await {
        set(&ctx, seq, |o| o.unlisted = true);
    }
    if held(&ctx).is_some_and(|(with, count)| with == 0 || with < count) {
        match ctx.source.usergroup_users(&id).await {
            Ok(ids) => set(&ctx, seq, |o| o.fetched = Some(ids)),
            Err(e @ slack_api::Error::InvalidAuth) => return ctx.fail(e.into()),
            Err(_) => set(&ctx, seq, |o| o.failed = true),
        }
    }
    name_some(ctx, seq).await;
}

/// Looks up the next members without a name; the cached ones show without a call.
async fn name_some<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, seq: u64) {
    if shown(&ctx, seq).is_none() {
        return;
    }
    let ids = ctx.model.lock().unwrap().group_ids().to_vec();
    let missing = match ctx.known_users(ids.into_iter().collect()) {
        Ok(missing) => missing,
        Err(e) => return ctx.fail(e),
    };
    let mut next = Vec::new();
    set(&ctx, seq, |o| {
        next = (missing.into_iter())
            .filter(|id| !o.asked.contains(id))
            .take(NAMES)
            .collect();
        o.asked.extend(next.iter().cloned());
        o.loading = false;
    });
    ctx.publish();
    if next.is_empty() {
        return;
    }
    let looked_up = async { ctx.add_users(fetch_users(&ctx.source, next).await?) };
    match looked_up.await {
        Ok(()) => ctx.publish(),
        Err(e) => ctx.fail(e),
    }
}
