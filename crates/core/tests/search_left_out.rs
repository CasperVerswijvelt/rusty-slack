//! Channels left out of search results, over the running core and a fake source: every message
//! of the fake is in #general (C1), two pages of two. No network.

use slack_core::*;

mod search_support;
use search_support::*;

fn left_out(ids: &[&str]) -> Command {
    let ids = ids.iter().map(|s| s.to_string()).collect();
    Command::LeftOut(LeftOutCommand::Channels(ids))
}

async fn leave_out(r: &Run, ids: &[&str]) -> SearchView {
    r.core.send(left_out(ids));
    r.barrier().await;
    r.found(|_| true).await
}

#[tokio::test(start_paused = true)]
async fn a_page_hidden_whole_is_counted_and_waits_for_a_press() {
    let r = start().await;
    r.core.send(left_out(&["C1"]));
    let s = r.search("plan", SearchTab::Messages, 1).await;
    assert!(s.tabs.messages.rows.is_empty() && s.all_hidden());
    assert_eq!(s.tabs.messages.state.total, Some(4), "Slack's total stays");
    let hidden = "2 loaded results from channels you left out are hidden";
    assert_eq!(s.left_out_line().as_deref(), Some(hidden));
    assert_eq!(s.settled_said().as_deref(), Some(hidden));
    assert!(!s.wants_more(true, None), "not by itself");
    assert!(s.offers_load_more());

    let s = r.search("plan", SearchTab::Messages, 2).await;
    assert_eq!(s.hidden().count, 4);
    assert!(!s.offers_load_more(), "the last page");

    // Changing the list applies to the results on screen.
    let s = leave_out(&r, &[]).await;
    assert_eq!(s.tabs.messages.rows.len(), 4);
    assert_eq!(s.left_out_line(), None);
}

#[tokio::test(start_paused = true)]
async fn show_lasts_as_long_as_the_query_text() {
    let r = start().await;
    r.core.send(left_out(&["C1"]));
    r.search("plan", SearchTab::Messages, 1).await;
    r.core.send(Command::LeftOut(LeftOutCommand::Show(true)));
    let s = r.found(|s| s.left_out.shown).await;
    assert_eq!(s.tabs.messages.rows.len(), 2);
    let included = "2 loaded results from channels you left out are included";
    assert_eq!(s.left_out_line().as_deref(), Some(included));
    assert!(s.wants_more(true, None), "shown rows page by themselves");

    // Another order, another tab, closed and opened again, submitted again after closing.
    r.core.send(Command::RefineSearch {
        query: "plan".into(),
        sort: SearchSort::Newest,
    });
    r.barrier().await;
    let s = r.search("plan", SearchTab::Files, 1).await;
    assert!(s.left_out.shown);
    r.core.send(Command::OpenChannel("C1".into()));
    r.until(|v| v.search.is_none()).await;
    r.core.send(Command::Back);
    r.barrier().await;
    assert!(r.found(|_| true).await.left_out.shown);
    r.core.send(Command::CloseSearch);
    assert!(
        r.search("plan", SearchTab::Messages, 1)
            .await
            .left_out
            .shown
    );

    let s = r.search("other", SearchTab::Messages, 1).await;
    assert!(!s.left_out.shown && s.all_hidden());
    assert!(
        !r.search("plan", SearchTab::Messages, 1)
            .await
            .left_out
            .shown
    );
}

#[tokio::test(start_paused = true)]
async fn files_are_filtered_and_in_shows_the_channel() {
    let r = start().await;
    r.core.send(left_out(&["C1"]));
    // The sorted file search says the channel each file is in.
    r.search("plan", SearchTab::Messages, 1).await;
    r.core.send(Command::RefineSearch {
        query: "plan".into(),
        sort: SearchSort::Newest,
    });
    r.barrier().await;
    let s = r.search("plan", SearchTab::Files, 1).await;
    assert!(s.tabs.files.rows.is_empty() && s.all_hidden());
    assert_eq!(s.hidden().count, 1);
    assert_eq!(
        s.left_out_line().as_deref(),
        Some("1 loaded result from channels you left out is hidden")
    );

    let s = r.search("plan in:#general", SearchTab::Messages, 1).await;
    assert_eq!(s.tabs.messages.rows.len(), 2);
    assert_eq!(s.left_out_line(), None);
}

#[tokio::test(start_paused = true)]
async fn in_the_default_order_files_have_no_place_and_the_tab_says_so() {
    let r = start().await;
    let s = r.search("plan", SearchTab::Files, 1).await;
    assert_eq!(s.left_out_line(), None, "nothing left out");
    let s = leave_out(&r, &["C1"]).await;
    assert_eq!(s.tabs.files.rows.len(), 1, "it stays");
    assert_eq!(s.hidden().count, 0);
    let unplaced = "Slack does not say where these files were shared, \
                    so some may be from channels you left out";
    assert_eq!(s.left_out_line().as_deref(), Some(unplaced));
    let s = r.search("plan in:#random", SearchTab::Files, 1).await;
    assert!(!s.left_out.unplaced, "every file is from #random");
}
