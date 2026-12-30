//! One guard for what is shown at once and written to Slack after. A read that Slack answered
//! before it took such a write, and that is applied after it, must not undo it.
//!
//! [`LocalChanges`] holds what Slack last said and, apart from it, the changes made here. What
//! is shown is Slack's word with the changes put over it that are on their way, or that Slack
//! took after the read we have was asked for. A refused change is only dropped: Slack's word,
//! which reads and events keep fresh meanwhile, shows again.
//!
//! A user pref joins in three steps: a field of [`Held`] with its line in [`Held::read`] and in
//! [`Model::show_held`], a [`Change`] with its line in [`Held::apply`], and its command sent
//! with `sync::pref_writes::write`. Its name goes in [`slack_api::NOTIFY_PREFS`], which boot
//! and the prefs reads carry. A list written whole (a csv) is made when its turn to be sent
//! comes, from [`LocalChanges::at_slack`]: the writes before it are in there, those after not.

use super::Model;
use crate::notify_prefs::{DndSchedule, Level, NotifyPrefs, snooze_of};
use crate::sync::SORT_PREF;
use crate::view_sidebar::Sort;
use crate::vip::{VIP_PREF, parse, put};
use serde_json::{Map, Value};
use slack_api::{DndInfo, UserBoot};
use slack_store::ConversationRecord;
use std::collections::{BTreeMap, HashMap, HashSet};

/// The pref with the levels, the keywords and the mutes made here.
pub(crate) const NOTIFICATIONS: &str = "all_notifications_prefs";
/// The legacy comma list of mutes, still merged (#14).
pub(crate) const LEGACY_MUTES: &str = "muted_channels";
/// The [`Held::muted`] key of the list the cache gives before the first sync.
const CACHED_MUTES: &str = "cache";
const MUTE_SOUNDS: &str = "mute_sounds";
/// Not a pref: what `dnd.info` and `dnd_updated` say of the pause.
const SNOOZE: &str = "snooze";

/// A change made here.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Change {
    /// Joined (true) or left. Conversations are not in [`Held`]: [`Model::keep_membership`].
    Member(String, bool),
    Mute(String, bool),
    Level(String, Level),
    /// The end of a temporary mute.
    TempMute(String, Option<i64>),
    Global(Level),
    Keywords(Vec<String>),
    MuteSounds(bool),
    Schedule(DndSchedule),
    /// The end of the pause; `None` resumes.
    Snooze(Option<i64>),
    Sort(Sort),
    /// A VIP added (true) or removed.
    Vip(String, bool),
}

impl Change {
    /// Whether `newer` holds for every pref [`Held::apply`] would put this over. Never for a
    /// change that older reads ask about by its time (joins, leaves and the pause).
    fn confirmed(&self, newer: impl Fn(&str) -> bool) -> bool {
        match self {
            Change::Member(..) | Change::Snooze(_) => false,
            Change::Mute(_, true)
            | Change::Level(..)
            | Change::TempMute(..)
            | Change::Global(_)
            | Change::Keywords(_) => newer(NOTIFICATIONS),
            Change::Mute(_, false) => newer(NOTIFICATIONS) && newer(LEGACY_MUTES),
            Change::MuteSounds(_) => newer(MUTE_SOUNDS),
            Change::Schedule(s) => s.to_prefs().keys().all(|name| newer(name)),
            Change::Sort(_) => newer(SORT_PREF),
            Change::Vip(..) => newer(VIP_PREF),
        }
    }
}

/// The values the changes are about.
#[derive(Debug, Clone, Default)]
pub(crate) struct Held {
    notify: NotifyPrefs,
    /// By the pref that lists them.
    pub muted: BTreeMap<String, HashSet<String>>,
    schedule: Option<DndSchedule>,
    /// Its end, and whether it has none.
    snooze: (Option<i64>, bool),
    sort: Sort,
    pub vip: Vec<String>,
}

