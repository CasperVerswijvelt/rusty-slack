//! The channel browser's list: its sorts and filters, the archived channels, and who else
//! reads the list.

use super::*;

/// A channel you are not in, made on day `made` with `members`.
fn made(id: &str, name: &str, made: Option<i64>, members: Option<u32>) -> ChannelInfo {
    ChannelInfo {
        created: made,
        ..info(id, name, None, members)
    }
}

fn private(mut c: ChannelInfo) -> ChannelInfo {
    c.is_private = true;
    c
}

fn archived(mut c: ChannelInfo) -> ChannelInfo {
    c.is_archived = true;
    c
}

fn page(channels: Vec<ChannelInfo>) -> Option<ChannelsPage> {
    Some(ChannelsPage {
        channels,
        next_cursor: None,
    })
}

fn listed(pages: Vec<Option<ChannelsPage>>) -> Shared {
    let s = Shared::default();
    *s.pages.lock().unwrap() = pages;
    s
}

fn names(v: &Arc<ViewState>) -> Vec<String> {
    let rows = &v.browser.as_ref().expect("browser").rows;
    rows.iter().map(|r| r.name.clone()).collect()
}

/// The view once `done` holds of its browser.
async fn browser(r: &Run, done: impl Fn(&Browser) -> bool) -> Arc<ViewState> {
    r.until(|v| v.browser.as_ref().is_some_and(|b| done(b)))
        .await
}

async fn kind(r: &Run, kind: BrowseKind) -> Arc<ViewState> {
    r.send(Command::BrowseKindOf(kind));
    browser(r, |b| b.choices.kind == kind && !b.loading).await
}

async fn sorted(r: &Run, sort: BrowseSort) -> Vec<String> {
    r.send(Command::BrowseSortBy(sort));
    names(&browser(r, |b| b.choices.sort == sort).await)
}

#[tokio::test(start_paused = true)]
async fn browse_filters_sorts_and_marks_joined() {
    let r = start_with(one_page()).await;
    let v = r.browse("").await;
    let b = v.browser.as_ref().unwrap();
    let names: Vec<&str> = b.rows.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(
        names,
        ["brand-design", "design-team", "general", "random", "zeta"]
    );
    let joined: Vec<bool> = b.rows.iter().map(|r| r.joined).collect();
    assert_eq!(joined, [false, false, true, true, false]);
    assert_eq!(b.rows[1].members, "1 member");
    assert_eq!(b.rows[2].members, "40 members");
    assert_eq!(b.rows[3].members, "");
    assert_eq!(b.rows[1].topic, "Pixels");
    assert!(b.error.is_none() && !b.partial);
    // Name matches by name, then topic matches; any case.
    let v = r.browse("DESIGN").await;
    let b = v.browser.as_ref().unwrap();
    let ids: Vec<&str> = b.rows.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, ["C6", "C5", "C9"]);
    // Loaded once per run.
    assert_eq!(*r.s.list_calls.lock().unwrap(), [None]);
    r.send(Command::CloseBrowser);
    r.until(|v| v.browser.is_none()).await;
}

#[tokio::test(start_paused = true)]
async fn browse_partial_on_page_failure() {
    let s = Shared::default();
    *s.pages.lock().unwrap() = vec![
        Some(ChannelsPage {
            channels: vec![info("C7", "ops", None, None)],
            next_cursor: Some("p2".into()),
        }),
        None,
    ];
    let r = start_with(s).await;
    let v = r.browse("").await;
    let b = v.browser.as_ref().unwrap();
    assert_eq!(b.rows.len(), 1);
    assert_eq!(b.rows[0].id, "C7");
    assert!(b.partial);
    assert_eq!(b.error, None);
    assert_eq!(*r.s.list_calls.lock().unwrap(), [None, Some("p2".into())]);
}

#[tokio::test(start_paused = true)]
async fn each_sort_keeps_ties_by_name_and_unknowns_last() {
    let r = start_with(listed(vec![page(vec![
        made("C4", "delta", None, None),
        made("C3", "carol", Some(20), Some(5)),
        made("C5", "echo", Some(10), Some(9)),
        made("C6", "bravo", Some(20), Some(5)),
        made("C7", "alpha", None, None),
    ])]))
    .await;
    r.browse("").await;
    use BrowseSort as S;
    for (sort, want) in [
        (S::NameDesc, ["echo", "delta", "carol", "bravo", "alpha"]),
        (S::NameAsc, ["alpha", "bravo", "carol", "delta", "echo"]),
        (S::Newest, ["bravo", "carol", "echo", "alpha", "delta"]),
        (S::Oldest, ["echo", "bravo", "carol", "alpha", "delta"]),
        (S::MostMembers, ["echo", "bravo", "carol", "alpha", "delta"]),
        (
            S::FewestMembers,
            ["bravo", "carol", "echo", "alpha", "delta"],
        ),
    ] {
        assert_eq!(sorted(&r, sort).await, want, "{sort:?}");
    }
    // Closing keeps the order for the next time.
    r.send(Command::CloseBrowser);
    r.until(|v| v.browser.is_none()).await;
    let v = r.browse("").await;
    assert_eq!(v.browser.as_ref().unwrap().choices.sort, S::FewestMembers);
}

