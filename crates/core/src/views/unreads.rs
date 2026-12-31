//! The Unreads view's choices: which conversations it takes, in which order, and why it may
//! show none.

use super::{Group, UNREAD_GROUPS, UnreadGroup, ViewStatus};
use crate::model::{Model, Names};
use crate::rows::Messages;
use crate::view::ts_num;
use crate::view_sidebar::{channel_row, sidebar};
use slack_store::{ConversationKind, ConversationRecord};
use std::cmp::Reverse;
use std::collections::HashMap;

/// The order of the groups.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum UnreadSort {
    /// Mentions first, then sidebar order.
    #[default]
    Recommended,
    Sidebar,
    /// By each conversation's latest message.
    Newest,
    Oldest,
    Alphabetical,
}

impl UnreadSort {
    pub const ALL: [Self; 5] = [
        Self::Recommended,
        Self::Sidebar,
        Self::Newest,
        Self::Oldest,
        Self::Alphabetical,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Recommended => "Recommended",
            Self::Sidebar => "Same as sidebar",
            Self::Newest => "Newest first",
            Self::Oldest => "Oldest first",
            Self::Alphabetical => "Alphabetical",
        }
    }

    /// The value the cache keeps.
    pub(crate) fn pref(self) -> &'static str {
        match self {
            Self::Recommended => "recommended",
            Self::Sidebar => "sidebar",
            Self::Newest => "newest",
            Self::Oldest => "oldest",
            Self::Alphabetical => "alphabetical",
        }
    }

    pub(crate) fn from_pref(value: &str) -> Self {
        let kept = Self::ALL.into_iter().find(|s| s.pref() == value);
        kept.unwrap_or_default()
    }
}

/// Which unread conversations the view takes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum UnreadFilter {
    #[default]
    All,
    Channels,
    DirectMessages,
    Mentions,
}

impl UnreadFilter {
    pub const ALL: [Self; 4] = [
        Self::All,
        Self::Channels,
        Self::DirectMessages,
        Self::Mentions,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Channels => "Channels",
            Self::DirectMessages => "Direct messages",
            Self::Mentions => "Mentions",
        }
    }

    /// The value the cache keeps.
    pub(crate) fn pref(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Channels => "channels",
            Self::DirectMessages => "dms",
            Self::Mentions => "mentions",
        }
    }

    pub(crate) fn from_pref(value: &str) -> Self {
        let kept = Self::ALL.into_iter().find(|f| f.pref() == value);
        kept.unwrap_or_default()
    }

    pub(crate) fn matches(self, c: &ConversationRecord) -> bool {
        match self {
            Self::All => true,
            Self::Channels => c.kind == ConversationKind::Channel,
            Self::DirectMessages => c.kind != ConversationKind::Channel,
            Self::Mentions => c.mentions > 0,
        }
    }

    /// The header's mark button.
    pub fn mark_label(self) -> &'static str {
        match self {
            Self::All => "Mark All Messages Read",
            Self::Channels => "Mark Channels Read",
            Self::DirectMessages => "Mark Direct Messages Read",
            Self::Mentions => "Mark Mentions Read",
        }
    }

    /// The title and body of the confirm before marking.
    pub fn mark_question(self) -> (&'static str, &'static str) {
        match self {
            Self::All => (
                "Mark everything as read?",
                "This marks all your unread channels and direct messages as read.",
            ),
            Self::Channels => (
                "Mark channels as read?",
                "This marks all your unread channels as read.",
            ),
            Self::DirectMessages => (
                "Mark direct messages as read?",
                "This marks all your unread direct messages as read.",
            ),
            Self::Mentions => (
                "Mark mentions as read?",
                "This marks every conversation that mentions you as read.",
            ),
        }
    }

    pub(crate) fn marked_toast(self) -> &'static str {
        match self {
            Self::All => "Marked all as read",
            Self::Channels => "Marked channels as read",
            Self::DirectMessages => "Marked direct messages as read",
            Self::Mentions => "Marked mentions as read",
        }
    }

    /// The heading of the view when nothing unread matches.
    pub fn empty_heading(self) -> &'static str {
        match self {
            Self::All => "You're all caught up",
            Self::Channels => "No unread channels",
            Self::DirectMessages => "No unread direct messages",
            Self::Mentions => "No unread mentions",
        }
    }
}

