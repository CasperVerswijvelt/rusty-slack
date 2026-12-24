//! The profile popover (D12): opening it, and the one `users.info` fetch for a user the cache
//! lacks the profile fields of.
//!
//! [`crate::Command::OpenProfile`]: Opens the profile popover of `user_id` ([`ViewState::profile`]). A user the cache lacks,
//! or lacks the profile fields for, and that was not fetched this run, is fetched once with
//! `users.info`. Its Message button sends [`Command::OpenDm`], which closes the popover.

use super::serve::Ctx;
use super::{Command, user_record};
use crate::source::SlackSource;
use slack_store::UserRecord;
use std::sync::Arc;

/// The profile commands; others are not sent here.
pub(super) fn handle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, cmd: Command) {
    match cmd {
        Command::OpenProfile { user_id } => open(ctx, user_id),
        Command::CloseProfile if ctx.model.lock().unwrap().profile.take().is_some() => {
            ctx.publish();
        }
        _ => {}
    }
}

/// What a profile shows beyond the name and picture.
fn lacks_fields(u: &UserRecord) -> bool {
    u.title.is_none() && u.tz.is_none() && u.tz_offset.is_none() && u.image_192.is_none()
}

fn open<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, id: String) {
    ctx.model.lock().unwrap().profile = Some(id.clone());
    ctx.publish();
    fetch_user(ctx, &id);
}

/// Asks `users.info` once for a user the cache lacks, or lacks the profile fields of.
pub(super) fn fetch_user<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, id: &str) {
    let missing = {
        let m = ctx.model.lock().unwrap();
        m.users.get(id).is_none_or(lacks_fields)
    };
    // Fresh this run (fetched, changed live or queued): not asked again.
    if !missing || !ctx.user_refresh.claim(id) {
        return;
    }
    let (ctx, id) = (ctx.clone(), id.to_string());
    tokio::spawn(async move {
        let user = match ctx.source.user_info(&id).await {
            Ok(u) => user_record(u),
            Err(e @ slack_api::Error::InvalidAuth) => return ctx.write_failed(e, None),
            Err(_) => return,
        };
        // A live change since the call is newer than the reply.
        if ctx.user_refresh.is_live(&id) {
            return;
        }
        match ctx.update_users(vec![user]) {
            Ok(true) => ctx.publish(),
            Ok(false) => {}
            Err(e) => ctx.fail(e),
        }
    });
}