#[tokio::test(start_paused = true)]
async fn name_matches_stay_ahead_of_topic_matches_in_each_order() {
    let topic = |mut c: ChannelInfo| {
        c.topic = Some("about ops".into());
        c
    };
    let r = start_with(listed(vec![page(vec![
        made("C3", "ops-a", Some(1), Some(1)),
        made("C4", "ops-b", Some(2), Some(2)),
        topic(made("C5", "xray", Some(9), Some(9))),
        topic(made("C6", "yankee", Some(3), Some(3))),
    ])]))
    .await;
    r.browse("ops").await;
    assert_eq!(
        sorted(&r, BrowseSort::MostMembers).await,
        ["ops-b", "ops-a", "xray", "yankee"]
    );
}

#[tokio::test(start_paused = true)]
async fn kinds_and_hide_mine_filter_the_list() {
    let r = start_with(listed(vec![page(vec![
        info("C1", "general", None, None),
        info("C9", "zeta", None, None),
        private(info("G9", "gone-private", None, None)),
    ])]))
    .await;
    // A private channel that is not in the sidebar (left since the list loaded) is not offered.
    assert_eq!(names(&r.browse("").await), ["general", "zeta"]);
    let v = kind(&r, BrowseKind::Private).await;
    assert!(names(&v).is_empty());
    assert_eq!(v.browser.as_ref().unwrap().empty, "No private channels");
    kind(&r, BrowseKind::All).await;
    r.send(Command::BrowseHideMine(true));
    let v = browser(&r, |b| b.choices.hide_mine).await;
    assert_eq!(names(&v), ["zeta"]);
    assert_eq!(v.browser.as_ref().unwrap().count, "1 channel");
    // A channel joined while hiding goes.
    r.send(Command::JoinShown {
        channel: "C9".into(),
    });
    let v = browser(&r, |b| b.rows.is_empty()).await;
    assert_eq!(
        v.browser.as_ref().unwrap().empty,
        "No channels you haven\u{2019}t joined"
    );
}

#[tokio::test(start_paused = true)]
async fn archived_channels_load_once_and_a_failure_leaves_the_list() {
    let r = start_with(listed(vec![
        page(vec![info("C9", "zeta", None, None)]),
        None,
        page(vec![
            info("C9", "zeta", None, None),
            archived(info("A1", "old", None, Some(3))),
            archived(private(info("A2", "secret", None, None))),
        ]),
    ]))
    .await;
    r.browse("").await;
    let v = kind(&r, BrowseKind::Archived).await;
    let b = v.browser.as_ref().unwrap();
    assert!(b.error.is_some() && b.rows.is_empty() && b.count.is_empty());
    let v = kind(&r, BrowseKind::All).await;
    assert_eq!(names(&v), ["zeta"]);
    assert_eq!(v.browser.as_ref().unwrap().error, None);
    // Choosing it again retries; the live channels of the answer are left out.
    r.send(Command::BrowseKindOf(BrowseKind::Archived));
    let v = browser(&r, |b| {
        b.choices.kind == BrowseKind::Archived && !b.rows.is_empty()
    })
    .await;
    assert_eq!(names(&v), ["old", "secret"]);
    let rows = &v.browser.as_ref().unwrap().rows;
    assert!(rows.iter().all(|r| r.archived && !r.joined));
    kind(&r, BrowseKind::Public).await;
    kind(&r, BrowseKind::Archived).await;
    assert_eq!(*r.s.listed_archived.lock().unwrap(), [false, true, true]);
}

/// Cmd+K, `#` completion and search's Channels tab offer no private or archived channel you are
/// not in, whatever the list holds.
#[tokio::test(start_paused = true)]
async fn private_and_archived_rows_stay_in_the_browser() {
    let r = start_with(listed(vec![page(vec![
        info("C9", "hidden-open", None, None),
        private(info("G9", "hidden-private", None, None)),
        archived(info("A9", "hidden-archived", None, None)),
    ])]))
    .await;
    let v = r.browse("").await;
    let found: Vec<&str> = v.autocomplete.channels.iter().map(|c| &*c.id).collect();
    assert!(found.contains(&"C9"), "{found:?}");
    assert!(
        !found.contains(&"G9") && !found.contains(&"A9"),
        "{found:?}"
    );
    let menu = v.search_menu("hidden", 6, MenuOpen::Shortcut, Default::default());
    let labels: Vec<&str> = menu.rows().map(|r| &*r.label).collect();
    assert!(
        !labels.contains(&"hidden-private") && !labels.contains(&"hidden-archived"),
        "{labels:?}"
    );
    r.send(Command::CloseBrowser);
    r.send(Command::Search {
        query: "hidden".into(),
        tab: SearchTab::Channels,
        page: 1,
    });
    let v = r
        .until(|v| {
            let tabs = v.search.as_ref().map(|s| &s.tabs);
            tabs.is_some_and(|t| t.channels.state.status == SearchStatus::Done)
        })
        .await;
    let rows = &v.search.as_ref().unwrap().tabs.channels.rows;
    let ids: Vec<&str> = rows.iter().map(|r| &*r.id).collect();
    assert_eq!(ids, ["C9"]);
}

