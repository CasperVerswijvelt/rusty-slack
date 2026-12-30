//! Keyboard navigation over the sidebar and back and forward history (D15, D16). Pure.

use crate::sync::ViewState;
use crate::views::{ViewBody, ViewData, ViewKind};

/// A place the sidebar keys and history move to.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum NavTarget {
    Conversation(String),
    View(ViewKind),
    /// The search results page: Back from a result lands here and reopens the last search.
    Search,
}

/// Up or down the sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavDir {
    Up,
    Down,
}

/// Most entries [`History`] keeps (D15).
pub const HISTORY_CAP: usize = 50;

impl ViewState {
    /// What Option+Up/Down walk: the top group items, then the drawn sidebar rows in section
    /// order; rows a collapsed section hides are skipped (D16). While a side list shows (D21),
    /// its conversations in list order instead, each once, without what its filters hide.
    pub fn sidebar_order(&self) -> Vec<NavTarget> {
        if let Some(side) = &self.side {
            return side_order(side);
        }
        let top = self.top_items.iter().map(|t| NavTarget::View(t.kind));
        let rows = self
            .sections
            .iter()
            .flat_map(|s| &s.rows)
            .filter(|r| !r.out_of_sight)
            .map(|r| NavTarget::Conversation(r.id.clone()));
        top.chain(rows).collect()
    }
}

/// The conversations of side list `data`, in list order, each once.
fn side_order(data: &ViewData) -> Vec<NavTarget> {
    let ids: Vec<&String> = match &data.body {
        ViewBody::Dms(list) => {
            let rows = list.rows.iter().filter(|r| !r.out_of_sight);
            rows.map(|r| &r.id).collect()
        }
        ViewBody::Activity(list) => {
            let items = list.items.iter().filter(|i| !i.out_of_sight);
            items.map(|i| &i.channel).collect()
        }
        ViewBody::Later(list) => list.items.iter().map(|i| &i.channel).collect(),
        _ => Vec::new(),
    };
    let mut seen = std::collections::HashSet::new();
    ids.into_iter()
        .filter(|id| seen.insert(*id))
        .map(|id| NavTarget::Conversation(id.clone()))
        .collect()
}

/// The entry after (`Down`) or before (`Up`) `current` in `order`, without wrapping. With no
/// current entry in `order`, `Down` gives the first and `Up` the last.
pub fn next_row(
    order: &[NavTarget],
    current: Option<&NavTarget>,
    dir: NavDir,
) -> Option<NavTarget> {
    step(order, current, dir, |_| true)
}

/// Like [`next_row`], over the entries of `view` that are unread or have mentions only (bold
/// top group items included).
pub fn next_unread(
    order: &[NavTarget],
    view: &ViewState,
    current: Option<&NavTarget>,
    dir: NavDir,
) -> Option<NavTarget> {
    let unread = |t: &NavTarget| match t {
        NavTarget::Conversation(id) => view
            .sections
            .iter()
            .flat_map(|s| &s.rows)
            .any(|r| r.id == *id && (r.unread || r.mentions > 0)),
        NavTarget::View(kind) => view.top_items.iter().any(|i| i.kind == *kind && i.bold),
        NavTarget::Search => false,
    };
    step(order, current, dir, unread)
}

fn step(
    order: &[NavTarget],
    current: Option<&NavTarget>,
    dir: NavDir,
    keep: impl Fn(&NavTarget) -> bool,
) -> Option<NavTarget> {
    let at = current.and_then(|c| order.iter().position(|t| t == c));
    let found = match (dir, at) {
        (NavDir::Down, Some(i)) => order[i + 1..].iter().find(|t| keep(t)),
        (NavDir::Down, None) => order.iter().find(|t| keep(t)),
        (NavDir::Up, Some(i)) => order[..i].iter().rev().find(|t| keep(t)),
        (NavDir::Up, None) => order.iter().rev().find(|t| keep(t)),
    };
    found.cloned()
}

/// The ts of the message under the "New" divider of the open conversation (Cmd+J).
pub fn first_unread_ts(view: &ViewState) -> Option<String> {
    view.messages
        .iter()
        .find(|r| r.new_divider)
        .map(|r| r.ts.clone())
}