impl Held {
    /// Takes pref `name`. Returns whether it is one of these and was readable.
    fn read(&mut self, name: &str, value: &Value) -> bool {
        let mut read = self.notify.apply(name, value);
        if let Some(ids) = slack_api::muted_in_pref(name, value) {
            self.muted.insert(name.into(), ids.into_iter().collect());
            read = true;
        }
        let mut schedule = self.schedule.clone().unwrap_or_default();
        if schedule.apply(name, value) {
            self.schedule = Some(schedule);
            read = true;
        }
        if name == SORT_PREF
            && let Some(sort) = value.as_str()
        {
            self.sort = Sort::from_pref(sort);
            read = true;
        }
        if name == VIP_PREF
            && let Some(csv) = value.as_str()
        {
            self.vip = parse(csv);
            read = true;
        }
        read
    }

    /// Puts `change` over the prefs that `over` says are older than it.
    fn apply(&mut self, change: &Change, over: impl Fn(&str) -> bool) {
        match change {
            Change::Mute(id, true) if over(NOTIFICATIONS) => {
                let list = self.muted.entry(NOTIFICATIONS.into()).or_default();
                list.insert(id.clone());
            }
            Change::Mute(id, false) => {
                for (_, ids) in self.muted.iter_mut().filter(|(name, _)| over(name)) {
                    ids.remove(id);
                }
            }
            Change::Level(id, level) if over(NOTIFICATIONS) => {
                self.notify.channels.entry(id.clone()).or_default().desktop = Some(*level);
            }
            Change::TempMute(id, until) if over(NOTIFICATIONS) => {
                let channel = self.notify.channels.entry(id.clone()).or_default();
                channel.temp_mute_until = *until;
            }
            Change::Global(level) if over(NOTIFICATIONS) => self.notify.global = *level,
            Change::Keywords(k) if over(NOTIFICATIONS) => self.notify.set_keywords(k.clone()),
            Change::MuteSounds(mute) if over(MUTE_SOUNDS) => self.notify.mute_sounds = *mute,
            Change::Schedule(s) => {
                for (name, value) in s.to_prefs().iter().filter(|(name, _)| over(name)) {
                    self.read(name, value);
                }
            }
            Change::Snooze(until) if over(SNOOZE) => self.snooze = (*until, false),
            Change::Sort(sort) if over(SORT_PREF) => self.sort = *sort,
            Change::Vip(user, vip) if over(VIP_PREF) => put(&mut self.vip, user, *vip),
            _ => {}
        }
    }
}

struct Made {
    id: u64,
    change: Change,
    /// When Slack took it; `None` while it is on its way.
    taken: Option<u64>,
    /// A later change of the same mute was made while this one was on its way.
    overtaken: bool,
}

#[derive(Default)]
pub(crate) struct LocalChanges {
    /// Slack's word, without the changes in `made`.
    slack: Held,
    /// When each pref of `slack` was asked for, or heard in an event.
    since: HashMap<String, u64>,
    /// When a boot without a mute list emptied it. Older reads are dropped as by `since`, but
    /// the boot did not carry the pref: only an unmute is confirmed by it.
    emptied: HashMap<String, u64>,
    /// In the order made, which is the order they are sent in, but for a mute that waits out a
    /// rate limit: later changes pass it, and one of the same mute overtakes it. Kept once
    /// taken, until a read asked for later confirms it.
    made: Vec<Made>,
    clock: u64,
}

impl LocalChanges {
    /// The time, new at each call. Taken before a read is asked for, or as an event comes.
    pub fn now(&mut self) -> u64 {
        self.clock += 1;
        self.clock
    }

    /// `change` is on its way until [`LocalChanges::settle`] with the id this returns.
    pub fn begin(&mut self, change: Change) -> u64 {
        let id = self.now();
        self.push(id, change, None);
        id
    }

    /// Whether a later change of the mute that change `id` is about was made.
    pub fn overtaken(&self, id: u64) -> bool {
        self.made.iter().any(|m| m.id == id && m.overtaken)
    }

    /// Slack answered change `id`: it took it, or refused it.
    pub fn settle(&mut self, id: u64, taken: bool) {
        let now = self.now();
        self.made.retain(|m| taken || m.id != id);
        if let Some(m) = self.made.iter_mut().find(|m| m.id == id) {
            m.taken = Some(now);
        }
    }

    /// An event said that a conversation was joined or left.
    pub fn heard_member(&mut self, channel: &str, joined: bool) {
        let now = self.now();
        self.push(now, Change::Member(channel.into(), joined), Some(now));
    }

