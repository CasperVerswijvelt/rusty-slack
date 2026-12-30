//! The "Clean up your channel list" commands: the dialog's data, and leaving or muting what
//! was confirmed, one channel after another. Signing out, [`CleanupCommand::Stop`] or quitting
//! ends it; what was not sent yet stays as it was.

use super::serve::Ctx;
use super::{Command, channels, notify, pref_writes};
use crate::cleanup::{CleanupAction, named};
use crate::demo;
use crate::model::Change;
use crate::source::SlackSource;
use slack_api::NotifyTarget;
use std::sync::Arc;
use std::time::Duration;

/// The pace of the calls, as for mark all read.
const SPACING: Duration = super::read_marks::MARK_ALL_SPACING;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CleanupCommand {
    /// The dialog opened: [`crate::ViewState::cleanup`] follows until [`CleanupCommand::Close`].
    Open,
    Close,
    /// Leaves or mutes the channels a confirm named, in workspace `team`.
    Apply {
        team: String,
        action: CleanupAction,
        channels: Vec<String>,
    },
    /// No more of the channels of an [`CleanupCommand::Apply`] are sent.
    Stop,
}

pub(super) fn handle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, cmd: Command) {
    let Command::Cleanup(cmd) = cmd else { return };
    match cmd {
        CleanupCommand::Open => {
            demo::cleanup::seed(ctx);
            let opened = {
                let store = ctx.store.lock().unwrap();
                store.loaded(store.recent_times())
            };
            ctx.model.lock().unwrap().cleanup.opened = Some(opened.into_iter().collect());
            ctx.publish();
        }
        CleanupCommand::Close => {
            ctx.model.lock().unwrap().cleanup.opened = None;
            ctx.publish();
        }
        CleanupCommand::Stop => {
            let mut m = ctx.model.lock().unwrap();
            m.cleanup.run += 1;
            m.cleanup.running = false;
            drop(m);
            ctx.publish();
        }
        CleanupCommand::Apply {
            team,
            action,
            channels,
        } => {
            let run = {
                let mut m = ctx.model.lock().unwrap();
                if m.cleanup.running || m.team_key() != team {
                    return;
                }
                m.cleanup.running = true;
                m.cleanup.run += 1;
                m.cleanup.run
            };
            ctx.publish();
            tokio::spawn(apply(ctx.clone(), run, action, channels));
        }
    }
}

/// Whether run `run` is over before its end.
fn stopped<S>(ctx: &Ctx<S>, run: u64) -> bool {
    let over = *ctx.stop.borrow() || ctx.signed_out();
    over || ctx.model.lock().unwrap().cleanup.run != run
}

/// `call`, again after each rate limit's `Retry-After`, until the run stops.
pub(super) async fn patiently<S, F>(
    ctx: &Ctx<S>,
    run: u64,
    mut call: impl FnMut() -> F,
) -> slack_api::Result<()>
where
    F: Future<Output = slack_api::Result<()>>,
{
    loop {
        match call().await {
            Err(slack_api::Error::RateLimited { retry_after }) => {
                tokio::time::sleep(retry_after.max(SPACING)).await;
                if stopped(ctx, run) {
                    return Err(slack_api::Error::RateLimited { retry_after });
                }
            }
            r => return r,
        }
    }
}

async fn apply<S: SlackSource + 'static>(
    ctx: Arc<Ctx<S>>,
    run: u64,
    action: CleanupAction,
    channels: Vec<String>,
) {
    let mut failed = Vec::new();
    let mut sent = false;
    for channel in channels {
        // One gone or muted since the confirm needs no call.
        let name = {
            let m = ctx.model.lock().unwrap();
            let done = action == CleanupAction::Mute && m.is_muted(&channel);
            let conv = m.convs.iter().find(|c| c.id == channel);
            conv.filter(|_| !done).map(|c| c.name.clone())
        };
        let Some(name) = name else { continue };
        if sent {
            tokio::time::sleep(SPACING).await;
        }
        if stopped(&ctx, run) {
            break;
        }
        sent = true;
        let took = match action {
            CleanupAction::Leave => match channels::leave_in_run(&ctx, channel, run) {
                Some(call) => call.await.unwrap_or(false),
                None => true,
            },
            CleanupAction::Mute => mute(&ctx, run, channel).await,
        };
        if !took && !stopped(&ctx, run) {
            failed.push(name);
        }
    }
    if action == CleanupAction::Mute && sent && !stopped(&ctx, run) {
        notify::reread(ctx.clone()).await;
    }
    {
        let mut m = ctx.model.lock().unwrap();
        if m.cleanup.run == run {
            m.cleanup.running = false;
        }
    }
    if !failed.is_empty() {
        let verb = match action {
            CleanupAction::Leave => "leave",
            CleanupAction::Mute => "mute",
        };
        let names: Vec<&str> = failed.iter().map(String::as_str).collect();
        ctx.toast(
            format!("Couldn't {verb} {}. Try again.", named(&names)),
            None,
        );
    }
    ctx.publish();
}

/// Mutes `channel`, quiet about a refusal: the run says it once.
async fn mute<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, run: u64, channel: String) -> bool {
    let change = Change::Mute(channel.clone(), true);
    let id = ctx.model.lock().unwrap().change(change);
    let _ = pref_writes::store_shown(ctx);
    ctx.publish();
    let target = NotifyTarget::Channel(channel);
    let call = patiently(ctx, run, || {
        ctx.source
            .prefs_set_notification("muted", "true", &target, false)
    });
    let Err(e) = pref_writes::send(ctx, id, call).await else {
        return true;
    };
    let _ = pref_writes::store_shown(ctx);
    ctx.write_failed(e, None);
    false
}
