//! Presence: who is active or away. Subscribed over the gateway for you and the people of
//! open direct messages, never group DM members (phase 3 default 10).

use crate::model::Model;
use crate::sync::Ctx;
use crate::view::ts_num;
use slack_api::{OutFrame, Presence};
use slack_store::ConversationKind;
use std::cmp::Reverse;
use std::collections::HashSet;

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
        changed |= m.presence.insert(u.clone(), p) != Some(p);
    }
    m.presence_gen += u64::from(changed);
    changed
}

/// `manual_presence_change`: your own presence.
pub(crate) fn set_self(m: &mut Model, p: Presence) -> bool {
    match m.self_id.clone() {
        Some(me) => set(m, &[me], p),
        None => false,
    }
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
