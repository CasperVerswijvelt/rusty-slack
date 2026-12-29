//! Presence: who is active or away. Subscribed over the gateway for you and the people of
//! open direct messages, never group DM members (phase 3 default 10).

use crate::model::Model;
use crate::sync::Ctx;
use crate::view::ts_num;
use slack_api::{OutFrame, OwnPresence, Presence};
use slack_store::ConversationKind;
use std::cmp::Reverse;
use std::collections::HashSet;
use tokio::sync::oneshot;

/// Most users one `presence_sub` names.
const SUB_CAP: usize = 500;

/// Who to subscribe to: you first, then the DM peers sorted by id. Over the cap the most
/// recently active DMs win. Empty while you are unknown.
pub(crate) fn wanted(m: &Model) -> Vec<String> {
    let Some(me) = m.self_id.as_deref() else {
        return Vec::new();
    };
    let mut dms: Vec<_> = m
        .convs
        .iter()
        // A DM the sidebar lacks may still be open.
        .chain(m.conversations().filter_map(|c| c.window.visiting.as_ref()))
        .filter(|c| c.kind == ConversationKind::Im)
        .filter_map(|c| Some((c.latest_ts.as_deref().map(ts_num), c.dm_peer.as_deref()?)))
        .collect();
    dms.sort_by_key(|d| Reverse(d.0));
    let mut seen = HashSet::from([me]);
    let mut peers: Vec<&str> = dms
        .into_iter()
        .map(|d| d.1)
        .filter(|p| seen.insert(p))
        .take(SUB_CAP - 1)
        .collect();
    peers.sort_unstable();
    std::iter::once(me)
        .chain(peers)
        .map(str::to_owned)
        .collect()
}

/// Sends `presence_sub` and then `presence_query` while connected when the list differs from the one this connection
/// last got. A new connection clears [`Model::presence_sub`], so it always gets one.
pub(crate) fn subscribe<S>(ctx: &Ctx<S>) {
    let ids = {
        let mut m = ctx.model.lock().unwrap();
        if !m.connected {
            return;
        }
        let ids = wanted(&m);
        if ids.is_empty() || m.presence_sub.as_ref() == Some(&ids) {
            return;
        }
        m.presence_sub = Some(ids.clone());
        ids
    };
    ctx.send_frame(OutFrame::PresenceSub { ids: ids.clone() });
    // The sub alone is not known to return the current state: ask for it.
    ctx.send_frame(OutFrame::PresenceQuery { ids });
}

/// `presence_change`: returns whether anything changed.
pub(crate) fn set(m: &mut Model, users: &[String], p: Presence) -> bool {
    let mut changed = false;
    for u in users {
        if m.self_id.as_ref() == Some(u) {
            m.own.reported = Some(p);
            m.own.reports += 1;
            changed |= show_own(m);
        } else {
            changed |= m.presence.insert(u.clone(), p) != Some(p);
        }
    }
    m.presence_gen += u64::from(changed);
    changed
}

/// Your own presence: what Slack last said, and your change on its way, which covers it.
#[derive(Default)]
pub(crate) struct Own {
    /// Away set by hand; `None` until Slack said.
    manual: Option<bool>,
    /// What Slack last reported, shown while not away by hand.
    reported: Option<Presence>,
    /// Counts `presence_change`s: an answer to an older call leaves their dot.
    reports: u64,
    /// Moves when a read starts and when `manual` changes: an older read is dropped.
    generation: u64,
    /// What you want, until Slack answered. One call at a time carries it.
    wanted: Option<bool>,
    /// Who asked for `wanted`.
    asked: Option<oneshot::Sender<slack_api::Result<()>>>,
    sending: bool,
    /// Reads in flight.
    reads: u32,
}

impl Own {
    /// Set as away by hand, as shown; `None` when unknown.
    pub fn away_by_hand(&self) -> Option<bool> {
        self.wanted.or(self.manual)
    }

    /// Away by hand, but Slack reports you active: another client may have changed it.
    fn doubtful(&self) -> bool {
        self.manual == Some(true)
            && self.wanted.is_none()
            && self.reported == Some(Presence::Active)
    }

    fn dot(&self) -> Option<Presence> {
        match (self.away_by_hand(), self.wanted) {
            (Some(true), _) => Some(Presence::Away),
            (_, Some(_)) => Some(Presence::Active),
            _ => self.reported,
        }
    }

    /// Slack has `away` as set by hand. `reports` is the count when it was asked.
    fn confirm(&mut self, away: bool, presence: Presence, reports: u64) {
        self.manual = Some(away);
        self.generation += 1;
        if self.reports == reports {
            self.reported = Some(presence);
        }
    }
}

/// Puts your dot among everyone's; returns whether it changed.
fn show_own(m: &mut Model) -> bool {
    let Some(me) = m.self_id.clone() else {
        return false;
    };
    match m.own.dot() {
        Some(p) => m.presence.insert(me, p) != Some(p),
        None => m.presence.remove(&me).is_some(),
    }
}