/// Why the view shows no group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnreadEmpty {
    /// Nothing at all is unread.
    CaughtUp,
    /// Something is unread, none of it under the filter.
    Filtered,
    /// Matching conversations are unread that the loaded groups do not hold.
    More,
}

/// What the Unreads view shows.
#[derive(Debug, Clone, PartialEq)]
pub struct UnreadList {
    pub groups: Vec<UnreadGroup>,
    pub sort: UnreadSort,
    pub filter: UnreadFilter,
    pub sections: Vec<super::UnreadSection>,
    /// Set exactly when `groups` is empty.
    pub empty: Option<UnreadEmpty>,
}

impl Model {
    /// The conversations for the Unreads view: those the filter takes, in the chosen order,
    /// at most [`UNREAD_GROUPS`].
    pub(crate) fn unread_groups(&self) -> Vec<Group> {
        let names = Names::new(
            &self.users,
            &self.convs,
            &self.groups,
            &self.emoji,
            self.self_id.as_deref(),
            self.display,
        );
        let selected = self.open.selected.as_deref();
        let closed = self.closed.ids();
        // Each conversation's first place in the sidebar.
        let mut order: HashMap<String, usize> = HashMap::new();
        let rows = sidebar(&self.convs, &self.layout, selected, &closed, &names);
        for (i, r) in rows.into_iter().flat_map(|s| s.rows).enumerate() {
            order.entry(r.id).or_insert(i);
        }
        let at = |id: &str| order.get(id).copied().unwrap_or(usize::MAX);
        // A zero ts counts as unknown, which comes last either way.
        let latest = |c: &ConversationRecord| {
            let ts = c.latest_ts.as_deref().map(ts_num);
            ts.filter(|t| *t != ts_num("0"))
        };
        let choices = self.side_choices;
        let members = self.unread_members();
        let in_sections = |id: &str| members.as_ref().is_none_or(|m| m.contains(id));
        let mut convs: Vec<_> = self
            .convs
            .iter()
            .filter(|c| self.draws_unread(c) && choices.unread_filter.matches(c))
            .filter(|c| in_sections(&c.id))
            .collect();
        convs.sort_by_cached_key(|c| at(&c.id));
        // Stable: equal ones stay in sidebar order.
        match choices.unread_sort {
            UnreadSort::Recommended => convs.sort_by_key(|c| c.mentions == 0),
            UnreadSort::Sidebar => {}
            UnreadSort::Newest => {
                convs.sort_by_key(|c| (latest(c).is_none(), latest(c).map(Reverse)))
            }
            UnreadSort::Oldest => convs.sort_by_key(|c| (latest(c).is_none(), latest(c))),
            UnreadSort::Alphabetical => {
                convs.sort_by_cached_key(|c| channel_row(c, &names).name.to_lowercase())
            }
        }
        convs
            .into_iter()
            .take(UNREAD_GROUPS)
            .map(|c| Group {
                channel: c.id.clone(),
                kind: channel_row(c, &names).kind,
                mentions: c.mentions,
                state: ViewStatus::Loading,
                msgs: Messages::default(),
                more: false,
                fetched: None,
            })
            .collect()
    }

    /// Why the view is empty, when none of its groups is `shown`.
    pub(crate) fn unread_empty(&self, shown: &[String]) -> Option<UnreadEmpty> {
        if !shown.is_empty() {
            return None;
        }
        let filter = self.side_choices.unread_filter;
        let members = self.unread_members();
        let mut unread = self
            .convs
            .iter()
            .filter(|c| self.draws_unread(c))
            .peekable();
        Some(if unread.peek().is_none() {
            UnreadEmpty::CaughtUp
        } else if unread
            .any(|c| filter.matches(c) && members.as_ref().is_none_or(|m| m.contains(&c.id)))
        {
            UnreadEmpty::More
        } else {
            UnreadEmpty::Filtered
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the cache holds must not follow the wording of the menu.
    #[test]
    fn choices_are_kept_by_stable_values() {
        let sorts = UnreadSort::ALL.map(UnreadSort::pref);
        assert_eq!(
            sorts,
            ["recommended", "sidebar", "newest", "oldest", "alphabetical"]
        );
        assert_eq!(sorts.map(UnreadSort::from_pref), UnreadSort::ALL);
        let filters = UnreadFilter::ALL.map(UnreadFilter::pref);
        assert_eq!(filters, ["all", "channels", "dms", "mentions"]);
        assert_eq!(filters.map(UnreadFilter::from_pref), UnreadFilter::ALL);
    }
}
