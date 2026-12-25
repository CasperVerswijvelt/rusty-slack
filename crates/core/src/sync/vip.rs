//! The VIP commands, and naming the people of the list.

use super::serve::Ctx;
use super::{Command, channels, notify};
use crate::model::{Change, Model};
use crate::realtime_messages::fetch_authors;
use crate::source::SlackSource;
use crate::vip::{ALWAYS_NOTIFY_PREF, VIP_MAX, VIP_PREF, put};
use slack_store::Store;
use std::sync::Arc;

/// What is done about VIPs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VipCommand {
    /// Makes `user` a VIP or not: shown at once, written to Slack, put back with a toast when
    /// refused. Ignored while the list is not writable ([`crate::vip_writable`]).
    Set { user: String, vip: bool },
    /// "Always allow notifications from VIPs"; kept on this computer.
    SetAlwaysNotify(bool),
    /// The pointer is over the sidebar, or a menu or drag of it is open (`true`), or neither
    /// any more. While held a read row stays in "VIP unreads". Send it on change only, and to
    /// the workspace whose sidebar it is.
    SetSidebarHeld(bool),
    /// As [`VipCommand::Set`], for the person of direct message `channel`: a sidebar row
    /// knows no user.
    SetDm { channel: String, vip: bool },
    /// The people the VIP add field offers for `query`, in [`crate::VipView::matches`].
    Search { query: String },
}

const REFUSED: &str = "Slack didn't save your VIPs, so the change was undone. Try again.";

/// The cached switch; the list comes with the other guarded values.
pub(super) fn load(store: &Store, m: &mut Model) {
    let kept = store.pref(ALWAYS_NOTIFY_PREF).ok().flatten();
    m.vip.always_notify_off = kept.is_some_and(|v| v == "false");
}

pub(super) fn handle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, cmd: Command) {
    let Command::Vip(cmd) = cmd else { return };
    match cmd {
        VipCommand::Set { user, vip } => set(ctx, user, vip),
        VipCommand::SetDm { channel, vip } => {
            let peer = {
                let m = ctx.model.lock().unwrap();
                let mut convs = m.convs.iter();
                let dm = convs.find(|c| c.id == channel);
                dm.and_then(|c| c.dm_peer.clone())
            };
            if let Some(user) = peer {
                set(ctx, user, vip);
            }
        }
        VipCommand::SetAlwaysNotify(on) => {
            ctx.model.lock().unwrap().vip.always_notify_off = !on;
            // A cache that cannot be written only loses the choice across a restart.
            let store = ctx.store.lock().unwrap();
            let _ = store.set_pref(ALWAYS_NOTIFY_PREF, &on.to_string());
            drop(store);
            ctx.publish();
        }
        VipCommand::SetSidebarHeld(held) => {
            let was = std::mem::replace(&mut ctx.model.lock().unwrap().vip.section.held, held);
            // Taking hold moves nothing.
            if was && !held {
                ctx.publish();
            }
        }
        VipCommand::Search { query } => {
            let asked = query.clone();
            channels::people(ctx, &query, true, |m, found| {
                m.vip.matches = found;
                m.vip.matches_for = asked;
            })
        }
    }
}

/// Shown at once; the whole list is written when the writes before it are answered.
fn set<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, user: String, vip: bool) {
    let full = {
        let m = ctx.model.lock().unwrap();
        let own = m.self_id.as_deref() == Some(user.as_str());
        if !m.vip.writable || own || m.vip.has(&user) == vip {
            return;
        }
        vip && m.vip.users.len() >= VIP_MAX
    };
    if full {
        let text = format!("You can have up to {VIP_MAX} VIPs.");
        return ctx.toast(text, None);
    }
    let change = Change::Vip(user.clone(), vip);
    let c = ctx.clone();
    let call = async move {
        let mut list = c.model.lock().unwrap().changes.at_slack().vip;
        put(&mut list, &user, vip);
        c.source.prefs_set(VIP_PREF, &list.join(",")).await
    };
    drop(notify::write(ctx, change, REFUSED, call));
    name_people(ctx);
}

/// Looks up the VIPs the model does not know.
pub(crate) fn name_people<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    let unknown: Vec<String> = {
        let m = ctx.model.lock().unwrap();
        let ids = m.vip.users.iter();
        ids.filter(|id| !m.users.contains_key(id))
            .cloned()
            .collect()
    };
    if !unknown.is_empty() {
        tokio::spawn(fetch_authors(ctx.clone(), unknown));
    }
}
