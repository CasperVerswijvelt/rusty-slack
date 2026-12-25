//! The member check before a send: the list is read ahead while a mention is being written, and
//! the question's "Invite and send". The rules are in `crate::absent`.

use super::Command;
use super::details::{
    add_people, changes, fetch_members, invite_people, invite_words, member_ids, name_people,
};
use super::serve::{Ctx, SyncError};
use crate::absent::{CHECK_UP_TO, FRESH};
use crate::source::SlackSource;
use crate::{AbsentInvite, InviteState};
use slack_store::ConversationKind;
use std::sync::Arc;
use tokio::time::Instant;

/// Most pages read for the check: 200 people each.
const PAGES: usize = 5;

pub(super) fn handle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, cmd: Command) {
    match cmd {
        Command::CheckMembers {
            conversation,
            people,
        } => {
            know(ctx, people);
            check(ctx, conversation);
        }
        Command::InviteAbsent {
            conversation,
            users,
            request,
        } => invite(ctx, conversation, users, request),
        _ => {}
    }
}

/// The mentioned people, from the cache: a kept draft may name someone not shown yet.
fn know<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, people: Vec<String>) {
    let new = {
        let m = ctx.model.lock().unwrap();
        people.iter().any(|id| !m.users.contains_key(id))
    };
    if !new {
        return;
    }
    match ctx.known_users(people.into_iter().collect()) {
        Ok(_) => ctx.publish(),
        Err(e) => ctx.fail(e),
    }
}

/// Reads the list of a channel of a known size up to 500, unless it is fresh or was asked for
/// lately.
fn check<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, conversation: String) {
    {
        let mut m = ctx.model.lock().unwrap();
        let channel = |c: &slack_store::ConversationRecord| {
            c.id == conversation && c.kind == ConversationKind::Channel
        };
        if !m.convs.iter().any(channel) {
            return;
        }
        let Some(f) = m.details.facts.get_mut(&conversation) else {
            return;
        };
        let recent = |at: Option<Instant>| at.is_some_and(|at| at.elapsed() < FRESH);
        if !(1..=CHECK_UP_TO).contains(&f.count) || recent(f.complete_at) || recent(f.asked_at) {
            return;
        }
        f.asked_at = Some(Instant::now());
        f.check_failed = false;
    }
    let ctx = ctx.clone();
    tokio::spawn(async move {
        match load(&ctx, &conversation).await {
            Ok(()) => ctx.publish(),
            // Without the list the message goes at once.
            Err(SyncError::Api(e)) if !matches!(e, slack_api::Error::InvalidAuth) => {
                gave_up(&ctx, &conversation);
                ctx.publish();
            }
            Err(e) => {
                gave_up(&ctx, &conversation);
                ctx.fail(e);
            }
        }
    });
}

fn gave_up<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, conversation: &str) {
    let mut m = ctx.model.lock().unwrap();
    if let Some(f) = m.details.facts.get_mut(conversation) {
        f.check_failed = true;
    }
}

/// The ids alone: nobody is looked up for this.
async fn load<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    conversation: &str,
) -> Result<(), SyncError> {
    let before = changes(ctx, conversation);
    let (found, all) = fetch_members(ctx, conversation, PAGES).await?;
    let ids = member_ids(ctx, found)?;
    let crossed = changes(ctx, conversation) != before;
    let mut m = ctx.model.lock().unwrap();
    if crossed {
        // The next mention asks again; a send waiting for this load goes without it.
        if let Some(f) = m.details.facts.get_mut(conversation) {
            f.asked_at = None;
            f.check_failed = true;
        }
    } else if all {
        m.details.set_members(conversation, ids, true);
    } else {
        drop(m);
        gave_up(ctx, conversation);
    }
    Ok(())
}

fn set_state<S>(ctx: &Ctx<S>, request: u64, state: InviteState) {
    let mut m = ctx.model.lock().unwrap();
    if m.details.invite.request == request {
        m.details.invite.state = state;
    }
}

fn invite<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    conversation: String,
    users: Vec<String>,
    request: u64,
) {
    ctx.model.lock().unwrap().details.invite = AbsentInvite {
        request,
        state: InviteState::Inviting,
    };
    ctx.publish();
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let r = match users.is_empty() {
            true => Ok(()),
            false => invite_each(&ctx, &conversation, &users).await,
        };
        match r {
            Ok(()) => {
                set_state(&ctx, request, InviteState::Done);
                ctx.publish();
                name_people(&ctx, users).await;
            }
            Err(slack_api::Error::InvalidAuth) => ctx.fail(slack_api::Error::InvalidAuth.into()),
            Err(e) => {
                set_state(&ctx, request, InviteState::Failed(invite_words(&e).into()));
                ctx.publish();
            }
        }
    });
}

/// One call for everyone. Slack invites nobody when one is there already, so several people are
/// then invited one by one.
async fn invite_each<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    conversation: &str,
    users: &[String],
) -> slack_api::Result<()> {
    let there = |r: &slack_api::Result<()>| matches!(r, Err(slack_api::Error::Slack { code }) if code == "already_in_channel");
    let all = invite_people(ctx, conversation, users).await;
    if !there(&all) {
        return all;
    }
    if users.len() == 1 {
        add_people(ctx, conversation, users);
        return Ok(());
    }
    for user in users.chunks(1) {
        let one = invite_people(ctx, conversation, user).await;
        if there(&one) {
            add_people(ctx, conversation, user);
        } else {
            one?;
        }
    }
    Ok(())
}