/// Page `i` of a long list: one channel, and the cursor to the next.
fn long_page(i: usize, name: &str) -> Option<ChannelsPage> {
    Some(ChannelsPage {
        channels: vec![info(&format!("C{i:02}"), name, None, None)],
        next_cursor: Some(format!("p{i}")),
    })
}

/// The fifteen pages one load reads, the list going on after them.
fn capped() -> Vec<Option<ChannelsPage>> {
    (10..25)
        .map(|i| long_page(i, &format!("team-{i}")))
        .collect()
}

async fn more(r: &Run, done: impl Fn(&Browser) -> bool) -> Arc<ViewState> {
    r.send(Command::BrowseMore);
    browser(r, |b| !b.loading_more && done(b)).await
}

#[tokio::test(start_paused = true)]
async fn load_more_appends_the_next_pages_once_and_the_last_one_ends_it() {
    let mut pages = capped();
    // Page 16 lists one channel again, page 17 is the last.
    pages.push(Some(ChannelsPage {
        channels: vec![
            info("C10", "team-10", None, None),
            info("C40", "team-zz", None, None),
        ],
        next_cursor: Some("p40".into()),
    }));
    pages.push(page(vec![
        info("C41", "team-aa", None, None),
        info("C42", "other", None, None),
    ]));
    let r = start_with(listed(pages)).await;
    r.browse("team").await;
    let before = sorted(&r, BrowseSort::NameDesc).await;
    assert_eq!(before.len(), 15);
    assert!(r.core.view().browser.as_ref().unwrap().partial);
    let v = more(&r, |b| !b.partial).await;
    let after = names(&v);
    assert_eq!(after.len(), 17, "each once, the filtered one left out");
    assert_eq!(after[..2], ["team-zz", "team-aa"], "sorted with the rest");
    assert_eq!(after[2..], before[..]);
    let calls = r.s.list_calls.lock().unwrap().clone();
    assert_eq!(calls.len(), 17);
    assert_eq!(calls[15].as_deref(), Some("p24"), "from where it stopped");
    // Nothing left to read.
    r.send(Command::BrowseMore);
    r.settle().await;
    assert_eq!(r.s.list_calls.lock().unwrap().len(), 17);
}

#[tokio::test(start_paused = true)]
async fn a_failed_load_more_keeps_the_rows_and_tries_from_the_same_place() {
    let mut pages = capped();
    pages.push(None);
    pages.push(long_page(30, "team-30"));
    pages.push(None);
    pages.push(page(vec![info("C31", "team-31", None, None)]));
    let r = start_with(listed(pages)).await;
    r.browse("").await;
    let v = more(&r, |b| b.more_error.is_some()).await;
    let b = v.browser.as_ref().unwrap();
    assert_eq!(
        b.more_error.as_deref(),
        Some("Slack is busy. Try again in a minute.")
    );
    assert_eq!(
        (b.rows.len(), b.partial, b.error.as_deref()),
        (15, true, None)
    );
    // A page, then a failure: the page is kept and the next try starts after it.
    let v = more(&r, |b| b.rows.len() == 16 && b.more_error.is_some()).await;
    assert!(v.browser.as_ref().unwrap().partial);
    let v = more(&r, |b| !b.partial).await;
    assert_eq!(v.browser.as_ref().unwrap().more_error, None);
    assert_eq!(names(&v).len(), 17);
    let calls = r.s.list_calls.lock().unwrap().clone();
    let from: Vec<_> = calls[15..].iter().map(|c| c.as_deref().unwrap()).collect();
    assert_eq!(from, ["p24", "p24", "p30", "p30"]);
}

#[tokio::test(start_paused = true)]
async fn a_channel_joined_or_archived_while_loading_more_shows_as_it_is_now() {
    let mut pages = capped();
    pages.push(page(vec![
        info("C41", "team-aa", None, None),
        info("C42", "team-bb", None, None),
    ]));
    let s = listed(pages);
    let release = Arc::new(Notify::new());
    *s.held_page.lock().unwrap() = Some((15, release.clone()));
    let r = start_with(s).await;
    r.browse("").await;
    r.send(Command::BrowseMore);
    browser(&r, |b| b.loading_more).await;
    r.send(Command::JoinShown {
        channel: "C10".into(),
    });
    r.gw.send(GatewayEvent::Event(Event::ChannelArchived {
        channel: "C41".into(),
        archived: true,
    }))
    .unwrap();
    r.settle().await;
    release.notify_one();
    let v = browser(&r, |b| !b.loading_more && !b.partial).await;
    let rows = &v.browser.as_ref().unwrap().rows;
    let joined: Vec<&str> = (rows.iter().filter(|r| r.joined).map(|r| &*r.id)).collect();
    assert_eq!(joined, ["C10"]);
    assert_eq!(rows.len(), 16, "the archived one is left out");
    assert!(rows.iter().all(|r| r.id != "C41"));
}