    fn push(&mut self, id: u64, change: Change, taken: Option<u64>) {
        // The last word on a membership is the only one.
        if let Change::Member(channel, _) = &change {
            let same = |c: &Change| matches!(c, Change::Member(id, _) if id == channel);
            self.made.retain(|m| !same(&m.change));
        }
        if let Change::Mute(channel, _) = &change {
            let same = |c: &Change| matches!(c, Change::Mute(id, _) if id == channel);
            for m in &mut self.made {
                m.overtaken |= m.taken.is_none() && same(&m.change);
            }
        }
        self.made.push(Made {
            id,
            change,
            taken,
            overtaken: false,
        });
    }

    /// The changes a read asked for at `since` may not know, oldest first.
    pub fn newer(&self, since: u64) -> impl Iterator<Item = &Change> {
        let newer = move |m: &&Made| m.taken.is_none_or(|at| at > since);
        self.made.iter().filter(newer).map(|m| &m.change)
    }

    /// Whether `channel` was joined (true) or left after a read asked for at `since`.
    pub fn member_since(&self, channel: &str, since: u64) -> Option<bool> {
        self.newer(since).find_map(|c| match c {
            Change::Member(id, joined) if id == channel => Some(*joined),
            _ => None,
        })
    }

    /// Whether a pause or resume is newer than a read asked for at `since`.
    pub fn newer_snooze(&self, since: u64) -> bool {
        self.newer(since).any(|c| matches!(c, Change::Snooze(_)))
    }

    /// Whether what we have of pref `name` is newer than a read asked for at `since`.
    fn knows_newer(&self, name: &str, since: u64) -> bool {
        let newer = |at: &HashMap<String, u64>| at.get(name).is_some_and(|at| *at > since);
        newer(&self.since) || newer(&self.emptied)
    }

    fn read(&mut self, name: &str, value: &Value, since: u64) {
        if !self.knows_newer(name, since) && self.slack.read(name, value) {
            self.since.insert(name.into(), since);
        }
    }

    /// Drops the changes that a read asked for after Slack took them has confirmed.
    /// A pref's time only grows, so such a change would never be put over it again.
    fn forget(&mut self) {
        // The cache's mutes are older than every change, until a boot replaces them.
        let cached = self.slack.muted.contains_key(CACHED_MUTES);
        let (since, emptied) = (&self.since, &self.emptied);
        self.made.retain(|m| {
            let Some(at) = m.taken else { return true };
            let unmute = matches!(m.change, Change::Mute(_, false));
            let newer = |name: &str| {
                let after = |of: &HashMap<String, u64>| of.get(name).is_some_and(|t| *t > at);
                after(since) || (unmute && after(emptied))
            };
            (unmute && cached) || !m.change.confirmed(newer)
        });
    }

    fn with(&self, on_their_way: bool) -> Held {
        let mut held = self.slack.clone();
        for m in &self.made {
            // One overtaken before Slack took it is not drawn: the later one may be confirmed
            // and forgotten while this one still waits.
            let over = m.overtaken && m.taken.is_none();
            if (on_their_way && !over) || m.taken.is_some() {
                let since = |name: &str| self.since.get(name).copied().unwrap_or(0);
                held.apply(&m.change, |name| m.taken.is_none_or(|at| at > since(name)));
            }
        }
        held
    }

    /// What Slack has, as far as known: without the changes on their way.
    pub fn at_slack(&self) -> Held {
        self.with(false)
    }
}

impl Model {
    /// Shows what the cache has, until Slack is read.
    pub(crate) fn start_changes(&mut self, muted: Vec<String>, sort: Sort, vips: &str) {
        let slack = &mut self.changes.slack;
        slack.vip = parse(vips);
        slack.muted = BTreeMap::from([(CACHED_MUTES.into(), muted.into_iter().collect())]);
        slack.sort = sort;
        self.show_held();
    }

    /// Shows `change`, on its way to Slack; its id for [`Model::settle_change`].
    pub(crate) fn change(&mut self, change: Change) -> u64 {
        let id = self.changes.begin(change);
        self.show_held();
        id
    }

