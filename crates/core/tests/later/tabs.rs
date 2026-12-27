//! The Later view's tabs: In progress, Archived and Completed.

use super::rereads::{JOIN, MINUTE};
use super::*;
use LaterTab::{Archived, Completed, InProgress};
use slack_api::SavedFilter;

fn archived(ts: &str, created: i64, completed: Option<i64>) -> Api {
    Api {
        is_archived: true,
        ..saved(ts, created, None, completed)
    }
}

fn state(v: &ViewState) -> ViewStatus {
    v.side.as_ref().unwrap().state.clone()
}

fn more(v: &ViewState) -> bool {
    v.side.as_ref().unwrap().later_list().unwrap().more
}

fn item(ts: &str) -> (String, String) {
    ("C1".into(), ts.into())
}

fn complete(ts: &str) -> Command {
    let (channel, ts) = item(ts);
    Command::CompleteSaved { channel, ts }
}

fn reopen(ts: &str) -> Command {
    let (channel, ts) = item(ts);
    Command::UncompleteSaved { channel, ts }
}

fn remove(ts: &str) -> Command {
    let (channel, ts) = item(ts);
    Command::UnsaveMessage { channel, ts }
}

impl Run {
    /// Shows `tab` and waits for its list.
    async fn tab(&self, tab: LaterTab) -> Arc<ViewState> {
        self.send(Command::OpenView(ViewKind::Later(tab)));
        self.until(|v| {
            v.side
                .as_ref()
                .is_some_and(|d| d.kind == ViewKind::Later(tab) && d.state == ViewStatus::Ready)
        })
        .await;
        self.settle().await;
        self.core.view()
    }

    /// The timestamps `tab` lists once shown.
    async fn listed(&self, tab: LaterTab) -> Vec<String> {
        let v = self.tab(tab).await;
        later_ts(&v)
    }

    /// The filters asked for since the last call, one per read of a list.
    fn filters(&self) -> Vec<SavedFilter> {
        std::mem::take(&mut *self.s.filters.lock().unwrap())
    }

    /// Lets no list answer until [`Run::answer`].
    fn hold(&self) {
        self.s.hold_list.store(true, Ordering::SeqCst);
    }

    async fn answer(&self) {
        self.s.hold_list.store(false, Ordering::SeqCst);
        self.s.release_list.notify_waiters();
        self.settle().await;
    }
}

#[tokio::test(start_paused = true)]
async fn each_tab_asks_for_its_own_items() {
    let r = start(vec![
        saved(T1, 10, None, None),
        saved(T2, 20, None, Some(500)),
        archived(T3, 30, None),
    ])
    .await;
    assert_eq!(r.filters(), [SavedFilter::Saved]);
    for (tab, filter, ts) in [
        (InProgress, SavedFilter::Saved, T1),
        (Completed, SavedFilter::Completed, T2),
        (Archived, SavedFilter::Archived, T3),
    ] {
        let v = r.tab(tab).await;
        assert_eq!(r.filters(), [filter]);
        assert_eq!(later_ts(&v), [ts], "{tab:?}");
        let item = &later(&v).unwrap()[0];
        assert!(item.message.is_some(), "{tab:?} shows the message");
        assert_eq!(item.completed, tab == Completed);
    }
}

/// Slack ignores the filter: every tab still lists only its own items, in its own order.
#[tokio::test(start_paused = true)]
async fn a_wrong_item_in_a_reply_is_dropped() {
    let s = Shared::default();
    s.ignore_filter.store(true, Ordering::SeqCst);
    let due = Some(now() - 60);
    *s.saved.lock().unwrap() = vec![
        saved(T1, 10, None, None),
        saved(T2, 40, due, Some(500)),
        saved("1700000500.000000", 20, None, Some(600)),
        // Completed by its state alone: no date to sort by.
        Api {
            state: Some("completed".into()),
            ..saved("1700000400.000000", 90, None, None)
        },
        // Archived wins over completed.
        archived(R1, 5, Some(700)),
        archived(T3, 6, None),
    ];
    let r = start_with(s, MediaOptions::default()).await;
    assert_eq!(r.listed(InProgress).await, [T1]);
    let v = r.tab(Completed).await;
    assert_eq!(later_ts(&v), ["1700000500.000000", T2, "1700000400.000000"]);
    // No reminder shows on a completed item.
    let l = later(&v).unwrap();
    assert!(l.iter().all(|i| i.due_label.is_none() && !i.overdue));
    assert_eq!(r.listed(Archived).await, [T3, R1]);
    // An archived item is not a saved message.
    let v = r.open_general().await;
    assert_eq!(row_saved(&v, T3), Some(false));
}

