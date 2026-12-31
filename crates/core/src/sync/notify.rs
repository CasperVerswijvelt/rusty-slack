//! Notification pref writes (T10a, D9): the clicked control changes at once, the write goes
//! through `users.prefs.setNotifications` (levels, keywords, temporary mute) or
//! `users.prefs.set` (`mute_sounds`), a refusal puts the control back with a toast, and a
//! success reads the prefs again.

use super::serve::Ctx;
use super::{Command, pref_writes};
use crate::model::Change;
use crate::notify_prefs::parse_keywords;
use crate::refused_forms::{FormKey, FormText};
use crate::source::SlackSource;
use serde_json::{Map, Value};
use slack_api::NotifyTarget;
use std::sync::Arc;
use tokio::task::JoinHandle;

const REFUSED: &str = "Couldn't change your notification preferences. Try again.";

/// The write that stores a [`Change`] on Slack.
enum Wire {
    /// `users.prefs.setNotifications`: name, value, target, sync.
    Notification(&'static str, String, NotifyTarget, bool),
    /// `users.prefs.set`: name, value.
    Pref(&'static str, String),
}

impl Wire {
    async fn send<S: SlackSource>(self, ctx: Arc<Ctx<S>>) -> slack_api::Result<()> {
        match self {
            Wire::Notification(name, value, target, sync) => {
                ctx.source
                    .prefs_set_notification(name, &value, &target, sync)
                    .await
            }
            Wire::Pref(name, value) => ctx.source.prefs_set(name, &value).await,
        }
    }
}

pub(super) fn handle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, cmd: Command) {
    // What the keywords field held, kept should Slack refuse it.
    let mut typed = None;
    // What to say once Slack took it.
    let mut said = None;
    let (change, wire) = match cmd {
        Command::SetMuted { channel, muted } => {
            drop(super::mute::set_muted(ctx, &channel, muted));
            return;
        }
        Command::Unmute { channel } => {
            let (muted, temporarily) = {
                let m = ctx.model.lock().unwrap();
                let now = crate::saved::now_secs();
                let temporarily = m.notify.temp_muted_until(&channel, now).is_some();
                (m.is_muted(&channel), temporarily)
            };
            if muted {
                drop(super::mute::set_muted(ctx, &channel, false));
            }
            if temporarily {
                let mute = crate::TempMuteFor::At(0);
                handle(ctx, Command::TempMute { channel, mute });
            }
            return;
        }
        Command::SetChannelLevel { channel, level } => {
            // Mobile follows desktop unless it was set to something else (`cannot_sync`).
            let sync = ctx
                .model
                .lock()
                .unwrap()
                .notify
                .channels
                .get(&channel)
                .and_then(|c| c.mobile)
                .is_none_or(|m| m == level);
            let target = NotifyTarget::Channel(channel.clone());
            (
                Change::Level(channel, level),
                Wire::Notification("desktop", level.as_str().into(), target, sync),
            )
        }
        Command::TempMute { channel, mute } => {
            let now = crate::saved::now_secs();
            let until = {
                let m = ctx.model.lock().unwrap();
                mute.resolve(now, m.self_tz(ctx.tz()), m.dnd.schedule.as_ref())
            };
            let Some(until) = until else { return };
            if until > 0 {
                let text = ctx
                    .model
                    .lock()
                    .unwrap()
                    .temp_mute_toast(&channel, now, until);
                let undo = Command::TempMute {
                    channel: channel.clone(),
                    mute: crate::TempMuteFor::At(0),
                };
                said = Some((text, undo));
            }
            let target = NotifyTarget::Channel(channel.clone());
            let wire = Wire::Notification(
                "temp_mute_expiration_ts",
                until.max(0).to_string(),
                target,
                false,
            );
            (
                Change::TempMute(channel, Some(until).filter(|t| *t > 0)),
                wire,
            )
        }
        Command::SetGlobalLevel(level) => (
            Change::Global(level),
            Wire::Notification(
                "global_desktop",
                level.as_str().into(),
                NotifyTarget::Global,
                false,
            ),
        ),
        Command::SetKeywords { text } => {
            let attempt = (ctx.model.lock().unwrap().refused_forms).sending(&FormKey::Keywords);
            typed = Some((attempt, text.clone()));
            let keywords = parse_keywords(&text);
            let csv = keywords.join(",");
            (
                Change::Keywords(keywords),
                Wire::Notification("global_keywords", csv, NotifyTarget::Global, false),
            )
        }
        Command::SetMuteSounds(mute) => (
            Change::MuteSounds(mute),
            Wire::Pref("mute_sounds", mute.to_string()),
        ),
        _ => return,
    };
    let send = wire.send(ctx.clone());
    let task = ctx.clone();
    let call = async move {
        let r = send.await;
        if let (Err(_), Some((attempt, text))) = (&r, typed) {
            let mut m = task.model.lock().unwrap();
            (m.refused_forms).refused(&FormKey::Keywords, attempt, FormText::Text(text));
        }
        r
    };
    let written = write(ctx, change, REFUSED, call);
    let Some((text, undo)) = said else { return };
    let ctx = ctx.clone();
    tokio::spawn(async move {
        if written.await.unwrap_or(false) {
            ctx.toast(text, Some(undo));
        }
    });
}

/// Shows and sends `change` ([`pref_writes::write`]), and reads the prefs again once Slack took
/// it. The handle answers whether it did.
pub(super) fn write<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    change: Change,
    refused: &'static str,
    call: impl Future<Output = slack_api::Result<()>> + Send + 'static,
) -> JoinHandle<bool> {
    let written = pref_writes::write(ctx, change, refused, call);
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let taken = written.await;
        if taken {
            reread(ctx).await;
        }
        taken
    })
}

/// Takes the notification prefs of a `users.prefs.get` asked for at `since`
/// ([`LocalChanges::now`](crate::model::LocalChanges::now)). Returns whether anything shown
/// changed.
pub(super) fn take<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    prefs: &Map<String, Value>,
    since: u64,
) -> bool {
    let changed = ctx.model.lock().unwrap().take_prefs(prefs, since);
    if changed {
        let _ = pref_writes::store_shown(ctx);
        super::vip::name_people(ctx);
    }
    changed
}

/// Reads the notification prefs again after a write (D9); a failure keeps what is shown.
pub(super) async fn reread<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>) {
    let since = ctx.model.lock().unwrap().changes.now();
    let Ok(prefs) = ctx.source.users_prefs_get(&slack_api::NOTIFY_PREFS).await else {
        return;
    };
    if take(&ctx, &prefs, since) {
        ctx.publish();
    }
}
