//! Pins (D13): who pinned what per channel, the "Pinned by" label and the pinned list's rows.
//! `pins.list` loads with the channel's open and again when the popover opens; events and your
//! own pin writes keep it current.

use crate::mrkdwn::NameLookup;
use crate::sync::ViewState;
use crate::view::{ChannelKind, MessageRow};
use slack_store::MessageRecord;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// One pin of a channel.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PinItem {
    pub ts: String,
    /// The pinner's user id, when known.
    pub created_by: Option<String>,
    /// Unix seconds.
    pub created: i64,
    /// The message as `pins.list` gave it, or as it was when pinned here; a loaded copy wins.
    pub rec: Option<MessageRecord>,
}

/// Whether a message is pinned, and its place in the list when known.
#[derive(Debug, Clone)]
pub(crate) struct Pin {
    pub pinned: bool,
    pub item: Option<PinItem>,
}

impl PartialEq for Pin {
    fn eq(&self, other: &Self) -> bool {
        self.pinned == other.pinned
    }
}

impl crate::in_turn::Wish for Pin {}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PinsStatus {
    #[default]
    Loading,
    Ready,
    Failed,
}

impl ViewState {
    /// The More menu's pin row for a message in `channel`: "Pin to channel", "Unpin from this
    /// conversation" and so on (a direct message has no channel).
    pub fn pin_label(&self, channel: &str, pinned: bool) -> &'static str {
        let dm = self
            .sections
            .iter()
            .flat_map(|s| &s.rows)
            .any(|r| r.id == channel && matches!(r.kind, ChannelKind::Im | ChannelKind::Mpim));
        match (pinned, dm) {
            (false, false) => "Pin to channel",
            (false, true) => "Pin to this conversation",
            (true, false) => "Unpin from channel",
            (true, true) => "Unpin from this conversation",
        }
    }
}

/// The pinned list of the open channel (the popover's data).
#[derive(Debug, Clone, PartialEq)]
pub struct PinsView {
    pub channel: String,
    /// Newest pinned first.
    pub rows: Vec<Arc<MessageRow>>,
    pub status: PinsStatus,
}

#[derive(Default)]
struct ChannelPins {
    /// Newest pinned first.
    items: Vec<PinItem>,
    /// `items` is a full list (from `pins.list`), so its length is the count.
    loaded: bool,
    /// [`Command::LoadPins`](crate::Command::LoadPins) asked for this channel: the view shows it.
    shown: bool,
    failed: bool,
    /// Counts changes by events and writes: a list answer that crossed one is asked for again.
    changes: u64,
}

/// What every row needs to know about pins, with a count that rows are keyed on.
#[derive(Default)]
pub(crate) struct Pins {
    map: HashMap<String, ChannelPins>,
    /// Channels whose list was asked for on open this run.
    requested: HashSet<String>,
    /// Bumped by every change a row may show ("Pinned by").
    pub generation: u64,
}

impl Pins {
    /// First call per channel (until [`Pins::unrequest`]) is true: the open loads the list.
    pub fn request(&mut self, channel: &str) -> bool {
        self.requested.insert(channel.to_string())
    }

    /// The load failed: the next open asks again.
    pub fn unrequest(&mut self, channel: &str) {
        self.requested.remove(channel);
    }

    /// The popover asked for `channel`: the view shows its list from now on.
    pub fn show(&mut self, channel: &str) {
        let c = self.map.entry(channel.to_string()).or_default();
        c.shown = true;
        c.failed = false;
    }

    pub fn changes(&self, channel: &str) -> u64 {
        self.map.get(channel).map_or(0, |c| c.changes)
    }

    /// The list answer for `channel`. False when a change crossed it: ask again.
    pub fn finish(&mut self, channel: &str, changes: u64, mut items: Vec<PinItem>) -> bool {
        let c = self.map.entry(channel.to_string()).or_default();
        if c.changes != changes {
            return false;
        }
        // Newest first, whatever order Slack answered in.
        items.sort_by_key(|i| std::cmp::Reverse(i.created));
        c.items = items;
        c.loaded = true;
        c.failed = false;
        self.generation += 1;
        true
    }

    /// The list could not be loaded. A list already shown stays.
    pub fn fail(&mut self, channel: &str) {
        let c = self.map.entry(channel.to_string()).or_default();
        c.failed = !c.loaded;
    }