    pub(crate) fn settle_change(&mut self, id: u64, taken: bool) {
        self.changes.settle(id, taken);
        self.show_held();
    }

    /// Takes the prefs of a `users.prefs.get` asked for at `since`, or of an event now.
    /// Returns whether anything shown changed.
    pub(crate) fn take_prefs(&mut self, prefs: &Map<String, Value>, since: u64) -> bool {
        for (name, value) in prefs {
            self.changes.read(name, value, since);
        }
        self.show_held()
    }

    /// Takes the prefs of a boot asked for at `since`; its mute lists are whole.
    pub(crate) fn take_boot_prefs(&mut self, boot: &UserBoot, since: u64) {
        let c = &mut self.changes;
        for (name, value) in &boot.notify_prefs {
            c.read(name, value, since);
        }
        if let Some(sort) = &boot.channel_sort {
            c.read(SORT_PREF, &sort.as_str().into(), since);
        }
        // Sent, but in no shape known: the mutes we have stay.
        let unreadable =
            |name: &str| boot.notify_prefs.contains_key(name) && !boot.muted.contains_key(name);
        let lists = [NOTIFICATIONS, LEGACY_MUTES];
        for name in lists {
            if !c.knows_newer(name, since) && !unreadable(name) {
                let ids = boot.muted.get(name).cloned();
                let dated = match ids {
                    Some(_) => &mut c.since,
                    None => &mut c.emptied,
                };
                dated.insert(name.into(), since);
                let ids = ids.unwrap_or_default().into_iter().collect();
                c.slack.muted.insert(name.into(), ids);
            }
        }
        if !lists.into_iter().any(unreadable) {
            c.slack.muted.remove(CACHED_MUTES);
        }
        self.show_held();
    }

    /// Takes the pause of a `dnd.info` asked for at `since`, or of an event or answer now.
    pub(crate) fn take_snooze(&mut self, info: &DndInfo, since: u64) {
        if !self.changes.knows_newer(SNOOZE, since) {
            self.changes.slack.snooze = snooze_of(info);
            self.changes.since.insert(SNOOZE.into(), since);
        }
        self.show_held();
    }

    fn show_held(&mut self) -> bool {
        self.changes.forget();
        let held = self.changes.with(true);
        let snooze = (self.dnd.snooze_until, self.dnd.snooze_indefinite);
        let changed = held.notify != self.notify
            || held.muted != self.muted
            || held.schedule != self.dnd.schedule
            || held.snooze != snooze
            || held.sort != self.layout.sort
            || held.vip != self.vip.users;
        self.notify = held.notify;
        self.muted = held.muted;
        self.dnd.schedule = held.schedule;
        (self.dnd.snooze_until, self.dnd.snooze_indefinite) = held.snooze;
        self.layout.sort = held.sort;
        self.vip.users = held.vip;
        changed
    }