/// Applies `change` to your own presence; returns whether the view changed.
fn change_own(m: &mut Model, change: impl FnOnce(&mut Own)) -> bool {
    let before = m.own.away_by_hand();
    change(&mut m.own);
    let dot = show_own(m);
    m.presence_gen += u64::from(dot);
    dot || m.own.away_by_hand() != before
}

/// `manual_presence_change`: you set yourself as away or active, here or elsewhere.
pub(crate) fn set_by_hand(m: &mut Model, p: Presence) -> bool {
    change_own(m, |o| o.confirm(p == Presence::Away, p, o.reports))
}

/// What `/away` sets next: the other of by hand, or of the dot while that is unknown.
pub(crate) fn is_away(m: &Model) -> bool {
    let away = m.own.dot() == Some(Presence::Away);
    m.own.away_by_hand().unwrap_or(away)
}

/// A read or write begun: its place among the reads, the writes and the reports.
#[derive(Clone, Copy)]
pub(crate) struct Began {
    generation: u64,
    reports: u64,
}

/// Whether a report of `users` as `p` asks for a read: it has you active while away by hand. One
/// in flight looks again itself.
pub(crate) fn asks_read(m: &Model, users: &[String], p: Presence) -> bool {
    let me = m.self_id.as_ref().is_some_and(|me| users.contains(me));
    me && p == Presence::Active && m.own.doubtful() && m.own.reads == 0
}

pub(crate) fn read_began(m: &mut Model) -> Began {
    m.own.reads += 1;
    m.own.generation += 1;
    Began {
        generation: m.own.generation,
        reports: m.own.reports,
    }
}

/// `users.getPresence` answered, `None` when it failed; dropped when a newer read, write or event
/// came first. Returns whether the view changed, and whether to read again: a report during the
/// read has you active, and the answer does not.
pub(crate) fn read_done(m: &mut Model, began: Began, own: Option<OwnPresence>) -> (bool, bool) {
    m.own.reads -= 1;
    let Some(own) = own.filter(|_| m.own.generation == began.generation) else {
        return (false, false);
    };
    let changed = change_own(m, |o| {
        o.confirm(own.manual_away, own.presence, began.reports)
    });
    let again = m.own.reports != began.reports && m.own.doubtful();
    (changed, again)
}

/// You want `away`: shown from now on. The answer is of the call that carries it, or never comes
/// when a later change overtakes it. True when the caller must start sending.
pub(crate) fn want(m: &mut Model, away: bool) -> (oneshot::Receiver<slack_api::Result<()>>, bool) {
    let (tx, rx) = oneshot::channel();
    change_own(m, |o| {
        o.wanted = Some(away);
        o.asked = Some(tx);
    });
    (rx, !std::mem::replace(&mut m.own.sending, true))
}

/// What to send now; `None` when nothing is wanted any more.
pub(crate) fn next_write(m: &Model) -> Option<(bool, u64)> {
    m.own.wanted.map(|away| (away, m.own.reports))
}

/// `users.setPresence` for `away` answered. Gives who asked once nothing newer is wanted: a
/// refusal then shows what Slack last confirmed.
pub(crate) fn write_done(
    m: &mut Model,
    (away, reports): (bool, u64),
    taken: bool,
) -> Option<oneshot::Sender<slack_api::Result<()>>> {
    let mut asked = None;
    change_own(m, |o| {
        if taken {
            let p = if away {
                Presence::Away
            } else {
                Presence::Active
            };
            o.confirm(away, p, reports);
        }
        if o.wanted == Some(away) {
            o.wanted = None;
            o.sending = false;
            asked = o.asked.take();
        }
    });
    asked
}

#[cfg(test)]
mod tests {
    use super::*;
    use slack_store::ConversationRecord;

    fn dm(i: u32, latest: Option<u32>) -> ConversationRecord {
        ConversationRecord {
            id: format!("D{i:03}"),
            name: String::new(),
            kind: ConversationKind::Im,
            is_private: true,
            unread: false,
            mentions: 0,
            latest_ts: latest.map(|t| format!("{}.000100", 1_700_000_000 + t)),
            dm_peer: Some(format!("U{i:03}")),
            mpim_members: vec![],
            last_read: None,
        }
    }

    #[test]
    fn presence_sub_caps_at_500_most_recent_first() {
        let mut m = Model {
            self_id: Some("U000".into()),
            ..Model::default()
        };
        // 600 DMs, DM i last active at i; one never active; one with yourself.
        m.convs = (1..=600).map(|i| dm(i, Some(i))).collect();
        m.convs.push(dm(700, None));
        m.convs.push(dm(0, Some(1_000)));
        let ids = wanted(&m);
        assert_eq!(ids.len(), SUB_CAP);
        assert_eq!(ids[0], "U000", "you first");
        // The 499 most recent: 102 to 600, sorted by id.
        let expected: Vec<String> = (102..=600).map(|i| format!("U{i:03}")).collect();
        assert_eq!(ids[1..], expected[..]);
    }
}