    /// Puts `item` in its place (replacing one with the same ts).
    pub fn put(&mut self, channel: &str, item: PinItem) {
        let c = self.map.entry(channel.to_string()).or_default();
        c.items.retain(|i| i.ts != item.ts);
        let at = c.items.partition_point(|i| i.created >= item.created);
        c.items.insert(at, item);
        c.changes += 1;
        self.generation += 1;
    }

    /// Takes pin `ts` out; returns it.
    pub fn remove(&mut self, channel: &str, ts: &str) -> Option<PinItem> {
        let c = self.map.get_mut(channel)?;
        let at = c.items.iter().position(|i| i.ts == ts)?;
        c.changes += 1;
        self.generation += 1;
        Some(c.items.remove(at))
    }

    /// The channel has no pins left (`has_pins: false`). Returns whether anything changed.
    pub fn clear(&mut self, channel: &str) -> bool {
        let c = self.map.entry(channel.to_string()).or_default();
        let changed = !c.items.is_empty();
        c.items.clear();
        c.changes += 1;
        if changed {
            self.generation += 1;
        }
        changed
    }

    pub fn get(&self, channel: &str, ts: &str) -> Option<&PinItem> {
        self.map.get(channel)?.items.iter().find(|i| i.ts == ts)
    }

    /// Who pinned `ts`, when known.
    pub fn pinner(&self, channel: &str, ts: &str) -> Option<&str> {
        self.get(channel, ts)?.created_by.as_deref()
    }

    pub fn shown(&self, channel: &str) -> bool {
        self.map.get(channel).is_some_and(|c| c.shown)
    }

    pub fn status(&self, channel: &str) -> PinsStatus {
        match self.map.get(channel) {
            Some(c) if c.loaded => PinsStatus::Ready,
            Some(c) if c.failed => PinsStatus::Failed,
            _ => PinsStatus::Loading,
        }
    }

    pub fn items(&self, channel: &str) -> &[PinItem] {
        self.map.get(channel).map_or(&[], |c| &c.items)
    }
}

/// The line above a pinned message: set when the message is pinned in its own channel.
pub(crate) fn label(m: &MessageRecord, names: &impl NameLookup) -> Option<String> {
    if !m.pinned_to.contains(&m.channel) {
        return None;
    }
    Some(match names.pinner(&m.channel, &m.ts) {
        Some(u) if names.me() == Some(u.as_str()) => "Pinned by you".into(),
        Some(u) => format!("Pinned by {}", names.user_or_unknown(&u)),
        None => "Pinned".into(),
    })
}

/// Adds or removes `channel` in the message's `pinned_to`.
pub(crate) fn set_pinned(m: &mut MessageRecord, channel: &str, pinned: bool) {
    m.pinned_to.retain(|c| c != channel);
    if pinned {
        m.pinned_to.push(channel.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::{ChannelRow, SidebarSection};
    use crate::view_sidebar::SectionKind;

    #[test]
    fn pin_label_names_channel_or_conversation() {
        let row = |id: &str, kind| ChannelRow {
            id: id.into(),
            peer: None,
            name: id.into(),
            kind,
            unread: false,
            mentions: 0,
            avatar: None,
            has_draft: false,
            last_activity: None,
            member_count: 0,
            muted: false,
            presence: None,
            out_of_sight: false,
            starred: false,
            a11y_label: String::new(),
            status: None,
            general: false,
            second_name: String::new(),
            search_name: String::new(),
            last_message: String::new(),
            aliases: Vec::new(),
            home: SectionKind::Channels,
            vip: false,
            vip_can_change: false,
            lifted_from: None,
        };
        let view = ViewState {
            sections: vec![SidebarSection {
                title: "s".into(),
                rows: vec![
                    row("C1", ChannelKind::Channel),
                    row("D1", ChannelKind::Im),
                    row("G1", ChannelKind::Mpim),
                ],
                id: "s".into(),
                kind: SectionKind::Custom,
                collapsed: false,
                show: None,
                effective_show: Default::default(),
                can_rename: true,
                can_delete: true,
                emoji: None,
                sort: None,
                effective_sort: Default::default(),
                can_move_up: false,
                can_move_down: false,
            }],
            ..ViewState::default()
        };
        assert_eq!(view.pin_label("C1", false), "Pin to channel");
        assert_eq!(view.pin_label("C1", true), "Unpin from channel");
        assert_eq!(view.pin_label("D1", false), "Pin to this conversation");
        assert_eq!(view.pin_label("G1", true), "Unpin from this conversation");
    }
}
