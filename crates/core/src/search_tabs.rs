//! What the open search shows: one tab per kind of result.

use crate::channels::{BrowserRow, PersonRow};
use crate::files::FileItem;
use crate::search::Filter;
use crate::search_filters::{FilterChip, PeopleOptions};
use crate::search_state::SearchRow;
use crate::search_state::left_out::LeftOut;
use slack_api::SearchSort;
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

    /// The page with every word and filter cleared.
    pub fn blank_text(self) -> &'static str {
        match self {
            SearchTab::Messages | SearchTab::Files => "Type a word or pick a filter to search.",
            SearchTab::Channels | SearchTab::People => "Type a name to search.",
        }
    }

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
    /// Numbers the request answered last, 0 before the first; a failed one is not counted.
    /// An answer may leave `page` as it was (a page asked again after a delete).
    pub answered: u64,
    /// Counts the requests that ended, failed ones too.
    pub settled: u64,
    /// Only part of what is searched is known (the channel list failed on a later page), so
    /// an empty tab proves nothing.
    pub partial: bool,
}

impl TabState {
    /// "1,469"; `None` until known.
    pub fn total_label(&self) -> Option<String> {
        self.total.map(grouped)
    }

    /// The footer under the last result while a page loads.
    pub fn loading_more_label(&self) -> &'static str {
        "Loading more\u{2026}"
    }

    /// The list shows its end (`at_end`) with more results out there and nothing asked for
    /// since the last answer (`asked`, [`TabState::answered`] as of the last ask): ask for page
    /// `page + 1`. A failed page is not asked again here; the retry button does.
    pub fn wants_more(&self, at_end: bool, asked: Option<u64>) -> bool {
        at_end && self.status == SearchStatus::Done && self.has_more && asked != Some(self.answered)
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
    /// The order of Messages and Files.
    pub sort: SearchSort,
    /// The shown tab's filters, read from `query`; none on People.
    pub chips: Vec<FilterChip>,
    /// The answer to the last [`crate::Command::SearchPeopleOptions`] for this query.
    pub people_options: Option<PeopleOptions>,
    pub tabs: SearchTabs,
    /// What the channels left out of search hide.
    pub left_out: LeftOut,
}

impl SearchView {
    /// What to say once the shown tab has its first answer: "12 results", "No files found".
    /// Nothing while it loads or with no query; an error is an alert on screen.
    pub fn settled_said(&self) -> Option<String> {
        let state = self.current();
        if self.query.is_empty() || state.status != SearchStatus::Done {
            return None;
        }
        let loaded = match self.tab {
            SearchTab::Messages => self.tabs.messages.rows.len(),
            SearchTab::Files => self.tabs.files.rows.len(),
            SearchTab::Channels => self.tabs.channels.rows.len(),
            SearchTab::People => self.tabs.people.rows.len(),
        };
        // Nothing shows, yet something was found: the line says why.
        let hidden = self.left_out_line().filter(|_| self.all_hidden());
        hidden.or_else(|| Some(count_said(self.tab, state, loaded)))
    }

    pub fn state(&self, tab: SearchTab) -> &TabState {
        match tab {
            SearchTab::Messages => &self.tabs.messages.state,
            SearchTab::Files => &self.tabs.files.state,
            SearchTab::Channels => &self.tabs.channels.state,
            SearchTab::People => &self.tabs.people.state,
        }
    }

    /// A filter narrows the shown tab, so "Clear filters" is offered. `with:` has no chip.
    pub fn filtered(&self) -> bool {
        let with = || {
            let filters = crate::search::parse(&self.query).filters;
            filters.iter().any(|f| matches!(f, Filter::With { .. }))
        };
        let listed = matches!(self.tab, SearchTab::Messages | SearchTab::Files);
        self.chips.iter().any(|c| c.active) || (listed && with())
    }

    /// The state of the tab shown.
    pub fn current(&self) -> &TabState {
        self.state(self.tab)
    }

    /// The header title: `Search results for "query"`, "Search" once everything is cleared.
    pub fn title(&self) -> String {
        if self.query.is_empty() {
            return "Search".into();
        }
        format!("Search results for \"{}\"", self.query)
    }
}

