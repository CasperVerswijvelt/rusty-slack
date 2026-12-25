//! Muting a conversation: shown at once, written with `users.prefs.setNotifications`, put back
//! with a toast when Slack refuses it, the prefs read again after. The notification model
//! (T10a) calls [`set_muted`] too.

use super::serve::Ctx;
use crate::model::{Change, LEGACY_MUTES};
use crate::source::SlackSource;
use slack_api::NotifyTarget;
use std::collections::BTreeSet;
use std::sync::Arc;
use tokio::task::JoinHandle;

/// Mutes or unmutes `channel`: the sidebar and notifications follow at once. An unmute of a
/// channel the legacy `muted_channels` lists also writes that list without it
/// (`users.prefs.set`), so the merge cannot keep it muted. The handle answers whether Slack
/// took it.
pub(crate) fn set_muted<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: &str,
    muted: bool,
) -> JoinHandle<bool> {
    let (c, id) = (ctx.clone(), channel.to_string());
    let call = async move {
        let legacy = (!muted).then(|| legacy_without(&c, &id)).flatten();
        let target = NotifyTarget::Channel(id);
        let value = if muted { "true" } else { "false" };
        c.source
            .prefs_set_notification("muted", value, &target, false)
            .await?;
        match legacy {
            Some(list) => c.source.prefs_set(LEGACY_MUTES, &list).await,
            None => Ok(()),
        }
    };
    let change = Change::Mute(channel.to_string(), muted);
    let refused = "Couldn't change the mute. Try again.";
    super::notify::write(ctx, change, refused, call)
}

/// The legacy list without `channel`; `None` when it is not in there.
fn legacy_without<S>(ctx: &Ctx<S>, channel: &str) -> Option<String> {
    let slack = ctx.model.lock().unwrap().changes.at_slack();
    let list = slack.muted.get(LEGACY_MUTES)?;
    list.contains(channel).then(|| {
        let rest: BTreeSet<&str> = list.iter().map(String::as_str).collect();
        let rest: Vec<&str> = rest.into_iter().filter(|id| *id != channel).collect();
        rest.join(",")
    })
}