    /// `listed`, as a sync begun at `since` read it, with the joins, leaves and changes to
    /// private made after.
    pub(crate) fn keep_membership(&self, listed: &mut Vec<ConversationRecord>, since: u64) {
        let newer: HashMap<&str, bool> = (self.changes.newer(since))
            .filter_map(|c| match c {
                Change::Member(id, joined) => Some((id.as_str(), *joined)),
                _ => None,
            })
            .collect();
        let known: HashSet<String> = listed.iter().map(|c| c.id.clone()).collect();
        let joined = (self.convs.iter())
            .filter(|c| !known.contains(&c.id) && newer.get(c.id.as_str()) == Some(&true));
        listed.extend(joined.cloned());
        listed.retain(|c| newer.get(c.id.as_str()) != Some(&false));
        for c in listed {
            c.is_private = self.private_since(&c.id, since).unwrap_or(c.is_private);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sort(c: &mut LocalChanges, value: &str, since: u64) {
        c.read(SORT_PREF, &value.into(), since);
        c.forget();
    }

    #[test]
    fn a_newer_read_ends_a_change_and_a_stale_one_cannot_undo_it() {
        let mut c = LocalChanges::default();
        let id = c.begin(Change::Sort(Sort::from_pref("alpha")));
        let stale = c.now();
        // Still on its way: no read can have confirmed it.
        let during = c.now();
        sort(&mut c, "recent", during);
        assert_eq!(c.made.len(), 1);
        c.settle(id, true);
        // Asked for before Slack took it.
        sort(&mut c, "recent", stale);
        assert_eq!(c.made.len(), 1);
        assert_eq!(c.with(true).sort, Sort::from_pref("alpha"));
        let newer = c.now();
        sort(&mut c, "alpha", newer);
        assert!(c.made.is_empty());
        sort(&mut c, "recent", stale);
        assert_eq!(c.with(true).sort, Sort::from_pref("alpha"));
    }

    #[test]
    fn an_unmute_is_kept_until_both_lists_are_newer() {
        let mut c = LocalChanges::default();
        let id = c.begin(Change::Mute("C1".into(), false));
        c.settle(id, true);
        let newer = c.now();
        c.read(LEGACY_MUTES, &"".into(), newer);
        c.forget();
        assert_eq!(c.made.len(), 1);
        c.read(NOTIFICATIONS, &"{}".into(), newer);
        c.forget();
        assert!(c.made.is_empty());
    }

    #[test]
    fn a_mute_list_that_cannot_be_read_keeps_the_mutes() {
        let mut m = Model::default();
        m.start_changes(vec!["C1".into()], Sort::from_pref("alpha"), "");
        let muted = |m: &Model, id: &str| m.muted.values().any(|ids| ids.contains(id));
        let mut take = |list: Value| {
            let boot = serde_json::json!({
                "self": { "id": "U1", "name": "a", "prefs": { LEGACY_MUTES: list } },
                "team": { "id": "T1" }, "channels": [],
            });
            let since = m.changes.now();
            m.take_boot_prefs(&serde_json::from_value(boot).unwrap(), since);
            (muted(&m, "C1"), muted(&m, "C2"))
        };
        assert_eq!(take(7.into()), (true, false), "from the cache");
        assert_eq!(take("C2".into()), (false, true));
        assert_eq!(take(7.into()), (false, true), "from the last boot");
        assert_eq!(take("".into()), (false, false));
    }

    #[test]
    fn a_boot_without_a_mute_list_still_dates_it() {
        let boot = serde_json::json!({
            "self": { "id": "U1", "name": "a" },
            "team": { "id": "T1", "name": "t", "domain": "d" },
            "channels": [],
        });
        let boot: UserBoot = serde_json::from_value(boot).unwrap();
        let mut m = Model::default();
        let stale = m.changes.now();
        let id = m.change(Change::Mute("C1".into(), false));
        m.settle_change(id, true);
        let newer = m.changes.now();
        m.take_boot_prefs(&boot, newer);
        assert!(m.changes.made.is_empty());
        let old = serde_json::json!({ LEGACY_MUTES: "C1" });
        m.take_prefs(old.as_object().unwrap(), stale);
        assert!(!m.muted.values().any(|ids| ids.contains("C1")));
    }

    #[test]
    fn a_boot_without_the_notification_pref_confirms_no_change_of_it() {
        let boot = serde_json::json!({
            "self": { "id": "U1", "name": "a" },
            "team": { "id": "T1", "name": "t", "domain": "d" },
            "channels": [],
        });
        let boot: UserBoot = serde_json::from_value(boot).unwrap();
        let mut m = Model::default();
        for change in [
            Change::Level("C1".into(), Level::Everything),
            Change::Global(Level::Everything),
            Change::Keywords(vec!["ship".into()]),
            Change::Mute("C2".into(), true),
        ] {
            let id = m.change(change);
            m.settle_change(id, true);
        }
        let newer = m.changes.now();
        m.take_boot_prefs(&boot, newer);
        assert_eq!(m.notify.channels["C1"].desktop, Some(Level::Everything));
        assert_eq!(m.notify.global, Level::Everything);
        assert_eq!(m.notify.keywords, ["ship"]);
        assert!(m.muted.values().any(|ids| ids.contains("C2")));
        assert_eq!(m.changes.made.len(), 4);
        let now = m.changes.now();
        let read = serde_json::json!({ NOTIFICATIONS: {} });
        m.take_prefs(read.as_object().unwrap(), now);
        assert!(m.changes.made.is_empty());
    }
}
