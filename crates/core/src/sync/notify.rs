//! Notification pref writes (T10a, D9): the clicked control changes at once, the write goes
//! through `users.prefs.setNotifications` (levels, keywords, temporary mute) or
//! `users.prefs.set` (`mute_sounds`), a refusal puts the control back with a toast, and a
//! success reads the prefs again.

use super::Command;
use super::serve::Ctx;
use crate::notify_prefs::{Level, NotifyPrefs, parse_keywords};
use crate::source::SlackSource;
use serde_json::{Map, Value};
use slack_api::NotifyTarget;
use std::sync::Arc;

const REFUSED: &str = "Couldn't change your notification preferences. Try again.";

/// One control's value in [`NotifyPrefs`]; applying one gives the change that undoes it.
enum Change {
    Channel(String, Option<Level>),
    TempMute(String, Option<i64>),
    Global(Level),
    Keywords(Vec<String>),
    MuteSounds(bool),
}

impl Change {
    fn apply(self, p: &mut NotifyPrefs) -> Change {
        match self {
            Change::Channel(id, level) => {
                let c = p.channels.entry(id.clone()).or_default();
                Change::Channel(id, std::mem::replace(&mut c.desktop, level))
            }
            Change::TempMute(id, until) => {
                let c = p.channels.entry(id.clone()).or_default();
                Change::TempMute(id, std::mem::replace(&mut c.temp_mute_until, until))
            }
            Change::Global(level) => Change::Global(std::mem::replace(&mut p.global, level)),
            Change::Keywords(k) => {
                let old = p.keywords.clone();
                p.set_keywords(k);
                Change::Keywords(old)
            }
            Change::MuteSounds(m) => Change::MuteSounds(std::mem::replace(&mut p.mute_sounds, m)),
        }
    }
}

/// The write that stores a [`Change`] on Slack.
enum Wire {
    /// `users.prefs.setNotifications`: name, value, target, sync.
    Notification(&'static str, String, NotifyTarget, bool),
    /// `users.prefs.set`: name, value.
    Pref(&'static str, String),
}

pub(super) fn handle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, cmd: Command) {
    let (change, wire) = match cmd {
        Command::SetMuted { channel, muted } => {
            return super::mute::set_muted(ctx, &channel, muted);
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
                Change::Channel(channel, Some(level)),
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
                ctx.toast(text, Some(undo));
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
    write(ctx, change, wire);
}

fn write<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, change: Change, wire: Wire) {
    let undo = {
        let mut m = ctx.model.lock().unwrap();
        m.notify_gen += 1;
        change.apply(&mut m.notify)
    };
    ctx.publish();
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let r = match &wire {
            Wire::Notification(name, value, target, sync) => {
                ctx.source
                    .prefs_set_notification(name, value, target, *sync)
                    .await
            }
            Wire::Pref(name, value) => ctx.source.prefs_set(name, value).await,
        };
        match r {
            Ok(()) => reread(ctx).await,
            Err(e) => {
                {
                    let mut m = ctx.model.lock().unwrap();
                    m.notify_gen += 1;
                    undo.apply(&mut m.notify);
                }
                ctx.write_failed(e, Some(REFUSED));
            }
        }
    });
}

/// Takes the notification prefs of a `users.prefs.get` answer. Returns whether anything shown
/// changed.
pub(super) fn take<S>(ctx: &Ctx<S>, prefs: &Map<String, Value>) -> bool {
    let (changed, muted) = ctx.model.lock().unwrap().take_notify_prefs(prefs);
    if muted {
        let all = ctx.model.lock().unwrap().muted_ids();
        // A cache that cannot be written only loses the mute across a restart.
        let _ = ctx.store.lock().unwrap().replace_muted(&all);
    }
    changed || muted
}

/// Reads the notification prefs again after a write (D9); a failure keeps what is shown.
pub(super) async fn reread<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>) {
    let Ok(prefs) = ctx.source.users_prefs_get(&slack_api::NOTIFY_PREFS).await else {
        return;
    };
    if take(&ctx, &prefs) {
        ctx.publish();
    }
}
