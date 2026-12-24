//! Your status (D8): written at once and put back with a toast when Slack refuses it; and the
//! one timer that hides statuses as they end (D10).
//!
//! [`crate::Command::SetStatus`]: Sets your status (D8), at once, then on Slack; a refusal puts the old one back with a
//! toast. `emoji` is a name with or without colons (`calendar`); text without an emoji gets
//! `:speech_balloon:`, text is cut to 100 characters, empty text and emoji clear the status.
//! `clear` is counted from now in your zone ([`crate::status::expiration`]).

use super::Command;
use super::serve::Ctx;
use crate::emoji_names::{send_name, text_names};
use crate::saved::now_secs;
use crate::source::SlackSource;
use crate::status::{ClearAfter, expiration_in, wire};
use slack_store::UserRecord;
use std::sync::Arc;
use std::time::Duration;
use tokio::task::JoinHandle;

/// The status commands; others are not sent here.
pub(super) fn handle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, cmd: Command) {
    match cmd {
        Command::SetStatus { text, emoji, clear } => drop(set(ctx, &text, &emoji, clear)),
        Command::ClearStatus => drop(set(ctx, "", "", ClearAfter::Never)),
        _ => {}
    }
}

/// Sets the status, empty to clear it. The handle answers whether Slack took it; `None` when
/// nothing was sent.
pub(super) fn set<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    text: &str,
    emoji: &str,
    clear: ClearAfter,
) -> Option<JoinHandle<bool>> {
    let custom = ctx.model.lock().unwrap().emoji.clone();
    let (text, emoji) = wire(
        &text_names(text, &custom),
        &send_name(emoji.trim().trim_matches(':'), &custom),
    );
    let clearing = text.is_empty() && emoji.is_empty();
    let prev = {
        let m = ctx.model.lock().unwrap();
        let me = m.self_id.as_deref()?;
        m.users.get(me).cloned()
    };
    let at = now_secs();
    let expiration = match (&prev, clearing) {
        (_, true) => 0,
        (Some(p), _) => expiration_in(clear, p.tz.as_deref(), p.tz_offset, ctx.tz, at),
        (None, _) => expiration_in(clear, None, None, ctx.tz, at),
    };
    let next = prev.as_ref().map(|p| UserRecord {
        status_text: Some(text.clone()),
        status_emoji: Some(emoji.clone()),
        status_expiration: Some(expiration),
        ..p.clone()
    });
    if let Some(n) = &next {
        put(ctx, n.clone());
    }
    let failed = if clearing {
        "Could not clear the status."
    } else {
        "Could not set the status."
    };
    let ctx = ctx.clone();
    Some(tokio::spawn(async move {
        let Err(e) = ctx
            .source
            .users_profile_set_status(&text, &emoji, expiration)
            .await
        else {
            return true;
        };
        // Put back unless a live event changed the user since.
        if let (Some(prev), Some(next)) = (prev, next) {
            let unchanged = ctx.model.lock().unwrap().users.get(&next.id) == Some(&next);
            if unchanged {
                put(&ctx, prev);
            }
        }
        ctx.write_failed(e, Some(failed));
        false
    }))
}

fn put<S>(ctx: &Arc<Ctx<S>>, user: UserRecord) {
    match ctx.add_users(vec![user]) {
        Ok(()) => ctx.publish(),
        Err(e) => ctx.fail(e),
    }
}

/// Runs until the core is dropped: at the soonest end of any status, builds rows and the
/// sidebar again without it (one timer; a change of users sets it anew).
pub(super) async fn watch_expiry<S: Send + Sync + 'static>(ctx: Arc<Ctx<S>>) {
    loop {
        let now = now_secs();
        let next = ctx.model.lock().unwrap().users.next_expiry(now);
        let Some(end) = next else {
            ctx.status_wake.notified().await;
            continue;
        };
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs((end - now) as u64)) => {
                ctx.model.lock().unwrap().users.expired += 1;
                ctx.publish();
            }
            _ = ctx.status_wake.notified() => {}
        }
    }
}