/// One entry of the history: what was opened, the side list shown with it (D21), and for the
/// entry of a side list itself the conversation shown beside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub target: NavTarget,
    pub side: Option<ViewKind>,
    /// Set only when [`Place::is_list`].
    pub beside: Option<String>,
}

impl Place {
    pub fn new(target: NavTarget, side: Option<ViewKind>) -> Self {
        Self {
            target,
            side,
            beside: None,
        }
    }

    /// Whether this is a side list itself, not something opened on it.
    pub fn is_list(&self) -> bool {
        matches!(self.target, NavTarget::View(k) if k.is_side_list() && self.side == Some(k))
    }

    /// The conversation this place shows, `Some(None)` for none; `None` when a view or the
    /// search page covers it.
    fn conversation(&self) -> Option<Option<&str>> {
        match &self.target {
            NavTarget::Conversation(id) => Some(Some(id)),
            NavTarget::View(ViewKind::Home) => Some(None),
            _ if self.is_list() => Some(self.beside.as_deref()),
            _ => None,
        }
    }

    /// Both are tabs of "Drafts & sent".
    fn drafts_tabs(&self, other: &Place) -> bool {
        let tab = |p: &Place| matches!(p.target, NavTarget::View(k) if k.is_drafts());
        tab(self) && tab(other)
    }

    /// Whether both places look the same on screen: a step between them would show nothing new.
    pub fn looks_like(&self, other: &Place) -> bool {
        self.side == other.side
            && match (self.conversation(), other.conversation()) {
                (Some(a), Some(b)) => a == b,
                (None, None) => self.target == other.target || self.drafts_tabs(other),
                _ => false,
            }
    }
}

/// Places opened, oldest first, and the one shown (D15).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct History {
    entries: Vec<Place>,
    index: usize,
    /// The entry still on screen while a step waits for a preview to be looked up.
    left: Option<usize>,
}

impl History {
    /// [`History::push_place`] with the channel sidebar.
    pub fn push(&mut self, target: NavTarget) {
        self.push_place(Place::new(target, None));
    }

    /// Records an open that is not a back or forward step: drops the entries after the current
    /// one, keeps at most [`HISTORY_CAP`]. A place that looks like the current entry changes
    /// nothing.
    pub fn push_place(&mut self, place: Place) {
        self.left = None;
        if let Some(e) = self.entries.get_mut(self.index)
            && e.looks_like(&place)
        {
            // Forward returns to the tab shown last.
            if e.drafts_tabs(&place) {
                e.target = place.target;
            }
            return;
        }
        if !self.entries.is_empty() {
            self.entries.truncate(self.index + 1);
        }
        self.entries.push(place);
        if self.entries.len() > HISTORY_CAP {
            self.entries.remove(0);
        }
        self.index = self.entries.len() - 1;
    }

    /// Records an opened search page as the current entry. Only the last search can be
    /// reopened, so an older Search entry is dropped.
    pub fn push_search(&mut self, side: Option<ViewKind>) {
        if !self.entries.is_empty() {
            self.entries.truncate(self.index + 1);
        }
        self.entries.retain(|e| e.target != NavTarget::Search);
        self.entries.push(Place::new(NavTarget::Search, side));
        self.entries.dedup_by(|a, b| a.looks_like(b));
        if self.entries.len() > HISTORY_CAP {
            self.entries.remove(0);
        }
        self.index = self.entries.len() - 1;
    }

    /// A search page closed by hand: its entry goes, with what follows it, and `shown` (the
    /// place the screen then shows) becomes the current entry if it does not look like it.
    pub fn close_search(&mut self, shown: Option<Place>) {
        if self.current() == Some(&NavTarget::Search) {
            self.entries.truncate(self.index);
            self.index = self.index.saturating_sub(1);
        }
        if let Some(place) = shown {
            self.push_place(place);
        }
    }

    /// The index [`History::step`] moves to: the nearest `reachable` entry in the direction.
    fn reach(&self, forward: bool, reachable: impl Fn(&Place) -> bool) -> Option<usize> {
        let found = |i: &usize| reachable(&self.entries[*i]);
        if forward {
            (self.index + 1..self.entries.len()).find(found)
        } else {
            (0..self.index).rev().find(found)
        }
    }