#[tokio::test(start_paused = true)]
async fn completing_moves_the_row_between_loaded_tabs() {
    let r = start(vec![saved(T1, 10, None, None), saved(T2, 20, None, None)]).await;
    r.open_general().await;
    r.tab(Completed).await;
    r.tab(InProgress).await;
    r.hold();
    r.send(complete(T1));
    r.until(|v| later_ts(v) == [T2]).await;
    // Slack has not answered again: what shows is the move made here.
    let v = r.tab(Completed).await;
    assert_eq!(later_ts(&v), [T1]);
    assert_eq!(row_saved(&v, T1), Some(false));
    r.send(reopen(T1));
    r.until(|v| later_ts(v).is_empty()).await;
    let v = r.tab(InProgress).await;
    assert_eq!(later_ts(&v), [T2, T1]);
    assert_eq!(row_saved(&v, T1), Some(true));
    let update = |u| Write::Update("C1".into(), T1.into(), u);
    assert_eq!(
        r.writes(),
        [
            update(SavedUpdate::Complete),
            update(SavedUpdate::Uncomplete)
        ]
    );
}

/// An item completed long ago, known from its tab only, can be reopened.
#[tokio::test(start_paused = true)]
async fn an_item_of_the_completed_tab_moves_to_in_progress() {
    let by_state = Api {
        state: Some("completed".into()),
        ..saved(T1, 10, None, None)
    };
    let r = start(vec![by_state]).await;
    assert_eq!(r.listed(Completed).await, [T1]);
    r.hold();
    r.send(reopen(T1));
    r.until(|v| later_ts(v).is_empty()).await;
    assert_eq!(r.listed(InProgress).await, [T1]);
    assert_eq!(r.writes().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_failed_move_or_removal_puts_the_row_back_in_its_tab() {
    let r = start(vec![
        saved(T1, 10, None, None),
        saved(T2, 20, None, Some(500)),
        archived(T3, 30, None),
    ])
    .await;
    for tab in [Completed, Archived, InProgress] {
        r.tab(tab).await;
    }
    r.s.fail_writes.store(true, Ordering::SeqCst);
    r.hold();
    let all = async |r: &Run| {
        let mut lists = Vec::new();
        for tab in [InProgress, Completed, Archived] {
            lists.push(r.listed(tab).await);
        }
        lists
    };
    for cmd in [complete(T1), reopen(T2), remove(T1), remove(T2), remove(T3)] {
        r.s.hold_writes.store(true, Ordering::SeqCst);
        r.send(cmd.clone());
        r.settle().await;
        assert_ne!(all(&r).await, [[T1], [T2], [T3]], "{cmd:?} shows at once");
        r.s.hold_writes.store(false, Ordering::SeqCst);
        r.s.release_write.notify_waiters();
        r.settle().await;
        assert_eq!(all(&r).await, [[T1], [T2], [T3]], "{cmd:?} is undone");
    }
}

#[tokio::test(start_paused = true)]
async fn a_saved_event_rereads_only_loaded_tabs() {
    let r = start(vec![saved(T1, 10, None, None)]).await;
    r.filters();
    r.event(Event::SavedChanged);
    tokio::time::sleep(JOIN * 2).await;
    assert_eq!(r.filters(), [SavedFilter::Saved]);

    r.tab(Completed).await;
    r.filters();
    // Completed elsewhere: both loaded tabs follow, in one reread a minute.
    r.s.saved.lock().unwrap()[0].date_completed = Some(500);
    r.event(Event::SavedChanged);
    tokio::time::sleep(JOIN * 2).await;
    assert_eq!(r.filters(), [], "not before a minute has passed");
    tokio::time::sleep(MINUTE).await;
    assert_eq!(r.filters(), [SavedFilter::Saved, SavedFilter::Completed]);
    assert_eq!(later_ts(&r.core.view()), [T1]);
    r.hold();
    assert!(r.listed(InProgress).await.is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_slow_reply_does_not_undo_a_newer_move() {
    let r = start(vec![
        saved(T1, 10, None, None),
        saved(T2, 5, None, Some(500)),
    ])
    .await;
    r.tab(Completed).await;
    r.hold();
    r.s.stale
        .lock()
        .unwrap()
        .replace(r.s.saved.lock().unwrap().clone());
    // The tab is read again, and its answer is made before the moves but comes after them.
    r.tab(Completed).await;
    r.send(reopen(T2));
    r.send(complete(T1));
    r.until(|v| later_ts(v) == [T1]).await;
    r.answer().await;
    assert_eq!(later_ts(&r.core.view()), [T1]);
    // The dropped answer is made up for.
    r.s.stale.lock().unwrap().take();
    r.filters();
    tokio::time::sleep(MINUTE).await;
    assert_eq!(r.filters(), [SavedFilter::Saved, SavedFilter::Completed]);
    assert_eq!(later_ts(&r.core.view()), [T1]);
}

/// The first of two moves fails after the second was made: the second stays and is sent. When
/// that fails too, the item is where Slack still has it.
#[tokio::test(start_paused = true)]
async fn a_failed_move_does_not_undo_a_newer_one() {
    let r = start(vec![saved(T1, 10, None, None)]).await;
    r.tab(InProgress).await;
    r.s.hold_writes.store(true, Ordering::SeqCst);
    r.send(complete(T1));
    r.settle().await;
    r.send(remove(T1));
    r.settle().await;
    r.s.fail_writes.store(true, Ordering::SeqCst);
    r.s.release_write.notify_one();
    r.settle().await;
    assert!(later_ts(&r.core.view()).is_empty());
    assert_eq!(
        r.writes()[1..],
        [Write::Delete("C1".into(), T1.into())],
        "sent after the refusal"
    );
    r.s.release_write.notify_one();
    let v = r
        .until(|v| {
            let toast = v.toast.as_ref();
            toast.is_some_and(|t| t.text.starts_with("Couldn't remove the saved item."))
        })
        .await;
    assert_eq!(later_ts(&v), [T1]);
}

#[tokio::test(start_paused = true)]
async fn a_failed_tab_leaves_the_others() {
    let r = start(vec![
        saved(T1, 10, None, None),
        saved(T2, 20, None, Some(500)),
    ])
    .await;
    *r.s.fail_filter.lock().unwrap() = Some(SavedFilter::Completed);
    r.send(Command::OpenView(ViewKind::Later(Completed)));
    r.until(|v| v.side.is_some() && matches!(state(v), ViewStatus::Error(_)))
        .await;
    assert_eq!(r.listed(InProgress).await, [T1]);
    assert!(r.listed(Archived).await.is_empty());
    // Try again opens the tab again.
    *r.s.fail_filter.lock().unwrap() = None;
    assert_eq!(r.listed(Completed).await, [T2]);

    // A reread that fails for one loaded tab still updates the others.
    *r.s.fail_filter.lock().unwrap() = Some(SavedFilter::Completed);
    r.s.saved.lock().unwrap().push(archived(T3, 1, None));
    r.event(Event::SavedChanged);
    tokio::time::sleep(JOIN * 2).await;
    assert_eq!(later_ts(&r.core.view()), [T2]);
    r.hold();
    assert_eq!(r.listed(Archived).await, [T3]);
}

/// The Completed and Archived tabs read two pages and say when there are more.
#[tokio::test(start_paused = true)]
async fn a_long_completed_list_stops_at_two_pages() {
    let r = start(vec![
        saved(T1, 10, None, Some(500)),
        saved(T2, 20, None, Some(600)),
    ])
    .await;
    let v = r.tab(Completed).await;
    assert!(!more(&v));
    r.s.endless.store(true, Ordering::SeqCst);
    let pages = r.s.pages.load(Ordering::SeqCst);
    let v = r.tab(Completed).await;
    assert_eq!(r.s.pages.load(Ordering::SeqCst), pages + 2);
    assert!(more(&v));
}

/// Slack's open list may drop a completed item: Undo still reopens it, with Completed never read.
#[tokio::test(start_paused = true)]
async fn undo_works_after_a_reread_dropped_the_completed_item() {
    let r = start(vec![saved(T1, 10, None, None)]).await;
    r.open_general().await;
    r.tab(InProgress).await;
    r.send(complete(T1));
    r.settle().await;
    r.s.saved.lock().unwrap().clear();
    r.filters();
    r.event(Event::SavedChanged);
    tokio::time::sleep(MINUTE).await;
    assert_eq!(r.filters(), [SavedFilter::Saved]);
    r.send(reopen(T1));
    r.settle().await;
    assert_eq!(later_ts(&r.core.view()), [T1]);
    let last = r.writes().pop().unwrap();
    assert!(
        matches!(&last, Write::Update(_, ts, SavedUpdate::Uncomplete) if ts == T1),
        "{last:?}"
    );
}
