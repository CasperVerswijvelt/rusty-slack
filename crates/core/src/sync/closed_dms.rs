//! Closed DMs and group DMs: which are closed, [`super::Command::CloseConversation`], and what
//! brings one back (a newer message, Slack listing it open, opening it here). The set is kept
//! in the cache, so a restart does not show a closed DM again for its old unread messages.

use super::channels::neighbour;
use super::full::sync_fresh;
use super::serve::{Ctx, open_recorded};
use super::users::open_dms;
use crate::model::Model;
use crate::source::SlackSource;
use crate::view::ts_num;
use slack_api::{Counts, UserBoot};
use slack_store::{ConversationKind, ConversationRecord, Store};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;
use tokio::time::Instant;

/// The cache pref that holds the closed DMs, as JSON.
const PREF: &str = "closed_dms";
/// How long after our close its echo (`im_close`, `mpim_close`) may still come.
const ECHO_WAIT: Duration = Duration::from_secs(60);

/// The closed DMs. Only this file changes it, through [`change`], which also saves it.
#[derive(Default)]
pub(crate) struct ClosedDms {
    /// The latest message ts when it was closed, by id; empty when unknown.
    at: BTreeMap<String, String>,
    /// Ids with a close or open on its way to Slack.
    sending: HashSet<String>,
    /// When our close was sent, by id, until its echo came.
    echo: HashMap<String, Instant>,
    /// Counts the changes; `changed` has each id's last one. A sync that started before an
    /// id's last change is older than it.
    generation: u64,
    changed: HashMap<String, u64>,
}

impl ClosedDms {
    pub(super) fn load(store: &Store) -> Self {
        let saved = store.pref(PREF).ok().flatten();
        ClosedDms {
            at: saved
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default(),
            ..Self::default()
        }
    }

    pub(crate) fn contains(&self, id: &str) -> bool {
        self.at.contains_key(id)
    }

    pub(crate) fn ids(&self) -> HashSet<String> {
        self.at.keys().cloned().collect()
    }

    /// The count of changes, for a sync to note as it starts.
    pub(super) fn generation(&self) -> u64 {
        self.generation
    }

    /// `id` changed after `since`, or Slack has yet to answer: a sync's lists are older.
    fn newer(&self, id: &str, since: u64) -> bool {
        self.sending.contains(id) || self.changed.get(id).is_some_and(|g| *g > since)
    }

    fn touch(&mut self, id: &str) {
        self.generation += 1;
        self.changed.insert(id.into(), self.generation);
    }

    /// Whether it was closed.
    fn show(&mut self, id: &str) -> bool {
        let was = self.at.remove(id).is_some();
        if was {
            self.touch(id);
        }
        was
    }

    /// Message `ts` came after `id` was closed.
    fn is_newer(&self, id: &str, ts: &str) -> bool {
        self.at
            .get(id)
            .is_some_and(|at| at.is_empty() || ts_num(ts) > ts_num(at))
    }
}

impl Model {
    /// Closed, and not open in the window: the sidebar has no row for it.
    pub(crate) fn closed_away(&self, id: &str) -> bool {
        self.closed.contains(id) && self.selected.as_deref() != Some(id)
    }

    /// Closes `id` with the latest message known; whether it was not closed before.
    fn close_dm(&mut self, id: &str) -> bool {
        let latest = self.convs.iter().find(|c| c.id == id);
        let shown = (self.selected.as_deref() == Some(id)).then(|| self.messages.last());
        let at = latest
            .and_then(|c| c.latest_ts.clone())
            .into_iter()
            .chain(shown.flatten().map(|m| m.ts.clone()))
            .max_by_key(|ts| ts_num(ts))
            .unwrap_or_default();
        self.closed.touch(id);
        // Its next message must not wait for the last one's sync to age.
        self.unknown_synced.remove(id);
        if self.closed.contains(id) {
            return false;
        }
        self.closed.at.insert(id.into(), at);
        true
    }
}

/// The one way to change the closed DMs: saves them when `f` changed which there are.
fn change<S, R>(ctx: &Ctx<S>, f: impl FnOnce(&mut Model) -> R) -> R {
    let mut m = ctx.model.lock().unwrap();
    let before = m.closed.at.clone();
    let r = f(&mut m);
    if m.closed.at != before {
        let json = serde_json::to_string(&m.closed.at).unwrap_or_default();
        // A cache that cannot be written only loses the change across a restart.
        let _ = ctx.store.lock().unwrap().set_pref(PREF, &json);
    }
    r
}

/// Closes DM or group DM `id` at once: its row goes and, when it was open, the next row opens.
/// Slack is told after; a refusal puts the row back with a toast.
pub(super) fn close<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, id: String) {
    let order = ctx.shared.view.lock().unwrap().sidebar_order();
    let next = change(ctx, |m| {
        let dm = |c: &ConversationRecord| c.id == id && c.kind != ConversationKind::Channel;
        if !m.convs.iter().any(dm) || m.closed_away(&id) {
            return None;
        }
        let open = m.selected.as_deref() == Some(&id) && m.views.shown.is_none();
        m.close_dm(&id);
        m.put_away(&id);
        Some(open.then(|| neighbour(&order, &id)).flatten())
    });
    let Some(next) = next else { return };
    ctx.publish();
    if let Some(next) = next {
        open_recorded(ctx, next);
    }
    send(ctx, id);
}

/// Conversation `id` opens here: when it was closed it is back, and Slack is told.
pub(crate) fn opening<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, id: &str) {
    if ctx.model.lock().unwrap().closed.contains(id) {
        change(ctx, |m| m.closed.show(id));
        send(ctx, id.into());
    }
}

