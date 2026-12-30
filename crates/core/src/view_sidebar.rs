//! The sidebar: Slack's sections in list order, rows by the sort pref, collapse (D1 to D6).

use crate::media::MediaKey;
use crate::mrkdwn::NameLookup;
use crate::section_rules::{all_sections, section_key, step};
use crate::view::{ChannelKind, ChannelRow, SidebarSection, conversation_name, is_general, ts_key};
use slack_api::is_custom_group_name;
use slack_store::{ConversationKind, ConversationRecord, SectionRecord};
use std::collections::{BTreeMap, HashMap, HashSet};

/// How rows inside a section are ordered: Slack's `channel_sort` pref (D3).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    Alphabetical,
    /// Newest activity first.
    Recent,
}

impl Sort {
    /// `default` and anything unknown read as alphabetical; `recent`, `priority` and
    /// `recent_dms` as recent activity.
    pub fn from_pref(value: &str) -> Sort {
        match value {
            "recent" | "priority" | "recent_dms" => Sort::Recent,
            _ => Sort::Alphabetical,
        }
    }

    /// The `channel_sort` value to write.
    pub fn pref(self) -> &'static str {
        match self {
            Sort::Alphabetical => "default",
            Sort::Recent => "recent",
        }
    }
}

/// Which conversations the sidebar, or one section of it, draws.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Show {
    #[default]
    All,
    /// Those [`draws_unread`] marks.
    Unreads,
    /// Those with a badge; an unread DM or group DM counts.
    Mentions,
    /// Without those [`ACTIVE_FOR_SECS`] quiet.
    Active,
}

/// How long after its last activity a conversation counts as active: 30 days.
const ACTIVE_FOR_SECS: i64 = 30 * 86_400;

impl Show {
    /// The value the cache keeps.
    pub(crate) fn pref(self) -> &'static str {
        match self {
            Show::All => "all",
            Show::Unreads => "unreads",
            Show::Mentions => "mentions",
            Show::Active => "active",
        }
    }

    pub(crate) fn from_pref(value: &str) -> Option<Show> {
        [Show::All, Show::Unreads, Show::Mentions, Show::Active]
            .into_iter()
            .find(|s| s.pref() == value)
    }
}

/// Unread for the sidebar, bold or with a badge: unread and not muted, or mentioned.
pub(crate) fn draws_unread(unread: bool, muted: bool, mentions: u32) -> bool {
    (unread && !muted) || mentions > 0
}

/// Whether row `r` of a section is not drawn: a collapsed section keeps only the unread ones,
/// `show` only those that match it, and `hide_muted` drops muted ones without a mention. The
/// open conversation is always drawn. `now` (unix seconds) is what [`Show::Active`] counts
/// from.
pub fn out_of_sight(
    r: &ChannelRow,
    selected: Option<&str>,
    collapsed: bool,
    show: Show,
    hide_muted: bool,
    now: i64,
) -> bool {
    if selected == Some(&*r.id) {
        return false;
    }
    let unread = draws_unread(r.unread, r.muted, r.mentions);
    let matches = match show {
        Show::All => true,
        Show::Unreads => unread,
        Show::Mentions => r.mentions > 0 || (unread && !r.kind.is_channel()),
        Show::Active => {
            unread
                || r.starred
                || r.has_draft
                || r.last_activity.is_none_or(|at| now - at <= ACTIVE_FOR_SECS)
        }
    };
    !matches || (collapsed && !unread) || (hide_muted && r.muted && r.mentions == 0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SectionKind {
    /// "VIP unreads", made here: rows lifted out of their sections
    /// ([`ChannelRow::lifted_from`]). It does not fold, move, rename, sort or take drops.
    Vip,
    /// `stars`.
    Starred,
    /// `standard`: made by the user.
    Custom,
    Channels,
    DirectMessages,
    /// `recent_apps`, shown as "Apps": direct messages with bots and apps.
    Apps,
    /// Any other type (`slack_connect`, ...): shown only with rows.
    Other,
}

impl SectionKind {
    /// From the wire `type`.
    pub fn from_wire(kind: &str) -> SectionKind {
        match kind {
            "stars" => SectionKind::Starred,
            "standard" => SectionKind::Custom,
            "channels" => SectionKind::Channels,
            "direct_messages" => SectionKind::DirectMessages,
            "recent_apps" => SectionKind::Apps,
            _ => SectionKind::Other,
        }
    }
}

/// What arranges the sidebar besides the conversations.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SidebarLayout {
    /// Slack's sections in list order; `None` is fallback mode (no list yet, or it failed):
    /// the built-in Channels and Direct messages only, not editable.
    pub sections: Option<Vec<SectionRecord>>,
    pub sort: Sort,
    /// The sections with a sort of their own, by [`section_key`]; local to this computer.
    pub section_sort: BTreeMap<String, Sort>,
    /// The section order made here, by [`section_key`]; empty follows Slack's.
    pub order: Vec<String>,
    /// Collapsed section ids (client-local, D2).
    pub collapsed: HashSet<String>,
    /// The whole sidebar's filter in force: the user's choice, else Slack's.
    pub show: Show,
    /// The sections with a filter of their own, by id.
    pub section_show: BTreeMap<String, Show>,
    pub hide_muted: bool,
    /// The Starred section shows all: part of Slack's choice, until the user makes one.
    pub starred_all: bool,
}

/// One section being filled.
struct Slot<'a> {
    id: &'a str,
    name: &'a str,
    emoji: &'a str,
    wire: &'a str,
    kind: SectionKind,
    key: String,
    convs: Vec<&'a ConversationRecord>,
}

