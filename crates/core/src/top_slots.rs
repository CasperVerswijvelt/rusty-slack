//! The sidebar's top group: which of its items can be hidden (`Settings::hidden_top`), and how
//! the group splits into what the sidebar draws and what the rail's More menu lists.

use crate::{TopItem, ViewKind};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TopSlot {
    Unreads,
    Threads,
    Later,
    Drafts,
    People,
}

impl TopSlot {
    /// In the sidebar's order.
    pub const ALL: [TopSlot; 5] = [
        TopSlot::Unreads,
        TopSlot::Threads,
        TopSlot::Later,
        TopSlot::Drafts,
        TopSlot::People,
    ];

    /// The item that opens `kind`; "Drafts & sent" also opens the tabs of that view.
    pub fn of(kind: ViewKind) -> Option<TopSlot> {
        match kind {
            ViewKind::Unreads => Some(Self::Unreads),
            ViewKind::Threads => Some(Self::Threads),
            ViewKind::Later(_) => Some(Self::Later),
            ViewKind::Drafts(_) | ViewKind::Scheduled => Some(Self::Drafts),
            ViewKind::People => Some(Self::People),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Unreads => "Unread messages",
            Self::Threads => "Threads",
            Self::Later => "Later",
            Self::Drafts => "Drafts & sent",
            Self::People => "People",
        }
    }
}

/// `items` as the sidebar draws them, then the ones `hidden` takes out of it.
pub(crate) fn split(items: Vec<TopItem>, hidden: &[TopSlot]) -> (Vec<TopItem>, Vec<TopItem>) {
    let out = |i: &TopItem| TopSlot::of(i.kind).is_some_and(|s| hidden.contains(&s));
    let (gone, shown) = items.into_iter().partition(out);
    (shown, gone)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DraftsTab, LaterTab};

    #[test]
    fn hidden_items_leave_the_group_and_are_kept_aside() {
        let item = |kind| TopItem {
            kind,
            title: String::new(),
            bold: false,
            count: 0,
            plain: 0,
        };
        let items = [
            ViewKind::Unreads,
            ViewKind::Later(LaterTab::InProgress),
            ViewKind::Drafts(DraftsTab::Sent),
        ];
        let hidden = [TopSlot::Later, TopSlot::Drafts];
        let (shown, gone) = split(items.map(item).to_vec(), &hidden);
        assert_eq!(shown, [item(ViewKind::Unreads)]);
        assert_eq!(gone, [item(items[1]), item(items[2])]);
    }
}
