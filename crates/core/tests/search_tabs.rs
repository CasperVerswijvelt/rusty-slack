//! The search tabs: messages, files, channels and people of one query, each with its own rows,
//! page and error. A fake source and paused tokio time, no network.

use slack_api::{Event, GatewayEvent};
use slack_core::FilesCommand;
use slack_core::*;

mod search_support;
use search_support::*;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

#[tokio::test(start_paused = true)]
async fn each_tab_keeps_its_own_page_and_error() {
    let r = start().await;
    r.s.fail("people plan|1");
    r.search("plan", SearchTab::Messages, 1).await;
    r.search("plan", SearchTab::Messages, 2).await;
    let s = r.search("plan", SearchTab::Files, 1).await;
    assert_eq!(s.tab, SearchTab::Files);
    let s2 = r.search("plan", SearchTab::People, 1).await;
    assert_eq!(s2.tab, SearchTab::People);

    let m = &s2.tabs.messages;
    assert_eq!((m.rows.len(), m.state.page), (4, 2));
    assert_eq!((m.state.total, m.state.has_more), (Some(4), false));
    let f = &s2.tabs.files;
    assert_eq!((f.rows.len(), f.state.page), (1, 1));
    assert_eq!((f.state.total, f.state.has_more), (Some(3), true));
    let people = &s2.tabs.people;
    assert_eq!(
        people.state.status,
        SearchStatus::Error("Couldn't search. Try again.".into())
    );
    assert_eq!(people.state.total, None);
    // Channels never opened.
    assert_eq!(s2.tabs.channels.state, TabState::default());

    // The retry loads that tab only.
    r.s.take();
    let s = r.search("plan", SearchTab::People, 1).await;
    assert_eq!(r.s.take(), ["people plan|1"]);
    let p = &s.tabs.people.rows[0];
    assert_eq!((p.id.as_str(), p.name.as_str()), ("U5", "Plank"));
    assert_eq!(p.title, "Engineer");
    assert_eq!(s.tabs.people.state.total, None, "a full page: unknown");
    assert_eq!(s.tabs.messages.rows.len(), 4);
}

#[tokio::test(start_paused = true)]
async fn a_late_answer_for_an_old_query_is_dropped_on_every_tab() {
    let r = start().await;
    let gates = ["messages plan|1", "files plan|1", "people plan|1", "list"].map(|c| r.s.gate(c));
    for tab in SearchTab::ALL {
        r.send("plan", tab, 1);
    }
    // The new query keeps the tab it is sent with and loads that one only.
    let s = r.search("general", SearchTab::Files, 1).await;
    assert_eq!((s.tab, file_ids(&s)), (SearchTab::Files, vec!["F1"]));
    for g in gates {
        g.add_permits(1);
    }
    r.barrier().await;
    let s = r.found(|_| true).await;
    assert_eq!(s.query, "general");
    for tab in [SearchTab::Messages, SearchTab::Channels, SearchTab::People] {
        assert_eq!(*s.state(tab), TabState::default(), "{tab:?}");
    }
    assert!(s.tabs.messages.rows.is_empty() && s.tabs.people.rows.is_empty());
    // The channel list itself is kept, and filtered for the new query.
    r.s.take();
    let s = r.search("general", SearchTab::Channels, 1).await;
    assert_eq!(channel_rows(&s), [("general", true)]);
    assert!(r.s.take().is_empty());
}

#[tokio::test(start_paused = true)]
async fn switching_tab_loads_once() {
    let r = start().await;
    for tab in SearchTab::ALL {
        r.search("plan", tab, 1).await;
    }
    let first = ["messages plan|1", "files plan|1", "list", "people plan|1"];
    assert_eq!(r.s.take(), first);
    for tab in SearchTab::ALL {
        let s = r.search("plan", tab, 1).await;
        assert_eq!(s.tab, tab);
        assert_eq!(s.current().status, SearchStatus::Done);
    }
    assert!(r.s.take().is_empty());
    // The same tab again is a new search: every tab starts over.
    r.search("plan", SearchTab::People, 1).await;
    let s = r.search("plan", SearchTab::People, 1).await;
    assert_eq!(s.tabs.files.state, TabState::default());
    assert_eq!(r.s.take(), ["people plan|1", "people plan|1"]);
}