/// The sidebar's sections in order. Every row is kept ([`ChannelRow::out_of_sight`] is set
/// later, where mute is known); a conversation in `hidden` is left out unless it is
/// `selected`. Empty built-in and other sections are left out, empty custom ones stay.
pub fn sidebar(
    convs: &[ConversationRecord],
    layout: &SidebarLayout,
    selected: Option<&str>,
    hidden: &HashSet<String>,
    names: &impl NameLookup,
) -> Vec<SidebarSection> {
    let shown = |c: &ConversationRecord| !hidden.contains(&c.id) || selected == Some(&*c.id);
    // Filled in Slack's order whatever the local one is: a conversation in two sections shows
    // in the first.
    let mut slots: Vec<Slot> = all_sections(layout.sections.as_deref())
        .into_iter()
        .map(|s| Slot {
            id: s.id,
            name: s.rec.map_or("", |r| &r.name),
            emoji: s.rec.map_or("", |r| &r.emoji),
            wire: s.rec.map_or(s.id, |r| &r.kind),
            kind: s.kind,
            key: section_key(s.kind, s.id),
            convs: Vec::new(),
        })
        .collect();
    let by_id: HashMap<&str, &ConversationRecord> =
        convs.iter().map(|c| (c.id.as_str(), c)).collect();
    let mut placed: HashSet<&str> = HashSet::new();
    if let Some(list) = &layout.sections {
        for slot in &mut slots {
            let Some(s) = list.iter().find(|s| s.id == slot.id) else {
                continue;
            };
            for id in &s.channel_ids {
                if let Some(c) = by_id.get(id.as_str())
                    && placed.insert(&c.id)
                    && shown(c)
                {
                    slot.convs.push(c);
                }
            }
        }
    }
    let default_slot = |slots: &[Slot], kind| slots.iter().position(|s| s.kind == kind);
    let channels = default_slot(&slots, SectionKind::Channels);
    let dms = default_slot(&slots, SectionKind::DirectMessages);
    let apps = default_slot(&slots, SectionKind::Apps);
    for c in convs {
        if placed.contains(c.id.as_str()) || !shown(c) {
            continue;
        }
        let slot = match home(c, names) {
            SectionKind::Channels => channels,
            SectionKind::Apps => apps,
            _ => dms,
        };
        if let Some(i) = slot {
            slots[i].convs.push(c);
        }
    }
    if !layout.order.is_empty() {
        let order = layout.full_order();
        slots.sort_by_cached_key(|s| order.iter().position(|key| *key == s.key));
    }
    let mut out: Vec<SidebarSection> = slots
        .into_iter()
        .filter(|s| s.kind == SectionKind::Custom || !s.convs.is_empty())
        .map(|s| section(s, layout, names))
        .collect();
    for i in 0..out.len() {
        out[i].can_move_up = step(&out, &out[i].id, true).is_some();
        out[i].can_move_down = step(&out, &out[i].id, false).is_some();
    }
    out
}

/// The built-in section `c` is in when no other lists it: Apps for a direct message with a
/// bot or app.
fn home(c: &ConversationRecord, names: &impl NameLookup) -> SectionKind {
    match c.kind {
        ConversationKind::Channel => SectionKind::Channels,
        ConversationKind::Im if c.dm_peer.as_deref().is_some_and(|p| names.is_bot(p)) => {
            SectionKind::Apps
        }
        _ => SectionKind::DirectMessages,
    }
}

