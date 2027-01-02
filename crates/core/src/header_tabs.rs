//! The tabs under a conversation's header: which show and in what order. Yours, on this computer,
//! per conversation. Kept by `sync/header_tabs.rs`.

use crate::a11y::place_said;
use crate::arrange::{Side, moved, stepped};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeaderTab {
    /// Always first and shown.
    Messages,
    Files,
    Pins,
}

impl HeaderTab {
    const ALL: [HeaderTab; 3] = [HeaderTab::Messages, HeaderTab::Files, HeaderTab::Pins];

    pub fn label(self) -> &'static str {
        match self {
            HeaderTab::Messages => "Messages",
            HeaderTab::Files => "Files and links",
            HeaderTab::Pins => "Pins",
        }
    }

    /// Its name in keys and in the kept value.
    pub fn id(self) -> &'static str {
        match self {
            HeaderTab::Messages => "messages",
            HeaderTab::Files => "files",
            HeaderTab::Pins => "pins",
        }
    }

    pub fn from_id(id: &str) -> Option<HeaderTab> {
        HeaderTab::ALL.into_iter().find(|t| t.id() == id)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabChange {
    /// Shows or hides a tab.
    Show(HeaderTab, bool),
    /// Puts the first tab on that side of the second.
    Move(HeaderTab, HeaderTab, Side),
}

/// A tab's row in "Edit tabs".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TabRow {
    pub tab: HeaderTab,
    pub shown: bool,
    pub can_hide: bool,
    /// The row above, and below: where a one step move goes.
    pub up: Option<(HeaderTab, Side)>,
    pub down: Option<(HeaderTab, Side)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TabLayout {
    /// Every tab once, Messages first, with whether it shows.
    tabs: [(HeaderTab, bool); 3],
}

impl Default for TabLayout {
    fn default() -> Self {
        TabLayout {
            tabs: HeaderTab::ALL.map(|t| (t, true)),
        }
    }
}

impl TabLayout {
    fn order(&self) -> [HeaderTab; 3] {
        self.tabs.map(|t| t.0)
    }

    fn is_shown(&self, tab: HeaderTab) -> bool {
        self.tabs.contains(&(tab, true))
    }

    /// The tabs of the header, in order. "Files and links" shows while it is open, hidden or
    /// not: its tab is the way back.
    pub fn shown(&self, files_open: bool) -> Vec<HeaderTab> {
        let open = |t| files_open && t == HeaderTab::Files;
        let tabs = self.tabs.into_iter();
        let tabs = tabs.filter(|&(t, shown)| shown || open(t));
        tabs.map(|t| t.0).collect()
    }

    /// Every tab, hidden ones too, in order.
    pub fn rows(&self) -> Vec<TabRow> {
        let order = self.order();
        // Messages neither moves nor gives up its place.
        let movable = &order[1..];
        let row = |&(tab, shown): &(HeaderTab, bool)| TabRow {
            tab,
            shown,
            can_hide: tab != HeaderTab::Messages,
            up: stepped(movable, &tab, true),
            down: stepped(movable, &tab, false),
        };
        self.tabs.iter().map(row).collect()
    }

    /// Whether anything changed. Messages stays as it is, and first.
    pub fn apply(&mut self, change: TabChange) -> bool {
        let was = *self;
        match change {
            TabChange::Show(tab, shown) if tab != HeaderTab::Messages => {
                for t in self.tabs.iter_mut().filter(|t| t.0 == tab) {
                    t.1 = shown;
                }
            }
            TabChange::Move(tab, anchor, side)
                if tab != HeaderTab::Messages
                    && (anchor, side) != (HeaderTab::Messages, Side::Before) =>
            {
                let order = moved(&self.order(), &tab, &anchor, side);
                let next = |i: usize| (order[i], was.is_shown(order[i]));
                self.tabs = std::array::from_fn(next);
            }
            _ => {}
        }
        *self != was
    }

    /// What a screen reader is told of `change`, made to this layout.
    pub fn said(&self, change: TabChange) -> String {
        match change {
            TabChange::Show(tab, shown) => {
                let now = if shown { "shown" } else { "hidden" };
                format!("{} {now}", tab.label())
            }
            TabChange::Move(tab, ..) => {
                let mut next = *self;
                next.apply(change);
                let at = next.order().iter().position(|t| *t == tab).unwrap_or(0);
                place_said(tab.label(), at, next.tabs.len())
            }
        }
    }

    /// The kept value: the tabs after Messages, a hidden one with a `-`.
    pub fn pref(&self) -> String {
        let word = |&(t, shown): &(HeaderTab, bool)| {
            let hidden = if shown { "" } else { "-" };
            format!("{hidden}{}", t.id())
        };
        let words: Vec<String> = self.tabs[1..].iter().map(word).collect();
        words.join(",")
    }

    /// What is unknown or repeated is skipped, and a tab the value lacks shows, after the rest.
    pub fn from_pref(value: &str) -> TabLayout {
        let mut tabs = vec![(HeaderTab::Messages, true)];
        let kept = value.split(',').filter_map(|word| {
            let id = word.strip_prefix('-');
            Some((HeaderTab::from_id(id.unwrap_or(word))?, id.is_none()))
        });
        let missing = HeaderTab::ALL.map(|t| (t, true));
        for (tab, shown) in kept.chain(missing) {
            if tabs.iter().all(|t| t.0 != tab) {
                tabs.push((tab, shown));
            }
        }
        TabLayout {
            tabs: std::array::from_fn(|i| tabs[i]),
        }
    }
}