    /// Steps to the nearest `reachable` entry (a left channel is not, nor is what already
    /// shows); the entry to open. With none in that direction nothing moves.
    pub fn step(&mut self, forward: bool, reachable: impl Fn(&Place) -> bool) -> Option<Place> {
        let to = self.reach(forward, reachable)?;
        self.left.get_or_insert(self.index);
        self.index = to;
        self.entries.get(self.index).cloned()
    }

    /// A step still waits for its preview to be looked up.
    pub fn stepping(&self) -> bool {
        self.left.is_some()
    }

    /// Ends a step: what it opened is `shown`, or the entry left is the current one again.
    pub fn settle(&mut self, shown: bool) {
        let left = self.left.take().filter(|_| !shown);
        self.index = left.unwrap_or(self.index);
    }

    /// The conversation opened last that `keep` takes.
    pub fn last_conversation(&self, keep: impl Fn(&str) -> bool) -> Option<String> {
        let shown = self.entries.iter().take(self.index + 1).rev();
        let mut ids = shown.filter_map(|e| match &e.target {
            NavTarget::Conversation(id) => Some(id),
            _ => e.beside.as_ref(),
        });
        ids.find(|id| keep(id)).cloned()
    }

    /// Whether [`History::step`] would move.
    pub fn can_step(&self, forward: bool, reachable: impl Fn(&Place) -> bool) -> bool {
        self.reach(forward, reachable).is_some()
    }

