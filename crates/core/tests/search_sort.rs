//! The order of search results: what a sort change refetches, keeps and drops.

use slack_core::*;

mod search_support;
use search_support::*;

use SearchSort::{Newest, Oldest, Relevant};

fn refine(r: &Run, query: &str, sort: SearchSort) {
    r.core.send(Command::RefineSearch {
        query: query.into(),
        sort,
    });
}

/// Sends a refinement and waits until the shown tab no longer loads.
async fn refined(r: &Run, query: &str, sort: SearchSort) -> SearchView {
    refine(r, query, sort);
    r.barrier().await;
    r.found(|s| s.query == query && s.sort == sort && s.current().status != SearchStatus::Loading)
        .await
}

fn texts(s: &SearchView) -> Vec<String> {
    let rows = s.tabs.messages.rows.iter();
    rows.map(|r| {
        let spans = r.spans.iter();
        spans
            .map(|s| match &s.span {
                Span::Text { text, .. } => text.as_str(),
                _ => "",
            })
            .collect()
    })
    .collect()
}

#[tokio::test(start_paused = true)]
async fn sort_change_refetches_from_page_one_and_drops_the_old_answer() {
    let r = start().await;
    r.search("lunch", SearchTab::Messages, 1).await;
    let gate = r.s.gate("messages lunch|2");
    r.send("lunch", SearchTab::Messages, 2);
    r.s.take();
    let s = refined(&r, "lunch", Newest).await;
    assert_eq!(r.s.take(), ["messages lunch|2", "messages lunch|1 newest"]);
    assert_eq!(texts(&s), ["newest", "newest"]);
    assert_eq!(s.tabs.messages.state.page, 1);
    gate.add_permits(1);
    r.barrier().await;
    let late = r.found(|_| true).await;
    assert_eq!(late.tabs.messages, s.tabs.messages);
    let s = r.search("lunch", SearchTab::Messages, 2).await;
    assert_eq!(r.s.take(), ["messages lunch|2 newest"]);
    assert_eq!(s.tabs.messages.rows.len(), 4);
}

#[tokio::test(start_paused = true)]
async fn sort_change_reloads_the_other_tab_on_visit() {
    let r = start().await;
    r.search("lunch", SearchTab::Files, 1).await;
    r.search("lunch", SearchTab::Messages, 1).await;
    r.s.take();
    let s = refined(&r, "lunch", Oldest).await;
    assert_eq!(r.s.take(), ["messages lunch|1 oldest"]);
    assert_eq!(s.tabs.files.state, TabState::default());
    assert!(s.tabs.files.rows.is_empty());
    r.search("lunch", SearchTab::Files, 1).await;
    assert_eq!(r.s.take(), ["search.files lunch|1 oldest"]);
}

#[tokio::test(start_paused = true)]
async fn files_relevant_uses_modules_newest_uses_search_files() {
    let r = start().await;
    r.search("q", SearchTab::Files, 1).await;
    assert_eq!(r.s.take(), ["files q|1"]);
    let s = refined(&r, "q", Newest).await;
    assert_eq!(r.s.take(), ["search.files q|1 newest"]);
    assert_eq!(file_ids(&s), ["S1"]);
    // The rows look the same in every order: without the place.
    assert_eq!(s.tabs.files.rows[0].title, "");
    let s = refined(&r, "q", Relevant).await;
    assert_eq!(r.s.take(), ["files q|1"]);
    assert_eq!(file_ids(&s), ["F1"]);
    assert_eq!(s.tabs.files.rows[0].title, "");
    // The order it has already: nothing to do.
    refined(&r, "q", Relevant).await;
    assert!(r.s.take().is_empty());
}

#[tokio::test(start_paused = true)]
async fn page_two_loads_after_a_sort_change() {
    let r = start().await;
    r.search("q", SearchTab::Files, 1).await;
    refined(&r, "q", Oldest).await;
    r.s.take();
    let s = r.search("q", SearchTab::Files, 2).await;
    assert_eq!(r.s.take(), ["search.files q|2 oldest"]);
    assert_eq!(file_ids(&s), ["S1", "S2"]);
}

#[tokio::test(start_paused = true)]
async fn new_query_keeps_the_sort() {
    let r = start().await;
    r.search("lunch", SearchTab::Messages, 1).await;
    refined(&r, "lunch", Newest).await;
    r.s.take();
    let s = r.search("dinner", SearchTab::Messages, 1).await;
    assert_eq!(s.sort, Newest);
    assert_eq!(r.s.take(), ["messages dinner|1 newest"]);
    let s = refined(&r, "supper", Newest).await;
    assert_eq!((s.sort, s.tab), (Newest, SearchTab::Messages));
    assert_eq!(r.s.take(), ["messages supper|1 newest"]);
}