/// The title bar field's placeholder: "Search Acme", or "Search" without a workspace name.
pub fn search_placeholder(workspace: &str) -> String {
    format!("Search {workspace}").trim_end().to_owned()
}

/// The count of an answered tab that holds `loaded` rows.
fn count_said(tab: SearchTab, state: &TabState, loaded: usize) -> String {
    // A total may still be unknown, or count what is not loaded yet.
    let total = state.total.unwrap_or(loaded as u32);
    let part = state.has_more || state.partial;
    let so_far = match state.total.is_none() && part {
        true => " so far",
        false => "",
    };
    match total {
        0 if state.partial => "Nothing found in part of the list".into(),
        0 => tab.empty_text().into(),
        1 => format!("1 result{so_far}"),
        n => format!("{} results{so_far}", grouped(n)),
    }
}

/// `n` with thousands separated by commas (en-US).
pub(crate) fn grouped(n: u32) -> String {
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
            answered: 1,
            settled: 1,
            partial: false,
        }
    }

    #[test]
    fn total_groups_thousands() {
        assert_eq!(
            done(Some(1469), false).total_label().as_deref(),
            Some("1,469")
        );
        assert_eq!(done(None, false).total_label(), None);
    }

    #[test]
    fn wants_more_asks_once_at_the_end() {
        let mut v = done(Some(40), true);
        assert!(v.wants_more(true, None));
        assert!(!v.wants_more(false, None), "not at the end");
        assert!(!v.wants_more(true, Some(1)), "asked, no answer yet");
        v.answered = 2;
        assert!(
            v.wants_more(true, Some(1)),
            "answered, also with no new page"
        );
        v.status = SearchStatus::Loading;
        assert!(!v.wants_more(true, None));
        v.status = SearchStatus::Error("no".into());
        assert!(!v.wants_more(true, Some(1)), "retry is the button's");
        v.status = SearchStatus::Done;
        v.has_more = false;
        assert!(!v.wants_more(true, None));
    }

    #[test]
    fn a_settled_search_says_its_count() {
        let mut v = SearchView {
            query: "ship".into(),
            ..SearchView::default()
        };
        v.tabs.messages.state = done(Some(1469), false);
        assert_eq!(v.settled_said().as_deref(), Some("1,469 results"));
        v.tabs.messages.state.total = Some(1);
        assert_eq!(v.settled_said().as_deref(), Some("1 result"));
        v.tabs.messages.state.total = Some(0);
        assert_eq!(v.settled_said().as_deref(), Some("No messages found"));
        v.tabs.messages.state.partial = true;
        assert_eq!(
            v.settled_said().as_deref(),
            Some("Nothing found in part of the list")
        );
        for status in [SearchStatus::Loading, SearchStatus::Error("no".into())] {
            v.tabs.messages.state.status = status;
            assert_eq!(v.settled_said(), None);
        }
        v.tabs.messages.state = done(Some(3), false);
        v.query.clear();
        assert_eq!(v.settled_said(), None, "nothing was asked");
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
        assert_eq!(SearchView::default().title(), "Search");
        assert_eq!(search_placeholder("Acme"), "Search Acme");
        assert_eq!(search_placeholder(""), "Search");
    }

    fn said_of(total: Option<u32>, loaded: usize, has_more: bool) -> String {
        count_said(SearchTab::Messages, &done(total, has_more), loaded)
    }

    #[test]
    fn a_partly_loaded_list_is_counted_so_far() {
        let part = TabState {
            partial: true,
            ..done(None, false)
        };
        assert_eq!(
            count_said(SearchTab::Channels, &part, 3),
            "3 results so far"
        );
    }

    #[test]
    fn an_unknown_total_is_not_said_as_the_loaded_count() {
        assert_eq!(said_of(None, 20, true), "20 results so far");
        assert_eq!(said_of(None, 1, true), "1 result so far");
        assert_eq!(said_of(None, 20, false), "20 results");
    }
}
