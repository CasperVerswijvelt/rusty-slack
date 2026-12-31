//! The "Clean up your channel list" commands: the dialog's data, and leaving or muting what
//! was confirmed, one channel after another. Signing out, [`CleanupCommand::Stop`] or quitting
//! ends it; what was not sent yet stays as it was. A switch of workspace stops it too, and the
//! one switched to is told how far it got.

use super::serve::Ctx;
use super::{Command, channels, notify, pref_writes};
use crate::cleanup::{CleanupAction, CleanupProgress, named};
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
    /// Says how far a run of the workspace just left got before its [`CleanupCommand::Stop`].
    Stopped(CleanupProgress),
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
            m.cleanup.progress = None;
            drop(m);
            ctx.cleanup_stopped.notify_waiters();
            ctx.publish();
        }
        CleanupCommand::Stopped(progress) => ctx.toast(progress.stopped_line(), None),
        CleanupCommand::Apply {
            team,
            action,
            channels,
        } => {
            let run = {
                let mut m = ctx.model.lock().unwrap();
                if m.cleanup.progress.is_some() || m.team_key() != team {
                    return;
                }
                m.cleanup.progress = Some(CleanupProgress {
                    action,
                    done: 0,
                    total: channels.len(),
                });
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

/// Counts run `run`'s channels changed or on their way up or down, and shows it.
fn count<S: SlackSource + 'static>(ctx: &Ctx<S>, run: u64, by: isize) {
    {
        let mut m = ctx.model.lock().unwrap();
        let ours = m.cleanup.run == run;
        let Some(progress) = m.cleanup.progress.as_mut().filter(|_| ours) else {
            return;
        };
        progress.done = progress.done.saturating_add_signed(by);
    }
    ctx.publish();
}

/// Sleeps `time`, or until run `run` is stopped.
async fn wait<S>(ctx: &Ctx<S>, run: u64, time: Duration) {
    let mut woken = std::pin::pin!(ctx.cleanup_stopped.notified());
    // Listening before the look, so that no stop falls between them.
    woken.as_mut().enable();
    if !stopped(ctx, run) {
        let _ = tokio::time::timeout(time, woken).await;
    }
}

/// `call`, again after each rate limit's `Retry-After`, until the run stops.
pub(super) async fn patiently<S: SlackSource + 'static, T, F>(
    ctx: &Ctx<S>,
    run: u64,
    mut call: impl FnMut() -> F,
) -> slack_api::Result<T>
where
    F: Future<Output = slack_api::Result<T>>,
{
    loop {
        match call().await {
            Err(slack_api::Error::RateLimited { retry_after }) => {
                count(ctx, run, -1);
                wait(ctx, run, retry_after.max(SPACING)).await;
                if stopped(ctx, run) {
                    return Err(slack_api::Error::RateLimited { retry_after });
                }
                count(ctx, run, 1);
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
        let Some(name) = name else {
            count(&ctx, run, 1);
            continue;
        };
        if sent {
            tokio::time::sleep(SPACING).await;
        }
        if stopped(&ctx, run) {
            break;
        }
        sent = true;
        count(&ctx, run, 1);
        let took = match action {
            CleanupAction::Leave => match channels::leave_in_run(&ctx, channel, run) {
                Some(call) => call.await.unwrap_or(false),
                None => true,
            },
            CleanupAction::Mute => mute(&ctx, run, channel).await,
        };
        if !took && !stopped(&ctx, run) {
            count(&ctx, run, -1);
            failed.push(name);
        }
    }
    if action == CleanupAction::Mute && sent && !stopped(&ctx, run) {
        notify::reread(ctx.clone()).await;
    }
    {
        let mut m = ctx.model.lock().unwrap();
        if m.cleanup.run == run {
            m.cleanup.progress = None;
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

/// Mutes `channel`, quiet about a refusal: the run says it once. A rate limit is waited out
/// with the writes free, so a change of yours goes meanwhile, and one of this mute wins.
async fn mute<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, run: u64, channel: String) -> bool {
    let change = Change::Mute(channel.clone(), true);
    pref_writes::show(ctx, change, None, move |ctx, id| async move {
        let target = NotifyTarget::Channel(channel);
        let (c, target) = (&ctx, &target);
        let answer = patiently(c, run, || {
            pref_writes::in_turn(c, async move {
                if c.model.lock().unwrap().changes.overtaken(id) {
                    return Ok(false);
                }
                let call = c
                    .source
                    .prefs_set_notification("muted", "true", target, false);
                call.await.map(|()| true)
            })
        })
        .await;
        // One overtaken is dropped: it was not sent, and yours is what shows.
        let taken = matches!(answer, Ok(true));
        c.model.lock().unwrap().settle_change(id, taken);
        answer.map(drop)
    })
    .await
}
