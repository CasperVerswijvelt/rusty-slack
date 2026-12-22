//! Muting a conversation: shown at once, written with `users.prefs.setNotifications`, put back
//! with a toast when Slack refuses it, the prefs read again after. The notification model
//! (T10a) calls [`set_muted`] too.

use super::serve::Ctx;
use crate::source::SlackSource;
use slack_api::NotifyTarget;
use std::collections::BTreeSet;
use std::sync::Arc;
use tokio::task::JoinHandle;

/// The pref list a mute made here goes into.
const LIST: &str = "all_notifications_prefs";
/// The legacy comma list, still merged (#14).
const LEGACY: &str = "muted_channels";

/// Mutes or unmutes `channel`: the sidebar and notifications follow at once. An unmute of a
/// channel the legacy `muted_channels` lists also writes that list without it
/// (`users.prefs.set`), so the merge cannot keep it muted. The handle answers whether Slack
/// took it.
pub(crate) fn set_muted<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: &str,
    muted: bool,
) -> JoinHandle<bool> {
    let (before, legacy) = {
        let mut m = ctx.model.lock().unwrap();
        let before = lists_with(&m.muted, channel);
        let legacy = (!muted && before.iter().any(|l| l == LEGACY)).then(|| {
            let rest: BTreeSet<&String> =
                m.muted[LEGACY].iter().filter(|id| *id != channel).collect();
            rest.into_iter().cloned().collect::<Vec<_>>().join(",")
        });
        put(
            &mut m,
            channel,
            &[LIST.to_string()]
                .into_iter()
                .filter(|_| muted)
                .collect::<Vec<_>>(),
        );
        (before, legacy)
    };
    persist(ctx);
    ctx.publish();
    let ctx = ctx.clone();
    let channel = channel.to_string();
    tokio::spawn(async move {
        let value = if muted { "true" } else { "false" };
        let target = NotifyTarget::Channel(channel.clone());
        let mut r = ctx
            .source
            .prefs_set_notification("muted", value, &target, false)
            .await;
        if let (Ok(()), Some(list)) = (&r, &legacy) {
            r = ctx.source.prefs_set(LEGACY, list).await;
        }
        let Err(e) = r else {
            super::notify::reread(ctx).await;
            return true;
        };
        put(&mut ctx.model.lock().unwrap(), &channel, &before);
        persist(&ctx);
        ctx.write_failed(e, Some("Couldn't change the mute. Try again."));
        false
    })
}

/// The pref lists that hold `channel`.
fn lists_with(
    muted: &std::collections::BTreeMap<String, std::collections::HashSet<String>>,
    channel: &str,
) -> Vec<String> {
    muted
        .iter()
        .filter(|(_, ids)| ids.contains(channel))
        .map(|(name, _)| name.clone())
        .collect()
}

/// Makes `channel` a member of exactly the lists `names`.
fn put(m: &mut crate::model::Model, channel: &str, names: &[String]) {
    for ids in m.muted.values_mut() {
        ids.remove(channel);
    }
    for name in names.iter().collect::<BTreeSet<_>>() {
        m.muted
            .entry(name.clone())
            .or_default()
            .insert(channel.to_string());
    }
    m.mute_gen += 1;
}

pub(super) fn persist<S>(ctx: &Ctx<S>) {
    let all = ctx.model.lock().unwrap().muted_ids();
    // A cache that cannot be written only loses the mute across a restart.
    let _ = ctx.store.lock().unwrap().replace_muted(&all);
}