fn section(slot: Slot, layout: &SidebarLayout, names: &impl NameLookup) -> SidebarSection {
    let own_sort = layout.section_sort.get(&slot.key).copied();
    let sort = layout.sort_in(slot.kind, own_sort);
    let mut pairs: Vec<(ChannelRow, &ConversationRecord)> = slot
        .convs
        .iter()
        .map(|c| (channel_row(c, names), *c))
        .collect();
    match sort {
        Sort::Alphabetical => pairs.sort_by_cached_key(|(r, _)| r.name.to_lowercase()),
        Sort::Recent => pairs.sort_by_key(|(_, c)| std::cmp::Reverse(ts_key(&c.latest_ts))),
    }
    let collapsed = layout.collapsed.contains(slot.id);
    let starred = slot.kind == SectionKind::Starred;
    let rows = pairs
        .into_iter()
        .map(|(mut r, _)| {
            r.starred = starred;
            r
        })
        .collect();
    let custom = slot.kind == SectionKind::Custom;
    let show = layout
        .section_show
        .get(slot.id)
        .copied()
        .or((starred && layout.starred_all).then_some(Show::All));
    SidebarSection {
        show,
        effective_show: show.unwrap_or(layout.show),
        title: section_title(slot.kind, slot.name, slot.wire),
        rows,
        id: slot.id.to_owned(),
        kind: slot.kind,
        collapsed,
        can_rename: custom,
        can_delete: custom,
        emoji: Some(slot.emoji.trim_matches(':').to_owned()).filter(|e| !e.is_empty()),
        sort: own_sort,
        effective_sort: sort,
        // Known once every section is there.
        can_move_up: false,
        can_move_down: false,
    }
}

pub(crate) fn section_title(kind: SectionKind, name: &str, wire: &str) -> String {
    if !name.is_empty() {
        return name.to_owned();
    }
    match kind {
        SectionKind::Starred => "Starred".into(),
        SectionKind::Channels => "Channels".into(),
        SectionKind::DirectMessages => "Direct messages".into(),
        SectionKind::Apps => "Apps".into(),
        SectionKind::Vip | SectionKind::Custom | SectionKind::Other => {
            let words = wire.replace('_', " ");
            let mut chars = words.chars();
            chars
                .next()
                .map(|f| f.to_uppercase().chain(chars).collect())
                .unwrap_or_default()
        }
    }
}

/// Sections in sidebar order: the longest chain from a section nobody points to (Slack's
/// linked list), then the rest in list position.
pub(crate) fn list_order(list: &[SectionRecord]) -> Vec<&SectionRecord> {
    let index: HashMap<&str, usize> = list
        .iter()
        .enumerate()
        .rev()
        .map(|(i, s)| (s.id.as_str(), i))
        .collect();
    let next = |i: usize| {
        list[i]
            .next_id
            .as_deref()
            .and_then(|n| index.get(n).copied())
    };
    let pointed: HashSet<usize> = (0..list.len()).filter_map(next).collect();
    let chain = |head: usize| {
        let mut seen = vec![false; list.len()];
        let mut out = Vec::new();
        let mut at = Some(head);
        while let Some(i) = at.filter(|&i| !seen[i]) {
            seen[i] = true;
            out.push(i);
            at = next(i);
        }
        out
    };
    let mut best: Vec<usize> = Vec::new();
    for head in (0..list.len()).filter(|i| !pointed.contains(i) && index[&*list[*i].id] == *i) {
        let c = chain(head);
        if c.len() > best.len() {
            best = c;
        }
    }
    let mut used = vec![false; list.len()];
    for &i in &best {
        used[i] = true;
    }
    let rest = (0..list.len()).filter(|&i| !used[i] && index[&*list[i].id] == i);
    best.iter().copied().chain(rest).map(|i| &list[i]).collect()
}

/// The day of message `ts` in `tz`, short ("Apr 17", with the year when not `today`'s); empty
/// without a valid one.
pub(crate) fn short_day(ts: Option<&str>, tz: chrono_tz::Tz, today: chrono::NaiveDate) -> String {
    use chrono::TimeZone;
    let secs = ts.map_or(0, |t| crate::view::ts_num(t).0);
    match tz.timestamp_opt(secs, 0).single() {
        Some(t) if secs > 0 => crate::day_chip::short_date_from(t.date_naive(), today),
        _ => String::new(),
    }
}