    /// What the entry shown opened.
    pub fn current(&self) -> Option<&NavTarget> {
        self.entries.get(self.index).map(|e| &e.target)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::{ChannelKind, ChannelRow, SidebarSection};
    use crate::view_sidebar::SectionKind;
    use crate::views::LaterTab;

    fn conv(id: &str) -> NavTarget {
        NavTarget::Conversation(id.into())
    }

    /// Back or Forward with the entries whose target `exists`.
    fn go(
        h: &mut History,
        forward: bool,
        exists: impl Fn(&NavTarget) -> bool,
    ) -> Option<NavTarget> {
        h.step(forward, |p| exists(&p.target)).map(|p| p.target)
    }

    fn can(h: &History, forward: bool, exists: impl Fn(&NavTarget) -> bool) -> bool {
        h.can_step(forward, |p| exists(&p.target))
    }

    /// A step ended before something else opens leaves every entry in place.
    #[test]
    fn a_step_ended_before_a_push_keeps_the_entry_left() {
        let mut h = History::default();
        for id in ["C1", "C9", "D1"] {
            h.push(conv(id));
        }
        assert!(!h.stepping());
        go(&mut h, false, |_| true);
        assert!(h.stepping());
        h.settle(false);
        assert!(!h.stepping());
        h.push(conv("G1"));
        assert_eq!(go(&mut h, false, |_| true), Some(conv("D1")));
        assert_eq!(go(&mut h, false, |_| true), Some(conv("C9")));
    }

    fn row(id: &str, unread: bool, mentions: u32, hidden: bool) -> ChannelRow {
        ChannelRow {
            peer: None,
            id: id.into(),
            name: id.into(),
            kind: ChannelKind::Channel,
            unread,
            mentions,
            avatar: None,
            has_draft: false,
            last_activity: None,
            member_count: 0,
            muted: false,
            presence: None,
            out_of_sight: hidden,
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
        }
    }

    fn section(id: &str, collapsed: bool, rows: Vec<ChannelRow>) -> SidebarSection {
        SidebarSection {
            title: id.into(),
            rows,
            id: id.into(),
            kind: SectionKind::Custom,
            collapsed,
            show: None,
            effective_show: Default::default(),
            can_rename: true,
            can_delete: true,
            emoji: None,
            sort: None,
            effective_sort: Default::default(),
            can_move_up: false,
            can_move_down: false,
        }
    }

    fn view(sections: Vec<SidebarSection>) -> ViewState {
        ViewState {
            sections,
            ..ViewState::default()
        }
    }

    #[test]
    fn next_row_skips_rows_out_of_sight() {
        let v = view(vec![
            section("A", false, vec![row("C1", false, 0, false)]),
            section(
                "B",
                true,
                vec![row("C2", false, 0, true), row("C3", true, 0, false)],
            ),
            section("C", false, vec![row("C4", false, 0, false)]),
        ]);
        let order = v.sidebar_order();
        assert_eq!(order, [conv("C1"), conv("C3"), conv("C4")]);
        assert_eq!(
            next_row(&order, Some(&conv("C1")), NavDir::Down),
            Some(conv("C3"))
        );
        assert_eq!(
            next_row(&order, Some(&conv("C4")), NavDir::Up),
            Some(conv("C3"))
        );
        // No wrapping.
        assert_eq!(next_row(&order, Some(&conv("C4")), NavDir::Down), None);
        assert_eq!(next_row(&order, Some(&conv("C1")), NavDir::Up), None);
        // Nothing open: the first or the last row.
        assert_eq!(next_row(&order, None, NavDir::Down), Some(conv("C1")));
        assert_eq!(next_row(&order, None, NavDir::Up), Some(conv("C4")));
    }

    #[test]
    fn next_unread_stops_at_ends() {
        let v = view(vec![section(
            "A",
            false,
            vec![
                row("C1", true, 0, false),
                row("C2", false, 0, false),
                row("C3", false, 2, false),
                row("C4", false, 0, false),
            ],
        )]);
        let order = v.sidebar_order();
        let next = |cur: &str, dir| next_unread(&order, &v, Some(&conv(cur)), dir);
        assert_eq!(next("C1", NavDir::Down), Some(conv("C3")));
        assert_eq!(next("C2", NavDir::Up), Some(conv("C1")));
        assert_eq!(next("C3", NavDir::Down), None);
        assert_eq!(next("C1", NavDir::Up), None);
        assert_eq!(next("C4", NavDir::Up), Some(conv("C3")));
    }

    #[test]
    fn history_back_forward_truncates_on_push() {
        let mut h = History::default();
        let any = |_: &NavTarget| true;
        assert!(!can(&h, false, any) && !can(&h, true, any));
        for id in ["A", "B", "C"] {
            h.push(conv(id));
        }
        // The same place again is not a new entry.
        h.push(conv("C"));
        assert_eq!(h.len(), 3);
        assert_eq!(go(&mut h, false, any), Some(conv("B")));
        assert_eq!(go(&mut h, false, any), Some(conv("A")));
        assert_eq!(go(&mut h, false, any), None);
        assert_eq!(go(&mut h, true, any), Some(conv("B")));
        assert!(can(&h, false, any) && can(&h, true, any));
        h.push(conv("D"));
        assert!(!can(&h, true, any));
        assert_eq!(h.len(), 3);
        assert_eq!(go(&mut h, false, any), Some(conv("B")));
        assert_eq!(go(&mut h, false, any), Some(conv("A")));
    }

    #[test]
    fn history_steps_skip_places_that_are_gone() {
        let mut h = History::default();
        for id in ["A", "B", "C", "D"] {
            h.push(conv(id));
        }
        let exists = |t: &NavTarget| *t != conv("B") && *t != conv("C");
        assert!(can(&h, false, exists));
        assert_eq!(go(&mut h, false, exists), Some(conv("A")));
        assert!(!can(&h, false, exists));
        assert_eq!(go(&mut h, false, exists), None);
        assert_eq!(h.current(), Some(&conv("A")));
        assert_eq!(go(&mut h, true, exists), Some(conv("D")));
        // Nothing reachable ahead: stays.
        let none = |_: &NavTarget| false;
        assert_eq!(go(&mut h, false, none), None);
        assert_eq!(h.current(), Some(&conv("D")));
        // Views never go away.
        h.push(NavTarget::View(ViewKind::Later(LaterTab::InProgress)));
        assert_eq!(go(&mut h, false, exists), Some(conv("D")));
    }

    #[test]
    fn history_caps_at_50() {
        let mut h = History::default();
        for i in 0..60 {
            h.push(conv(&format!("C{i}")));
        }
        assert_eq!(h.len(), HISTORY_CAP);
        assert_eq!(h.current(), Some(&conv("C59")));
        let any = |_: &NavTarget| true;
        let mut oldest = None;
        while let Some(t) = go(&mut h, false, any) {
            oldest = Some(t);
        }
        assert_eq!(oldest, Some(conv("C10")));
    }
}
