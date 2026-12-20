//! Keyboard navigation over the sidebar and back and forward history (D15, D16). Pure.

use crate::sync::ViewState;
use crate::views::{ViewBody, ViewData, ViewKind};

/// A place the sidebar keys and history move to.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum NavTarget {
    Conversation(String),
    View(ViewKind),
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
    /// its conversations in list order instead, each once.
    pub fn sidebar_order(&self) -> Vec<NavTarget> {
        if let Some(side) = &self.side {
            return side_order(side);
        }
        let top = self.top_items.iter().map(|t| NavTarget::View(t.kind));
        let rows = self
            .sections
            .iter()
            .flat_map(|s| &s.rows)
            .filter(|r| !r.collapsed_hidden)
            .map(|r| NavTarget::Conversation(r.id.clone()));
        top.chain(rows).collect()
    }
}

/// The conversations of side list `data`, in list order, each once.
fn side_order(data: &ViewData) -> Vec<NavTarget> {
    let ids: Vec<&String> = match &data.body {
        ViewBody::Dms(rows) => rows.iter().map(|r| &r.id).collect(),
        ViewBody::Activity(list) => list.items.iter().map(|i| &i.channel).collect(),
        ViewBody::Later(items) => items.iter().map(|i| &i.channel).collect(),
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

/// Places opened, oldest first, and the one shown (D15). Each place keeps the side list shown
/// with it (D21).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct History {
    entries: Vec<(NavTarget, Option<ViewKind>)>,
    index: usize,
}

impl History {
    /// [`History::push_in`] with the channel sidebar.
    pub fn push(&mut self, target: NavTarget) {
        self.push_in(target, None);
    }

    /// Records an open that is not a back or forward step, shown beside side list `side`:
    /// drops the entries after the current one, keeps at most [`HISTORY_CAP`]. The current
    /// entry again changes nothing.
    pub fn push_in(&mut self, target: NavTarget, side: Option<ViewKind>) {
        let entry = (target, side);
        if self.entries.get(self.index) == Some(&entry) {
            return;
        }
        if !self.entries.is_empty() {
            self.entries.truncate(self.index + 1);
        }
        self.entries.push(entry);
        if self.entries.len() > HISTORY_CAP {
            self.entries.remove(0);
        }
        self.index = self.entries.len() - 1;
    }

    /// Steps back; the entry to open.
    pub fn back(&mut self) -> Option<NavTarget> {
        if !self.can_back() {
            return None;
        }
        self.index -= 1;
        self.current().cloned()
    }

    /// Steps forward; the entry to open.
    pub fn forward(&mut self) -> Option<NavTarget> {
        if !self.can_forward() {
            return None;
        }
        self.index += 1;
        self.current().cloned()
    }

    pub fn can_back(&self) -> bool {
        self.index > 0
    }

    pub fn can_forward(&self) -> bool {
        self.index + 1 < self.entries.len()
    }

    /// The entry shown.
    pub fn current(&self) -> Option<&NavTarget> {
        self.entries.get(self.index).map(|e| &e.0)
    }

    /// The side list shown with the current entry; `None` for the channel sidebar.
    pub fn current_side(&self) -> Option<ViewKind> {
        self.entries.get(self.index).and_then(|e| e.1)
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

    fn conv(id: &str) -> NavTarget {
        NavTarget::Conversation(id.into())
    }

    fn row(id: &str, unread: bool, mentions: u32, hidden: bool) -> ChannelRow {
        ChannelRow {
            id: id.into(),
            name: id.into(),
            kind: ChannelKind::Channel,
            unread,
            mentions,
            avatar: None,
            has_draft: false,
            member_count: 0,
            muted: false,
            presence: None,
            collapsed_hidden: hidden,
            starred: false,
            a11y_label: String::new(),
            status: None,
            general: false,
        }
    }

    fn section(id: &str, collapsed: bool, rows: Vec<ChannelRow>) -> SidebarSection {
        SidebarSection {
            title: id.into(),
            rows,
            id: id.into(),
            kind: SectionKind::Custom,
            collapsed,
            can_rename: true,
            can_delete: true,
        }
    }

    fn view(sections: Vec<SidebarSection>) -> ViewState {
        ViewState {
            sections,
            ..ViewState::default()
        }
    }

    #[test]
    fn next_row_skips_collapsed_hidden() {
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
        assert!(!h.can_back() && !h.can_forward());
        for id in ["A", "B", "C"] {
            h.push(conv(id));
        }
        // The same place again is not a new entry.
        h.push(conv("C"));
        assert_eq!(h.len(), 3);
        assert_eq!(h.back(), Some(conv("B")));
        assert_eq!(h.back(), Some(conv("A")));
        assert_eq!(h.back(), None);
        assert_eq!(h.forward(), Some(conv("B")));
        assert!(h.can_back() && h.can_forward());
        h.push(conv("D"));
        assert!(!h.can_forward());
        assert_eq!(h.len(), 3);
        assert_eq!(h.back(), Some(conv("B")));
        assert_eq!(h.back(), Some(conv("A")));
    }

    #[test]
    fn history_caps_at_50() {
        let mut h = History::default();
        for i in 0..60 {
            h.push(conv(&format!("C{i}")));
        }
        assert_eq!(h.len(), HISTORY_CAP);
        assert_eq!(h.current(), Some(&conv("C59")));
        let mut oldest = None;
        while let Some(t) = h.back() {
            oldest = Some(t);
        }
        assert_eq!(oldest, Some(conv("C10")));
    }
}
