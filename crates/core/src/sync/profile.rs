//! The profile popover (D12): opening it, and the lookup of a user the cache lacks the profile
//! fields of.
//!
//! [`crate::Command::OpenProfile`]: Opens the profile popover of `user_id` ([`ViewState::profile`]). A user the cache lacks,
//! or lacks the profile fields for, and that was not fetched this run, is fetched once with
//! `users.info`. Its Message button sends [`Command::OpenDm`], which closes the popover.

use super::Command;
use super::serve::Ctx;
use crate::source::SlackSource;
use crate::user_lookup::Want;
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

/// Asks for a user the cache lacks, or lacks the profile fields of. Someone answered for this
/// run has no more to show.
pub(super) fn fetch_user<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, id: &str) {
    let missing = {
        let m = ctx.model.lock().unwrap();
        let fresh = || ctx.user_lookup.is_fresh(id);
        (m.users.get(id)).is_none_or(|u| lacks_fields(u) && !fresh())
    };
    if missing {
        ctx.user_lookup.ask([id.to_string()], Want::Now);
    }
}
