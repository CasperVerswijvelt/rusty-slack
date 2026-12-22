//! What the open search shows: one tab per kind of result.

use crate::channels::{BrowserRow, PersonRow};
use crate::files::FileItem;
use crate::search_state::SearchRow;
use std::sync::Arc;

/// A tab of the results, in the order shown.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SearchTab {
    #[default]
    Messages,
    Files,
    Channels,
    People,
}

impl SearchTab {
    pub const ALL: [SearchTab; 4] = [
        SearchTab::Messages,
        SearchTab::Files,
        SearchTab::Channels,
        SearchTab::People,
    ];

    /// What an answer with no rows says on this tab.
    pub fn empty_text(self) -> &'static str {
        match self {
            SearchTab::Messages => "No messages found",
            SearchTab::Files => "No files found",
            SearchTab::Channels => "No channels found",
            SearchTab::People => "No people found",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum SearchStatus {
    /// Not opened yet for this query. Never the selected tab.
    #[default]
    Idle,
    Loading,
    Done,
    /// Plain words for the user.
    Error(String),
}

/// How far a tab is loaded.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TabState {
    pub status: SearchStatus,
    /// Results in all pages; `None` until known.
    pub total: Option<u32>,
    /// Another page exists: [`crate::Command::Search`] with the next page appends it.
    pub has_more: bool,
    /// The last page loaded, 0 before the first. The next page, and the retry of a failed
    /// one, is `page + 1`.
    pub page: u32,
}

impl TabState {
    /// "1,469"; `None` until known.
    pub fn total_label(&self) -> Option<String> {
        self.total.map(grouped)
    }

    /// "1 result", "1,469 results"; empty until known.
    pub fn count_label(&self) -> String {
        match self.total {
            None => String::new(),
            Some(1) => "1 result".into(),
            Some(n) => format!("{} results", grouped(n)),
        }
    }

    /// What the header says next to the query: "Searching\u{2026}" before the first page, the count
    /// once there is one, nothing after a failure.
    pub fn header_label(&self) -> String {
        match &self.status {
            SearchStatus::Loading if self.page == 0 => "Searching\u{2026}".into(),
            SearchStatus::Error(_) => String::new(),
            _ => self.count_label(),
        }
    }

    /// The footer under the last result while a page loads.
    pub fn loading_more_label(&self) -> &'static str {
        "Loading more\u{2026}"
    }

    /// The list shows its end (`at_end`) with more results out there and the next page not
    /// asked for yet (`asked`, the page last asked for): ask for it. A failed page is not
    /// asked again here; the retry button does.
    pub fn wants_more(&self, at_end: bool, asked: Option<u32>) -> bool {
        at_end && self.status == SearchStatus::Done && self.has_more && asked != Some(self.page + 1)
    }

    /// The first page failed: nothing is loaded.
    pub(crate) fn first_failed(&self) -> bool {
        self.page == 0 && matches!(self.status, SearchStatus::Error(_))
    }
}

/// One tab, ready to draw.
#[derive(Debug, Clone, PartialEq)]
pub struct TabView<T> {
    pub state: TabState,
    /// Loaded results, page order. Shared until they change.
    pub rows: Arc<Vec<T>>,
}

impl<T> Default for TabView<T> {
    fn default() -> Self {
        TabView {
            state: TabState::default(),
            rows: Arc::default(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SearchTabs {
    pub messages: TabView<SearchRow>,
    /// [`FileItem::title`] is empty: a search does not say where a file was shared. Downloads
    /// are in [`crate::ViewState::downloads`], as for the Files view.
    pub files: TabView<FileItem>,
    /// Channels you are in show at once, the others when the channel list is loaded. `Done`
    /// without a `total`: only part of the list loaded ([`crate::Browser::partial`]).
    pub channels: TabView<BrowserRow>,
    pub people: TabView<PersonRow>,
}

/// The open search.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SearchView {
    /// As typed.
    pub query: String,
    /// The tab shown.
    pub tab: SearchTab,
    pub tabs: SearchTabs,
}

impl SearchView {
    pub fn state(&self, tab: SearchTab) -> &TabState {
        match tab {
            SearchTab::Messages => &self.tabs.messages.state,
            SearchTab::Files => &self.tabs.files.state,
            SearchTab::Channels => &self.tabs.channels.state,
            SearchTab::People => &self.tabs.people.state,
        }
    }

    /// The state of the tab shown.
    pub fn current(&self) -> &TabState {
        self.state(self.tab)
    }

    /// The header title: `Search results for "query"`.
    pub fn title(&self) -> String {
        format!("Search results for \"{}\"", self.query)
    }
}

/// The title bar field's placeholder: "Search Acme", or "Search" without a workspace name.
pub fn search_placeholder(workspace: &str) -> String {
    format!("Search {workspace}").trim_end().to_owned()
}

/// `n` with thousands separated by commas (en-US).
fn grouped(n: u32) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn done(total: Option<u32>, has_more: bool) -> TabState {
        TabState {
            status: SearchStatus::Done,
            total,
            has_more,
            page: 1,
        }
    }

    #[test]
    fn counts_group_thousands() {
        let v = |total| done(Some(total), false);
        assert_eq!(v(1).count_label(), "1 result");
        assert_eq!(v(42).count_label(), "42 results");
        assert_eq!(v(1000).count_label(), "1,000 results");
        assert_eq!(v(1469).count_label(), "1,469 results");
        assert_eq!(v(1_234_567).count_label(), "1,234,567 results");
        assert_eq!(v(1469).total_label().as_deref(), Some("1,469"));
        assert_eq!(done(None, false).count_label(), "");
        assert_eq!(done(None, false).total_label(), None);
    }

    #[test]
    fn header_says_what_is_going_on() {
        let mut v = TabState {
            status: SearchStatus::Loading,
            ..TabState::default()
        };
        assert_eq!(v.header_label(), "Searching\u{2026}");
        v.page = 1;
        v.total = Some(40);
        assert_eq!(v.header_label(), "40 results");
        v.status = SearchStatus::Error("no".into());
        assert_eq!(v.header_label(), "");
    }

    #[test]
    fn wants_more_asks_once_at_the_end() {
        let mut v = done(Some(40), true);
        assert!(v.wants_more(true, None));
        assert!(!v.wants_more(false, None), "not at the end");
        assert!(!v.wants_more(true, Some(2)), "page 2 already asked");
        assert!(v.wants_more(true, Some(1)));
        v.status = SearchStatus::Loading;
        assert!(!v.wants_more(true, None));
        v.status = SearchStatus::Error("no".into());
        assert!(!v.wants_more(true, Some(1)), "retry is the button's");
        v.status = SearchStatus::Done;
        v.has_more = false;
        assert!(!v.wants_more(true, None));
    }

    #[test]
    fn each_tab_has_its_own_empty_text() {
        let texts: Vec<_> = SearchTab::ALL.iter().map(|t| t.empty_text()).collect();
        assert_eq!(
            texts,
            [
                "No messages found",
                "No files found",
                "No channels found",
                "No people found"
            ]
        );
    }

    #[test]
    fn title_and_placeholder() {
        let v = SearchView {
            query: "in:#dev ship".into(),
            ..SearchView::default()
        };
        assert_eq!(v.title(), "Search results for \"in:#dev ship\"");
        assert_eq!(search_placeholder("Acme"), "Search Acme");
        assert_eq!(search_placeholder(""), "Search");
    }
}