#[tokio::test(start_paused = true)]
async fn back_restores_rows_and_sort() {
    let r = start().await;
    r.core.send(Command::OpenChannel("C1".into()));
    r.search("lunch", SearchTab::Messages, 1).await;
    let before = refined(&r, "lunch", Newest).await;
    r.core.send(Command::OpenChannel("C2".into()));
    r.until(|v| v.search.is_none()).await;
    r.s.take();
    r.core.send(Command::Back);
    let s = r.found(|_| true).await;
    assert_eq!(s.sort, Newest);
    assert_eq!(s.tabs.messages, before.tabs.messages);
    assert!(r.s.take().is_empty());
    // Closing the results ends the sort.
    r.core.send(Command::CloseSearch);
    r.until(|v| v.search.is_none()).await;
    let s = r.search("lunch", SearchTab::Messages, 1).await;
    assert_eq!(s.sort, Relevant);
}

#[tokio::test(start_paused = true)]
async fn clearing_everything_drops_the_late_answer() {
    let r = start().await;
    let gate = r.s.gate("messages lunch|1");
    r.send("lunch", SearchTab::Messages, 1);
    refine(&r, "  ", Relevant);
    r.barrier().await;
    gate.add_permits(1);
    r.barrier().await;
    let s = r.found(|_| true).await;
    assert_eq!(s.query, "");
    for tab in SearchTab::ALL {
        assert_eq!(*s.state(tab), TabState::default(), "{tab:?}");
    }
    assert!(s.tabs.messages.rows.is_empty());
    r.s.take();
    for tab in SearchTab::ALL {
        r.send("", tab, 1);
        r.barrier().await;
        let s = r.found(|s| s.tab == tab).await;
        assert_eq!(*s.state(tab), TabState::default(), "{tab:?}");
    }
    assert!(r.s.take().is_empty());
    assert_eq!(r.core.view().searches, ["lunch"]);
    // A query typed afterwards searches again.
    let s = r.search("dinner", SearchTab::Messages, 1).await;
    assert_eq!(s.tabs.messages.rows.len(), 2);
}

#[tokio::test(start_paused = true)]
async fn refine_adds_no_recent_search() {
    let r = start().await;
    r.search("lunch", SearchTab::Messages, 1).await;
    refined(&r, "lunch from:@me", Newest).await;
    assert_eq!(r.core.view().searches, ["lunch"]);
}

#[tokio::test(start_paused = true)]
async fn sort_change_keeps_channels_and_people() {
    let r = start().await;
    r.search("plan", SearchTab::Channels, 1).await;
    r.search("plan", SearchTab::People, 1).await;
    let before = r.search("plan", SearchTab::Messages, 1).await;
    r.s.take();
    let s = refined(&r, "plan", Newest).await;
    assert_eq!(r.s.take(), ["messages plan|1 newest"]);
    assert_eq!(s.tabs.channels, before.tabs.channels);
    assert_eq!(s.tabs.people, before.tabs.people);
    assert!(!s.tabs.channels.rows.is_empty() && !s.tabs.people.rows.is_empty());
}

#[tokio::test(start_paused = true)]
async fn sort_change_after_a_failed_page_and_during_page_two() {
    let r = start().await;
    r.search("lunch", SearchTab::Messages, 1).await;
    r.s.fail("messages lunch|2");
    let s = r.search("lunch", SearchTab::Messages, 2).await;
    assert!(matches!(s.current().status, SearchStatus::Error(_)));
    let s = refined(&r, "lunch", Newest).await;
    assert_eq!(s.current().status, SearchStatus::Done);
    assert_eq!(
        (s.tabs.messages.state.page, s.tabs.messages.rows.len()),
        (1, 2)
    );

    let gate = r.s.gate("messages lunch|2 newest");
    r.send("lunch", SearchTab::Messages, 2);
    let s = refined(&r, "lunch", Oldest).await;
    gate.add_permits(1);
    r.barrier().await;
    let late = r.found(|_| true).await;
    assert_eq!(late.tabs.messages, s.tabs.messages);
    assert_eq!(texts(&late), ["oldest", "oldest"]);
    assert_eq!(late.tabs.messages.state.page, 1);
}