#[tokio::test(start_paused = true)]
async fn modifiers_are_stripped_for_channels_and_people() {
    let r = start().await;
    let q = "plan from:@me in:#general after:2024-01-01 -draft";
    for tab in SearchTab::ALL {
        r.search(q, tab, 1).await;
    }
    let full = "from:<@U0> in:#general after:2024-01-01 plan -draft|1";
    assert_eq!(
        r.s.take(),
        [
            format!("messages {full}"),
            format!("files {full}"),
            "list".into(),
            "people plan|1".into()
        ]
    );
    let s = r.found(|_| true).await;
    assert_eq!(
        channel_rows(&s),
        [
            ("old-plan", false),
            ("plan-secret", true),
            ("planning", false)
        ]
    );

    // Only modifiers: nothing to look for, no call, no error.
    for tab in [SearchTab::Channels, SearchTab::People] {
        let s = r.search("from:@me", tab, 1).await;
        let st = s.current();
        assert_eq!((&st.status, st.total), (&SearchStatus::Done, Some(0)));
    }
    let s = r.found(|_| true).await;
    assert!(s.tabs.channels.rows.is_empty() && s.tabs.people.rows.is_empty());
    assert!(r.s.take().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_failed_page_keeps_loaded_rows() {
    let r = start().await;
    r.search("plan", SearchTab::Files, 1).await;
    r.s.fail("files plan|2");
    let s = r.search("plan", SearchTab::Files, 2).await;
    let st = s.current();
    assert!(matches!(st.status, SearchStatus::Error(_)));
    assert_eq!((st.page, st.has_more), (1, true));
    assert_eq!(file_ids(&s), ["F1"]);
    // The retry asks for the page after the last loaded one.
    let s = r.search("plan", SearchTab::Files, st.page + 1).await;
    assert_eq!(s.current().status, SearchStatus::Done);
    assert_eq!(file_ids(&s), ["F1", "F2"]);

    // A failed channel list keeps the cached channels, and its retry loads it.
    r.s.fail("list");
    let s = r.search("plan", SearchTab::Channels, 1).await;
    assert!(matches!(s.current().status, SearchStatus::Error(_)));
    assert_eq!(channel_rows(&s), [("plan-secret", true)]);
    let s = r
        .search("plan", SearchTab::Channels, s.current().page + 1)
        .await;
    assert_eq!(s.current().total, Some(3));
    assert_eq!(file_ids(&s), ["F1", "F2"], "other tabs untouched");
}

#[tokio::test(start_paused = true)]
async fn a_search_result_file_downloads() {
    let dir = std::env::temp_dir().join(format!("slack-core-search-tabs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let r = start_with(MediaOptions {
        downloads: Some(dir.clone()).into(),
        ..MediaOptions::default()
    })
    .await;
    let s = r.search("plan", SearchTab::Files, 1).await;
    assert_eq!(s.tabs.files.rows[0].name, "plan.pdf");
    r.core.send(Command::Files(FilesCommand::DownloadViewFile {
        id: "F1".into(),
    }));
    let v = r
        .until(|v| v.downloads.get("F1") == Some(&DownloadState::Done))
        .await;
    assert_eq!(file_ids(v.search.as_ref().unwrap()), ["F1"]);
    assert_eq!(*r.s.downloads.lock().unwrap(), [URL]);
    assert_eq!(std::fs::read(dir.join("plan.pdf")).unwrap(), b"%PDF");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test(start_paused = true)]
async fn joining_from_the_results_marks_the_row_joined() {
    let r = start().await;
    let before = r.search("plan", SearchTab::Channels, 1).await;
    assert!(channel_rows(&before).contains(&("planning", false)));
    r.core.send(Command::Join {
        channel: "C7".into(),
    });
    let s = r
        .found(|s| channel_rows(s).contains(&("planning", true)))
        .await;
    assert_eq!(s.tab, SearchTab::Channels, "the results stay open");
    let order = |s: &SearchView| -> Vec<String> {
        let rows = s.tabs.channels.rows.iter();
        rows.map(|r| r.id.clone()).collect()
    };
    assert_eq!(order(&s), order(&before));
}

#[tokio::test(start_paused = true)]
async fn reopening_returns_to_the_same_tab_and_rows() {
    let r = start().await;
    r.search("plan", SearchTab::Messages, 1).await;
    let gate = r.s.gate("people plan|1");
    r.send("plan", SearchTab::People, 1);
    let before = r.search("plan", SearchTab::Files, 1).await;
    // Opening a result closes the results; the answer still on its way is dropped.
    r.core.send(Command::OpenChannel("C1".into()));
    r.until(|v| v.search.is_none()).await;
    gate.add_permits(1);
    r.barrier().await;
    r.s.take();

    r.core.send(Command::Back);
    let s = r.found(|_| true).await;
    assert_eq!(s.tab, SearchTab::Files);
    assert_eq!(s.tabs.files, before.tabs.files);
    assert_eq!(s.tabs.messages, before.tabs.messages);
    assert_eq!(s.tabs.people.state, TabState::default());
    assert!(r.s.take().is_empty(), "nothing loads again");
    // The tab whose answer was dropped loads when opened.
    gate.add_permits(1);
    let s = r.search("plan", SearchTab::People, 1).await;
    assert_eq!(s.tabs.people.rows.len(), 1);
}

/// Back after a result opened from the search returns to the search on its tab; Forward goes
/// on to the result. A result opened with no search open leaves Back as it was.
#[tokio::test(start_paused = true)]
async fn back_from_a_search_result_reopens_the_search_on_its_tab() {
    let r = start().await;
    r.core.send(Command::OpenChannel("C2".into()));
    r.until(|v| v.selected.as_deref() == Some("C2")).await;
    r.search("plan", SearchTab::Messages, 1).await;
    let before = r.search("plan", SearchTab::Files, 1).await;
    r.core.send(Command::OpenChannel("C1".into()));
    r.until(|v| v.search.is_none() && v.selected.as_deref() == Some("C1"))
        .await;
    r.s.take();

    r.core.send(Command::Back);
    let s = r.found(|_| true).await;
    assert_eq!(s.tab, SearchTab::Files);
    assert_eq!(s.tabs.files, before.tabs.files);
    assert!(r.s.take().is_empty(), "nothing loads again");

    r.core.send(Command::Forward);
    r.until(|v| v.search.is_none() && v.selected.as_deref() == Some("C1"))
        .await;
    // Back twice: the search, then the channel before it.
    r.core.send(Command::Back);
    r.found(|s| s.tab == SearchTab::Files).await;
    r.core.send(Command::Back);
    r.until(|v| v.search.is_none() && v.selected.as_deref() == Some("C2"))
        .await;
    assert!(r.s.take().is_empty());
}

/// A new search while another was left behind drops the old entry: Back from the open search
/// goes to the place before it, Forward reopens it.
#[tokio::test(start_paused = true)]
async fn back_from_a_second_search_goes_to_the_place_before_it() {
    let r = start().await;
    r.core.send(Command::OpenChannel("C2".into()));
    r.until(|v| v.selected.as_deref() == Some("C2")).await;
    r.search("plan", SearchTab::Messages, 1).await;
    r.core.send(Command::OpenChannel("C1".into()));
    r.until(|v| v.search.is_none() && v.selected.as_deref() == Some("C1"))
        .await;
    r.search("other", SearchTab::Messages, 1).await;
    // Typing another query in the open search adds nothing.
    r.search("another", SearchTab::Messages, 1).await;
    let v = r.core.view();
    assert!(v.can_back && !v.can_forward);

    r.core.send(Command::Back);
    let v = r
        .until(|v| v.search.is_none() && v.selected.as_deref() == Some("C1"))
        .await;
    assert!(v.can_back && v.can_forward);
    r.core.send(Command::Forward);
    let s = r.found(|s| s.query == "another").await;
    assert_eq!(s.tab, SearchTab::Messages);
    r.core.send(Command::Back);
    r.until(|v| v.search.is_none() && v.selected.as_deref() == Some("C1"))
        .await;
    // The old search is gone: Back goes on to C2, never to "plan".
    r.core.send(Command::Back);
    let v = r
        .until(|v| v.search.is_none() && v.selected.as_deref() == Some("C2"))
        .await;
    assert!(!v.can_back);
}

/// A search reopened by Back and closed by hand leaves history at the channel then shown.
#[tokio::test(start_paused = true)]
async fn closing_a_reopened_search_keeps_its_channel_reachable() {
    let r = start().await;
    r.core.send(Command::OpenChannel("C2".into()));
    r.until(|v| v.selected.as_deref() == Some("C2")).await;
    r.search("plan", SearchTab::Messages, 1).await;
    r.core.send(Command::OpenChannel("C1".into()));
    r.until(|v| v.search.is_none() && v.selected.as_deref() == Some("C1"))
        .await;
    r.core.send(Command::Back);
    r.found(|_| true).await;
    r.core.send(Command::CloseSearch);
    r.until(|v| v.search.is_none() && v.selected.as_deref() == Some("C1"))
        .await;
    r.core.send(Command::OpenChannel("C2".into()));
    r.until(|v| v.selected.as_deref() == Some("C2")).await;
    r.core.send(Command::Back);
    let v = r
        .until(|v| v.search.is_none() && v.selected.as_deref() == Some("C1"))
        .await;
    assert!(v.can_forward);
    r.core.send(Command::Back);
    let v = r.until(|v| v.selected.as_deref() == Some("C2")).await;
    assert!(v.search.is_none() && !v.can_back);
}

/// A view opened in the open search is recorded after it: Back reopens the search (thread
/// pane closed), Forward shows the view.
#[tokio::test(start_paused = true)]
async fn back_from_a_view_opened_in_search_reopens_the_search() {
    let r = start().await;
    r.core.send(Command::OpenChannel("C2".into()));
    r.until(|v| v.selected.as_deref() == Some("C2")).await;
    r.search("plan", SearchTab::Messages, 1).await;
    r.core.send(Command::OpenView(ViewKind::Files));
    r.until(|v| v.search.is_none() && v.view.is_some()).await;
    r.core.send(Command::Back);
    let v = r
        .until(|v| v.search.as_ref().is_some_and(|s| s.query == "plan"))
        .await;
    assert!(v.view.is_none() && v.can_back && v.can_forward);
    r.core.send(Command::Forward);
    let v = r.until(|v| v.search.is_none() && v.view.is_some()).await;
    assert!(v.can_back && !v.can_forward);
}

#[tokio::test(start_paused = true)]
async fn back_without_a_search_goes_to_the_previous_conversation() {
    let r = start().await;
    r.core.send(Command::OpenChannel("C2".into()));
    r.until(|v| v.selected.as_deref() == Some("C2")).await;
    r.core.send(Command::OpenChannel("C1".into()));
    r.until(|v| v.selected.as_deref() == Some("C1")).await;
    r.core.send(Command::Back);
    let v = r.until(|v| v.selected.as_deref() == Some("C2")).await;
    assert!(v.search.is_none());
}

/// The names the channel browser lists for `query`, once its list is loaded.
async fn browse(r: &Run, query: &str) -> Vec<String> {
    r.core.send(Command::BrowseChannels {
        query: query.into(),
    });
    let done = |b: &Browser| b.query == query && !b.loading;
    let v = r
        .until(|v| v.browser.as_ref().is_some_and(|b| done(b)))
        .await;
    let rows = &v.browser.as_ref().unwrap().rows;
    rows.iter().map(|c| c.name.clone()).collect()
}

/// The list answers with the name from before a rename that the sidebar already has.
#[tokio::test(start_paused = true)]
async fn a_joined_channel_goes_by_its_sidebar_name_over_the_lists() {
    let s = Shared::default();
    *s.c1_name.lock().unwrap() = Some("lobby".into());
    let r = start_shared(MediaOptions::default(), s).await;
    let s = r.search("lobby", SearchTab::Channels, 1).await;
    assert_eq!(channel_rows(&s), [("lobby", true)]);
    assert_eq!(s.tabs.channels.rows[0].members, "3 members", "of the list");
    let s = r.search("general", SearchTab::Channels, 1).await;
    assert!(channel_rows(&s).is_empty());

    assert_eq!(browse(&r, "lobby").await, ["lobby"]);
    assert!(browse(&r, "general").await.is_empty());
}

/// A rename missed while offline: only the next full sync brings it.
#[tokio::test(start_paused = true)]
async fn a_full_sync_with_a_new_name_rebuilds_the_open_rows() {
    let r = start().await;
    let s = r.search("l", SearchTab::Channels, 1).await;
    assert!(channel_rows(&s).contains(&("general", true)));
    assert!(browse(&r, "l").await.contains(&"general".to_string()));

    *r.s.c1_name.lock().unwrap() = Some("lobby".into());
    r.core.send(Command::Refresh);
    let s = r
        .found(|s| channel_rows(s).contains(&("lobby", true)))
        .await;
    assert!(!channel_rows(&s).contains(&("general", true)));
    let v = r.core.view();
    let rows = &v.browser.as_ref().unwrap().rows;
    let c1 = rows.iter().find(|c| c.id == "C1").unwrap();
    assert_eq!(c1.name, "lobby");
}

/// The server's files and the gateway, so that a test can delete some.
async fn paged_files(n: usize) -> (Run, UnboundedSender<GatewayEvent>) {
    let (tx, rx) = unbounded_channel();
    let s = Shared::default();
    *s.files.lock().unwrap() = Some((0..n).map(|i| format!("F{i}")).collect());
    *s.gateway.lock().unwrap() = Some(Realtime::from_channel(rx));
    (start_shared(MediaOptions::default(), s).await, tx)
}

/// Deletes `ids` at the server and says so, then waits until no row has them.
async fn delete(r: &Run, tx: &UnboundedSender<GatewayEvent>, ids: &[&str]) {
    for id in ids {
        r.s.files
            .lock()
            .unwrap()
            .as_mut()
            .unwrap()
            .retain(|f| f != id);
        let file_id = (*id).to_string();
        tx.send(GatewayEvent::Event(Event::FileDeleted { file_id }))
            .unwrap();
    }
    r.found(|s| {
        !s.tabs
            .files
            .rows
            .iter()
            .any(|f| ids.contains(&f.id.as_str()))
    })
    .await;
}

/// "Load more" as the app does it, the list at its end, until it wants no more: every file of
/// the server, once. `asked` is what the app keeps of its last ask.
async fn all_listed_once(r: &Run, mut s: SearchView, mut asked: Option<u64>) {
    for _ in 0..10 {
        let st = &s.tabs.files.state;
        if !st.wants_more(true, asked) {
            break;
        }
        let page = st.page + 1;
        asked = Some(st.answered);
        s = r.search("plan", SearchTab::Files, page).await;
    }
    let mut got: Vec<String> = s.tabs.files.rows.iter().map(|f| f.id.clone()).collect();
    let mut want = r.s.files.lock().unwrap().clone().unwrap();
    got.sort();
    want.sort();
    assert_eq!(got, want);
}

#[tokio::test(start_paused = true)]
async fn a_delete_before_load_more_skips_no_file() {
    for gone in [&["F3"][..], &["F3", "F25", "F39"]] {
        let (r, tx) = paged_files(70).await;
        r.search("plan", SearchTab::Files, 1).await;
        let s = r.search("plan", SearchTab::Files, 2).await;
        assert_eq!(s.tabs.files.rows.len(), 40);
        delete(&r, &tx, gone).await;
        let s = r.found(|_| true).await;
        all_listed_once(&r, s, None).await;
    }
}

#[tokio::test(start_paused = true)]
async fn a_delete_on_page_one_refetches_it_without_clearing_the_list() {
    let (r, tx) = paged_files(30).await;
    r.search("plan", SearchTab::Files, 1).await;
    delete(&r, &tx, &["F0"]).await;
    r.s.take();
    let gate = r.s.gate("files plan|1");
    let asked = Some(r.found(|_| true).await.tabs.files.state.answered);
    r.send("plan", SearchTab::Files, 2);
    r.barrier().await;
    let s = r.found(|_| true).await;
    assert_eq!(s.tabs.files.rows.len(), 19, "kept while it loads");
    gate.add_permits(1);
    let s = r
        .found(|s| s.tabs.files.state.status == SearchStatus::Done)
        .await;
    assert_eq!((s.tabs.files.rows.len(), s.tabs.files.state.page), (20, 1));
    assert_eq!(r.s.take(), ["files plan|1"]);
    all_listed_once(&r, s, asked).await;
}

/// More deletions than a page holds need more than one page asked again.
#[tokio::test(start_paused = true)]
async fn more_than_a_page_of_deletes_skips_no_file() {
    let (r, tx) = paged_files(90).await;
    r.search("plan", SearchTab::Files, 1).await;
    r.search("plan", SearchTab::Files, 2).await;
    r.search("plan", SearchTab::Files, 3).await;
    let ids: Vec<String> = (0..25).map(|i| format!("F{i}")).collect();
    let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
    delete(&r, &tx, &ids).await;
    let s = r.found(|_| true).await;
    all_listed_once(&r, s, None).await;
}

/// Slack's index may lag behind a delete.
#[tokio::test(start_paused = true)]
async fn a_page_asked_again_brings_back_no_deleted_file() {
    let (r, tx) = paged_files(50).await;
    r.search("plan", SearchTab::Files, 1).await;
    let s = r.search("plan", SearchTab::Files, 2).await;
    // One listed, one on a page not asked yet.
    let lagging = r.s.files.lock().unwrap().clone().unwrap();
    // Events come in order: once F3 is gone, F45 was heard too.
    let file_id = "F45".to_string();
    tx.send(GatewayEvent::Event(Event::FileDeleted { file_id }))
        .unwrap();
    delete(&r, &tx, &["F3"]).await;
    *r.s.files.lock().unwrap() = Some(lagging);
    let mut s = r
        .search("plan", SearchTab::Files, s.tabs.files.state.page + 1)
        .await;
    while s.tabs.files.state.has_more {
        let page = s.tabs.files.state.page + 1;
        s = r.search("plan", SearchTab::Files, page).await;
    }
    let ids = file_ids(&s);
    assert!(!ids.contains(&"F3") && !ids.contains(&"F45"), "{ids:?}");
    assert_eq!(ids.len(), 48);
}

/// The page on its way was made before the delete: the file is left out of it, and what moved
/// up is asked again. Once only, also while the index keeps listing it.
#[tokio::test(start_paused = true)]
async fn a_delete_while_its_page_loads_skips_no_file() {
    for lagging in [false, true] {
        let (r, tx) = paged_files(70).await;
        let first = r.search("plan", SearchTab::Files, 1).await;
        let asked = Some(first.tabs.files.state.answered);
        let gate = r.s.gate("files plan|2");
        r.send("plan", SearchTab::Files, 2);
        r.barrier().await;
        let file_id = "F25".to_string();
        tx.send(GatewayEvent::Event(Event::FileDeleted { file_id }))
            .unwrap();
        r.until(|v| v.deleted_files.contains("F25")).await;
        gate.add_permits(1);
        let s = r
            .found(|s| s.tabs.files.state.status == SearchStatus::Done)
            .await;
        assert_eq!(s.tabs.files.rows.len(), 39);
        r.s.gates.lock().unwrap().clear();
        r.s.take();
        if lagging {
            let (mut s, mut asked) = (s, asked);
            while s.tabs.files.state.wants_more(true, asked) {
                let page = s.tabs.files.state.page + 1;
                asked = Some(s.tabs.files.state.answered);
                s = r.search("plan", SearchTab::Files, page).await;
            }
            let asks = [
                "files plan|1",
                "files plan|2",
                "files plan|3",
                "files plan|4",
            ];
            assert_eq!(r.s.take(), asks);
            assert_eq!(s.tabs.files.rows.len(), 69);
        } else {
            r.s.files.lock().unwrap().as_mut().unwrap().remove(25);
            all_listed_once(&r, s, asked).await;
        }
    }
}

/// Pages 1 and 2 listed, then F0 deleted while page 3 is on its way. `before`: that page was
/// made before the delete. `fails`: the first page asked again fails and is retried.
async fn delete_listed_during_load(n: usize, before: bool, fails: bool) {
    let case = format!("{n} files, before: {before}, fails: {fails}");
    let (r, tx) = paged_files(n).await;
    r.search("plan", SearchTab::Files, 1).await;
    let second = r.search("plan", SearchTab::Files, 2).await;
    let asked = Some(second.tabs.files.state.answered);
    let gate = r.s.gate("files plan|3");
    r.send("plan", SearchTab::Files, 3);
    r.barrier().await;
    if before {
        let file_id = "F0".to_string();
        tx.send(GatewayEvent::Event(Event::FileDeleted { file_id }))
            .unwrap();
        r.until(|v| v.deleted_files.contains("F0")).await;
    } else {
        delete(&r, &tx, &["F0"]).await;
    }
    gate.add_permits(1);
    let mut s = r
        .found(|s| s.tabs.files.state.status == SearchStatus::Done)
        .await;
    if before {
        r.s.files.lock().unwrap().as_mut().unwrap().remove(0);
    }
    assert!(s.tabs.files.state.has_more, "{case}");
    r.s.gates.lock().unwrap().clear();
    r.s.take();
    let mut want: Vec<String> = (1..=(n - 1).div_ceil(20))
        .map(|p| format!("files plan|{p}"))
        .collect();
    if fails {
        r.s.fail("files plan|1");
        let page = s.tabs.files.state.page + 1;
        s = r.search("plan", SearchTab::Files, page).await;
        let st = &s.tabs.files.state;
        assert!(matches!(st.status, SearchStatus::Error(_)), "{case}");
        // The retry button.
        s = r.search("plan", SearchTab::Files, st.page + 1).await;
        want.insert(0, "files plan|1".into());
    }
    all_listed_once(&r, s, asked).await;
    assert_eq!(r.s.take(), want, "{case}");
}

#[tokio::test(start_paused = true)]
async fn a_listed_file_deleted_while_the_next_page_loads_skips_no_file() {
    for before in [true, false] {
        delete_listed_during_load(100, before, false).await;
    }
}

#[tokio::test(start_paused = true)]
async fn a_listed_file_deleted_while_the_last_page_loads_skips_no_file() {
    for before in [true, false] {
        delete_listed_during_load(60, before, false).await;
    }
}

#[tokio::test(start_paused = true)]
async fn a_failed_page_asked_again_is_still_asked() {
    for n in [60, 100] {
        for before in [true, false] {
            delete_listed_during_load(n, before, true).await;
        }
    }
}

/// Slack made page 3 after the delete, and the event comes after its answer.
async fn delete_heard_after_the_answer(n: usize) {
    let (r, tx) = paged_files(n).await;
    r.search("plan", SearchTab::Files, 1).await;
    let second = r.search("plan", SearchTab::Files, 2).await;
    let asked = Some(second.tabs.files.state.answered);
    let gate = r.s.gate("files plan|3");
    r.send("plan", SearchTab::Files, 3);
    r.barrier().await;
    r.s.files.lock().unwrap().as_mut().unwrap().remove(0);
    gate.add_permits(1);
    r.found(|s| s.tabs.files.state.status == SearchStatus::Done)
        .await;
    r.s.gates.lock().unwrap().clear();
    r.s.take();
    delete(&r, &tx, &["F0"]).await;
    let s = r.found(|_| true).await;
    all_listed_once(&r, s, asked).await;
    let want: Vec<String> = (1..=(n - 1).div_ceil(20))
        .map(|p| format!("files plan|{p}"))
        .collect();
    assert_eq!(r.s.take(), want, "{n} files");
}

#[tokio::test(start_paused = true)]
async fn a_listed_delete_heard_after_a_middle_page_skips_no_file() {
    delete_heard_after_the_answer(100).await;
}

#[tokio::test(start_paused = true)]
async fn a_listed_delete_heard_after_the_last_page_skips_no_file() {
    delete_heard_after_the_answer(60).await;
}

/// Slack made page 3 after the delete, and the event comes while page 4 is on its way.
async fn delete_heard_while_the_next_page_loads(n: usize) {
    let (r, tx) = paged_files(n).await;
    r.search("plan", SearchTab::Files, 1).await;
    r.search("plan", SearchTab::Files, 2).await;
    let gate = r.s.gate("files plan|3");
    r.send("plan", SearchTab::Files, 3);
    r.barrier().await;
    r.s.files.lock().unwrap().as_mut().unwrap().remove(0);
    gate.add_permits(1);
    let third = r
        .found(|s| s.tabs.files.state.status == SearchStatus::Done)
        .await;
    let asked = Some(third.tabs.files.state.answered);
    let gate = r.s.gate("files plan|4");
    r.send("plan", SearchTab::Files, 4);
    r.barrier().await;
    delete(&r, &tx, &["F0"]).await;
    gate.add_permits(1);
    let s = r
        .found(|s| s.tabs.files.state.status == SearchStatus::Done)
        .await;
    r.s.gates.lock().unwrap().clear();
    r.s.take();
    all_listed_once(&r, s, asked).await;
    let want: Vec<String> = (2..=(n - 1).div_ceil(20))
        .map(|p| format!("files plan|{p}"))
        .collect();
    assert_eq!(r.s.take(), want, "{n} files");
}

#[tokio::test(start_paused = true)]
async fn a_listed_delete_heard_while_a_middle_page_loads_skips_no_file() {
    delete_heard_while_the_next_page_loads(100).await;
}

#[tokio::test(start_paused = true)]
async fn a_listed_delete_heard_while_the_last_page_loads_skips_no_file() {
    delete_heard_while_the_next_page_loads(80).await;
}

/// The page on its way fails: the page before the last listed one is asked again, and so on.
#[tokio::test(start_paused = true)]
async fn a_delete_while_a_failing_page_loads_skips_no_file() {
    let (r, tx) = paged_files(60).await;
    r.search("plan", SearchTab::Files, 1).await;
    r.search("plan", SearchTab::Files, 2).await;
    r.s.fail("files plan|3");
    let gate = r.s.gate("files plan|3");
    r.send("plan", SearchTab::Files, 3);
    r.barrier().await;
    delete(&r, &tx, &["F0"]).await;
    gate.add_permits(1);
    let s = r
        .found(|s| matches!(s.tabs.files.state.status, SearchStatus::Error(_)))
        .await;
    r.s.gates.lock().unwrap().clear();
    r.s.take();
    let s = r
        .search("plan", SearchTab::Files, s.tabs.files.state.page + 1)
        .await;
    all_listed_once(&r, s, None).await;
    assert_eq!(r.s.take(), ["files plan|1", "files plan|2", "files plan|3"]);
}
