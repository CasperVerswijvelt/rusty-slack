//! The sidebar's "VIP unreads": which rows leave their section for it, and for how long.

use crate::view::{ChannelKind, ChannelRow, SidebarSection, ts_key, ts_num};
use crate::view_sidebar::{SectionKind, Show, Sort};
use crate::vip::Vips;
use slack_store::ConversationRecord;
use std::cell::LazyCell;
use std::cmp::Reverse;
use std::collections::HashMap;

/// The id of the section.
pub(crate) const VIP_SECTION: &str = "vip_unreads";

/// How many mentions are kept, one per author and conversation.
const SEEN_KEPT: usize = 1024;

/// The section a lifted row belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RealSection {
    pub id: String,
    pub kind: SectionKind,
}

impl ChannelRow {
    /// The id and kind of the section this row belongs to, drawn in `drawn`.
    pub fn real_section<'a>(&'a self, drawn: &'a SidebarSection) -> (&'a str, SectionKind) {
        match &self.lifted_from {
            Some(real) => (&real.id, real.kind),
            None => (&drawn.id, drawn.kind),
        }
    }
}

/// An author's newest unread mention or group DM message in a conversation.
#[derive(Debug)]
pub(crate) struct Seen {
    user: String,
    ts: String,
}

/// What the section remembers between two views.
#[derive(Debug, Default)]
pub(crate) struct VipSection {
    /// By conversation. Slack's counts do not say who wrote, so only what arrived live.
    seen: HashMap<String, Vec<Seen>>,
    /// The sidebar is held: no row leaves the section for being read.
    pub held: bool,
    /// The rows of the last view, each with the VIP that put it there.
    shown: HashMap<String, String>,
    /// The open conversation of the last view.
    open: Option<String>,
    /// The open conversation was in the section when it opened.
    open_stays: bool,
}

impl VipSection {
    pub fn saw(&mut self, channel: &str, user: &str, ts: &str) {
        let of_channel = self.seen.entry(channel.into()).or_default();
        match of_channel.iter_mut().find(|s| s.user == user) {
            Some(s) if ts_num(&s.ts) > ts_num(ts) => return,
            Some(s) => s.ts = ts.into(),
            None => of_channel.push(Seen {
                user: user.into(),
                ts: ts.into(),
            }),
        }
        if self.seen.values().map(Vec::len).sum::<usize>() > SEEN_KEPT {
            let all = self.seen.values().flatten();
            if let Some(oldest) = all.map(|s| &s.ts).min_by_key(|ts| ts_num(ts)).cloned() {
                self.forget(|_, s| s.ts == oldest);
            }
        }
    }

    /// Message `ts` was deleted. Whether it was one kept.
    pub fn deleted(&mut self, channel: &str, ts: &str) -> bool {
        self.forget(|c, s| c == channel && s.ts == ts)
    }

    /// Drops what `gone` picks. Whether it picked any.
    fn forget(&mut self, gone: impl Fn(&str, &Seen) -> bool) -> bool {
        let mut any = false;
        self.seen.retain(|channel, of_channel| {
            of_channel.retain(|s| {
                let drop = gone(channel, s);
                any |= drop;
                !drop
            });
            !of_channel.is_empty()
        });
        any
    }
}

impl Vips {
    /// Moves the VIP rows out of their sections into a first one, newest activity first.
    /// Runs after the sections are built, so an emptied one stays as it was.
    pub(crate) fn lift(
        &mut self,
        sections: &mut Vec<SidebarSection>,
        convs: &[ConversationRecord],
        selected: Option<&str>,
    ) {
        // Built only if a row is looked at or a seen message checked.
        let convs = LazyCell::new(|| {
            let by_id = convs.iter().map(|c| (c.id.as_str(), c));
            by_id.collect::<HashMap<&str, &ConversationRecord>>()
        });
        self.section.forget(|id, seen| {
            !convs.get(id).is_some_and(|c| {
                let read = c.last_read.as_deref();
                (c.unread || c.mentions > 0) && read.is_none_or(|r| ts_num(r) < ts_num(&seen.ts))
            })
        });
        if self.section.open.as_deref() != selected {
            self.section.open_stays =
                selected.is_some_and(|id| self.section.shown.contains_key(id));
            self.section.open = selected.map(Into::into);
        }
        if self.users.is_empty() {
            self.section.shown.clear();
            return;
        }
        let mut shown = HashMap::new();
        let mut rows = Vec::new();
        for s in sections.iter_mut() {
            for mut r in std::mem::take(&mut s.rows) {
                let peer = convs.get(r.id.as_str()).and_then(|c| c.dm_peer.as_deref());
                let Some(vip) = self.lifts(&r, peer, selected) else {
                    s.rows.push(r);
                    continue;
                };
                // Also one that enters while open: it stays once read, as one opened from here.
                self.section.open_stays |= selected == Some(r.id.as_str());
                shown.insert(r.id.clone(), vip);
                r.lifted_from = Some(RealSection {
                    id: s.id.clone(),
                    kind: s.kind,
                });
                r.out_of_sight = false;
                rows.push(r);
            }
        }
        self.section.shown = shown;
        if rows.is_empty() {
            return;
        }
        let latest = |id: &str| convs.get(id).map(|c| ts_key(&c.latest_ts));
        rows.sort_by_key(|r| Reverse(latest(&r.id)));
        sections.insert(0, section(rows));
    }

    /// The VIP that has `r` in the section.
    fn lifts(&self, r: &ChannelRow, peer: Option<&str>, selected: Option<&str>) -> Option<String> {
        let vip = |user: &&str| self.has(user);
        let id = r.id.as_str();
        let unread = !r.muted && (r.unread || r.mentions > 0);
        let fresh = match r.kind {
            ChannelKind::Im => peer,
            _ => (self.section.seen.get(id))
                .and_then(|all| all.iter().find(|s| self.has(&s.user)))
                .map(|s| s.user.as_str()),
        };
        let kept = self.section.held || (self.section.open_stays && selected == Some(id));
        fresh
            .filter(|_| unread)
            .filter(vip)
            .or_else(|| {
                let was = self.section.shown.get(id).map(String::as_str);
                was.filter(|_| kept).filter(vip)
            })
            .map(Into::into)
    }
}

pub(crate) fn section(rows: Vec<ChannelRow>) -> SidebarSection {
    SidebarSection {
        title: "VIP unreads".into(),
        rows,
        id: VIP_SECTION.into(),
        kind: SectionKind::Vip,
        collapsed: false,
        show: None,
        effective_show: Show::All,
        can_rename: false,
        can_delete: false,
        emoji: None,
        sort: None,
        effective_sort: Sort::Recent,
        can_move_up: false,
        can_move_down: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use slack_store::ConversationKind;

    #[test]
    fn without_vips_read_messages_are_still_forgotten() {
        let conv = |id: &str, unread| ConversationRecord {
            id: id.into(),
            name: id.into(),
            kind: ConversationKind::Channel,
            is_private: false,
            unread,
            mentions: 0,
            latest_ts: None,
            dm_peer: None,
            mpim_members: Vec::new(),
            last_read: None,
        };
        let mut vips = Vips::default();
        vips.section.saw("C1", "U1", "1.000100");
        vips.section.saw("C2", "U1", "2.000100");
        vips.section.shown.insert("C1".into(), "U1".into());
        let convs = [conv("C1", true), conv("C2", false)];
        vips.lift(&mut Vec::new(), &convs, Some("C1"));
        assert_eq!(vips.section.seen.keys().collect::<Vec<_>>(), ["C1"]);
        assert!(vips.section.shown.is_empty());
        assert!(vips.section.open_stays);
    }
}