/// A conversation's row, outside any section.
pub(crate) fn channel_row(c: &ConversationRecord, names: &impl NameLookup) -> ChannelRow {
    let row = |name: String, kind| ChannelRow {
        id: c.id.clone(),
        peer: None,
        name,
        kind,
        unread: c.unread,
        mentions: c.mentions,
        avatar: None,
        has_draft: false,
        member_count: 0,
        muted: false,
        presence: None,
        out_of_sight: false,
        starred: false,
        status: None,
        a11y_label: String::new(),
        last_activity: c
            .latest_ts
            .as_deref()
            .map(|ts| crate::view::ts_num(ts).0)
            .filter(|secs| *secs > 0),
        general: c.kind == ConversationKind::Channel && is_general(None, &c.id, &c.name),
        second_name: String::new(),
        search_name: String::new(),
        last_message: String::new(),
        aliases: Vec::new(),
        home: home(c, names),
        vip: false,
        vip_can_change: false,
        lifted_from: None,
    };
    match c.kind {
        ConversationKind::Channel if c.is_private => {
            row(c.name.clone(), ChannelKind::PrivateChannel)
        }
        ConversationKind::Channel => row(c.name.clone(), ChannelKind::Channel),
        ConversationKind::Im => ChannelRow {
            peer: c.dm_peer.clone(),
            avatar: c
                .dm_peer
                .as_deref()
                .and_then(|p| names.avatar(p))
                .map(MediaKey),
            status: c.dm_peer.as_deref().and_then(|p| names.status(p)),
            search_name: c
                .dm_peer
                .as_deref()
                // Nobody known: a search takes the id.
                .and_then(|p| match names.user(p) {
                    Some(_) => names.search_name(p),
                    None => Some(p.into()),
                })
                .unwrap_or_default(),
            second_name: c
                .dm_peer
                .as_deref()
                .and_then(|p| names.second_name(p))
                .unwrap_or_default(),
            aliases: c
                .dm_peer
                .as_deref()
                .map_or_else(Vec::new, |p| names.aliases(p)),
            ..row(conversation_name(c, names), ChannelKind::Im)
        },
        ConversationKind::Mpim => ChannelRow {
            member_count: c.mpim_members.len() as u32 + 1,
            // A named group is still found by who is in it.
            aliases: if is_custom_group_name(&c.name) {
                let ids = c.mpim_members.iter();
                ids.flat_map(|u| names.user(u).into_iter().chain(names.aliases(u)))
                    .collect()
            } else {
                Vec::new()
            },
            ..row(conversation_name(c, names), ChannelKind::Mpim)
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct NoNames;

    impl NameLookup for NoNames {
        fn user(&self, _: &str) -> Option<String> {
            None
        }

        fn channel(&self, _: &str) -> Option<String> {
            None
        }
    }

    #[test]
    fn active_only_counts_30_days_to_the_second() {
        const NOW: i64 = 1_800_000_000;
        const LIMIT: i64 = 30 * 86_400;
        let hidden = |ts: Option<String>| {
            let conv = ConversationRecord {
                latest_ts: ts,
                ..dm()
            };
            let row = channel_row(&conv, &NoNames);
            out_of_sight(&row, None, false, Show::Active, false, NOW)
        };
        let ago = |secs: i64| Some(format!("{}.000100", NOW - secs));
        assert!(!hidden(ago(0)));
        assert!(!hidden(ago(LIMIT)));
        assert!(hidden(ago(LIMIT + 1)));
        assert!(!hidden(None));
        assert!(!hidden(Some("0000000000.000000".into())));
        let today = chrono::NaiveDate::from_ymd_opt(2024, 1, 1).unwrap();
        let day = short_day(Some("1700000000.000100"), chrono_tz::Tz::UTC, today);
        assert_eq!(day, "Nov 14, 2023");
    }

    fn dm() -> ConversationRecord {
        ConversationRecord {
            id: "D1".into(),
            name: String::new(),
            kind: ConversationKind::Im,
            is_private: false,
            unread: false,
            mentions: 0,
            latest_ts: None,
            dm_peer: None,
            mpim_members: Vec::new(),
            last_read: None,
        }
    }

    /// The app folds a section away or in as it leaves or enters this list.
    #[test]
    fn a_built_in_section_goes_with_its_last_conversation() {
        let dm = dm();
        let layout = SidebarLayout::default();
        let build = |hidden: &HashSet<String>| {
            sidebar(std::slice::from_ref(&dm), &layout, None, hidden, &NoNames)
        };
        assert_eq!(build(&HashSet::new())[0].kind, SectionKind::DirectMessages);
        assert!(build(&HashSet::from(["D1".to_string()])).is_empty());
    }
}