/// Slack opened `id` for us (`conversations.open` answered).
pub(super) fn opened<S>(ctx: &Ctx<S>, id: &str) {
    change(ctx, |m| m.closed.show(id));
}

/// Tells Slack whether `id` is closed, unless a call for it is on its way: that one looks
/// again when it is answered.
fn send<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, id: String) {
    if ctx.model.lock().unwrap().closed.sending.insert(id.clone()) {
        tokio::spawn(settle(ctx.clone(), id));
    }
}

/// Sends the close or open of `id`, and again while it changed during the call, so Slack ends
/// with what shows here. A refused close that still stands is undone, with a toast.
async fn settle<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, id: String) {
    let mut close = ctx.model.lock().unwrap().closed.contains(&id);
    let mut on_slack = !close;
    let mut failed = None;
    while close != on_slack {
        let users = {
            let mut m = ctx.model.lock().unwrap();
            if close {
                m.closed.echo.insert(id.clone(), Instant::now());
            }
            people(&m, &id)
        };
        let answer = if close {
            ctx.source.conversations_close(&id).await
        } else if users.is_empty() {
            Ok(())
        } else {
            ctx.source.open_conversation(&users).await.map(drop)
        };
        let now = ctx.model.lock().unwrap().closed.contains(&id);
        match answer {
            Ok(()) => on_slack = close,
            Err(e) if now == close => {
                failed = Some(e);
                break;
            }
            Err(_) => {}
        }
        close = now;
    }
    let listed = change(&ctx, |m| {
        m.closed.sending.remove(&id);
        if failed.is_some() && close {
            m.closed.echo.remove(&id);
            m.closed.show(&id);
        }
        // A sync that read Slack's lists before the answer is older than it.
        m.closed.touch(&id);
        m.convs.iter().any(|c| c.id == id)
    });
    match failed {
        Some(e) if close => {
            ctx.write_failed(e, Some("Couldn't close the conversation. Try again."))
        }
        Some(e) => ctx.write_failed(e, Some("Couldn't open the conversation. Try again.")),
        // Opened from a link or a search result: a sync lists it.
        None if !close && !listed => sync_fresh(ctx).await,
        None => {}
    }
}

/// Who `conversations.open` names for `id`; empty when not known.
fn people(m: &Model, id: &str) -> Vec<String> {
    m.convs
        .iter()
        .chain(&m.window.visiting)
        .find(|c| c.id == id)
        .map(|c| c.dm_peer.iter().chain(&c.mpim_members).cloned().collect())
        .unwrap_or_default()
}

/// A message `ts` arrived in `id`: a DM closed before it shows again.
pub(crate) fn message_arrived<S>(ctx: &Ctx<S>, id: &str, ts: &str) {
    if ctx.model.lock().unwrap().closed.is_newer(id, ts) {
        change(ctx, |m| m.closed.show(id));
    }
}

/// Slack says `id` is open (`im_open`, `mpim_open`, `im_created`, `mpim_joined`); whether it
/// was closed. Not while our own close is on its way: that is newer.
pub(crate) fn opened_elsewhere<S>(ctx: &Ctx<S>, id: &str) -> bool {
    change(ctx, |m| {
        let closing = m.closed.sending.contains(id) && m.closed.contains(id);
        !closing && m.closed.show(id)
    })
}

/// Slack says `id` was closed (`im_close`, `mpim_close`); whether it was open. The echo of our
/// own close changes nothing once the DM was opened again.
pub(crate) fn closed_elsewhere<S>(ctx: &Ctx<S>, id: &str) -> bool {
    change(ctx, |m| {
        let sent = m.closed.echo.remove(id);
        let echo = sent.is_some_and(|at| at.elapsed() < ECHO_WAIT);
        if echo || m.closed.sending.contains(id) {
            return false;
        }
        m.close_dm(id)
    })
}

/// The counts have a newer message in some closed DMs: those show again (it came while the
/// live connection was down, or before this start). Returns whether the sidebar lacks one.
pub(crate) fn counts_arrived<S>(ctx: &Ctx<S>, counts: &Counts) -> bool {
    change(ctx, |m| {
        let mut lacks = false;
        for n in counts.all() {
            let Some(latest) = n.latest.as_deref().filter(|_| m.closed.contains(&n.id)) else {
                continue;
            };
            if m.closed.at[&n.id].is_empty() {
                // Not known when it was closed: from here on only a newer one counts.
                m.closed.at.insert(n.id.clone(), latest.into());
            } else if m.closed.is_newer(&n.id, latest) {
                m.closed.show(&n.id);
                lacks |= !m.convs.iter().any(|c| c.id == n.id);
            }
        }
        lacks
    })
}

/// A sync that noted `since` read Slack's lists: the DMs it lists open are no longer closed,
/// except those that changed after.
pub(super) fn synced<S>(ctx: &Ctx<S>, boot: &UserBoot, counts: &Counts, since: u64) {
    change(ctx, |m| {
        for id in open_dms(boot) {
            if !m.closed.newer(id, since) {
                m.closed.show(id);
            }
        }
    });
    counts_arrived(ctx, counts);
}

/// The DMs of `m` that came back after a sync noted `since`, which its list `convs` lacks: the
/// sidebar keeps them.
pub(super) fn reopened(
    m: &Model,
    convs: &[ConversationRecord],
    since: u64,
) -> Vec<ConversationRecord> {
    m.convs
        .iter()
        .filter(|c| c.kind != ConversationKind::Channel)
        .filter(|c| m.closed.newer(&c.id, since) && !m.closed.contains(&c.id))
        .filter(|c| !convs.iter().any(|new| new.id == c.id))
        .cloned()
        .collect()
}
