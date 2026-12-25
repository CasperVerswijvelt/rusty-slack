//! Activity's Unreads and kinds: filtered here from what is loaded, with older pages loaded
//! while a filter leaves few rows in sight.

use super::*;

/// `count` items of `item_type`, page `p`, the first `unread` of them unread.
fn page(p: u32, item_type: &str, count: u32, unread: u32) -> Vec<ApiItem> {
    (0..count)
        .map(|n| {
            let ts = format!("17000{:02}0{:02}.000000", 90 - p, 99 - n);
            item(&format!("{item_type}-{p}-{n}"), item_type, &ts, n < unread)
        })
        .collect()
}

fn pages(pages: Vec<Vec<ApiItem>>) -> Shared {
    Shared {
        pages,
        ..Shared::default()
    }
}

fn unreads(on: bool) -> Command {
    Command::SetSideChoice(SideChoice::ActivityUnreads(on))
}

fn kind(kind: ActivityKind, on: bool) -> Command {
    Command::SetSideChoice(SideChoice::ActivityKind { kind, on })
}

fn show(filter: ActivityFilter) -> Command {
    Command::OpenView(ViewKind::Activity(filter))
}

async fn sent(r: &Run, cmd: Command) -> Arc<ViewState> {
    r.send(cmd);
    r.settle().await;
    r.core.view()
}

fn drawn(v: &ViewState, held: &[&str]) -> (Vec<String>, Option<SideEmpty>) {
    let held = held.iter().map(|h| h.to_string()).collect();
    let l = list(v).unwrap();
    let shown = l.visible(&held);
    let keys = shown.rows.iter().map(|&i| l.items[i].key.clone());
    (keys.collect(), shown.empty)
}

/// The cursors asked for since the last call.
fn asked(r: &Run) -> Vec<Option<String>> {
    let calls = std::mem::take(&mut *r.s.feeds.lock().unwrap());
    calls.into_iter().map(|f| f.1).collect()
}

fn cursors(c: &[&str]) -> Vec<Option<String>> {
    c.iter().map(|c| Some(c.to_string())).collect()
}

#[tokio::test(start_paused = true)]
async fn unreads_and_kinds_flag_what_is_loaded() {
    let r = start().await;
    r.activity(ActivityFilter::All, 3).await;
    let v = sent(&r, unreads(true)).await;
    let l = list(&v).unwrap();
    assert!(l.unreads && l.items.iter().any(|i| i.out_of_sight));
    assert_eq!(drawn(&v, &[]).0, [KEY_M, KEY_T]);
    assert_eq!(drawn(&v, &[KEY_R]).0, [KEY_M, KEY_T, KEY_R]);
    let v = sent(&r, kind(ActivityKind::Mention, false)).await;
    assert_eq!(drawn(&v, &[]).0, [KEY_T]);
    // An unticked kind is not held.
    assert_eq!(drawn(&v, &[KEY_M]).0, [KEY_T]);
    // The badge does not follow the choices.
    assert_eq!(v.activity_unread, 2);
    // The other tabs ignore the kinds.
    let v = sent(&r, show(ActivityFilter::Mentions)).await;
    assert_eq!(drawn(&v, &[]).0, [KEY_M]);
    let v = sent(&r, show(ActivityFilter::Reactions)).await;
    assert_eq!(drawn(&v, &[]), (vec![], Some(SideEmpty::Unreads)));
    // A read item goes out of sight, and stays in the data for the app to hold.
    sent(&r, show(ActivityFilter::All)).await;
    let v = sent(
        &r,
        Command::ActivityMarkRead {
            key: KEY_T.into(),
            read: true,
        },
    )
    .await;
    assert_eq!(drawn(&v, &[]), (vec![], Some(SideEmpty::UnreadsOfKinds)));
    assert_eq!(drawn(&v, &[KEY_T]), (vec![KEY_T.into()], None));
}

#[tokio::test(start_paused = true)]
async fn an_unticked_kind_can_be_the_reason_and_the_last_one_stays() {
    let r = start_with(pages(vec![page(0, "at_user", 3, 1)])).await;
    sent(&r, show(ActivityFilter::All)).await;
    let v = sent(&r, kind(ActivityKind::Mention, false)).await;
    assert_eq!(drawn(&v, &[]), (vec![], Some(SideEmpty::Kinds)));
    sent(&r, kind(ActivityKind::Thread, false)).await;
    let v = sent(&r, kind(ActivityKind::Reaction, false)).await;
    let l = list(&v).unwrap();
    assert!(l.kinds.has(ActivityKind::Reaction));
    assert!(l.kinds.is_last(ActivityKind::Reaction));
}

#[tokio::test(start_paused = true)]
async fn unreads_loads_older_pages_until_ten_are_in_sight() {
    let all = (0..6).map(|p| page(p, "at_user", 6, 5)).collect();
    let r = start_with(pages(all)).await;
    sent(&r, show(ActivityFilter::All)).await;
    asked(&r);
    let v = sent(&r, unreads(true)).await;
    // The same request as without the switch, but for the cursor.
    let calls = r.s.feeds.lock().unwrap().clone();
    assert_eq!(calls, [(ALL.to_string(), Some("p1".to_string()), 30)]);
    assert_eq!(drawn(&v, &[]).0.len(), 10);
    assert!(list(&v).unwrap().offers_older());
}

#[tokio::test(start_paused = true)]
async fn paging_stops_after_three_and_starts_over_when_asked() {
    let all = (0..9).map(|p| page(p, "at_user", 6, 0)).collect();
    let r = start_with(pages(all)).await;
    let v = sent(&r, show(ActivityFilter::All)).await;
    // Nothing is hidden: the app pages at the end of the list.
    assert!(!list(&v).unwrap().offers_older());
    asked(&r);
    let v = sent(&r, unreads(true)).await;
    assert_eq!(asked(&r), cursors(&["p1", "p2", "p3"]));
    assert_eq!(drawn(&v, &[]), (vec![], Some(SideEmpty::Unreads)));
    let l = list(&v).unwrap();
    assert!(l.has_more && !l.loading_more && l.offers_older());
    sent(&r, Command::LoadMoreActivity).await;
    assert_eq!(asked(&r), cursors(&["p4", "p5", "p6"]));
    // Opened again: the first page, then three more.
    sent(&r, show(ActivityFilter::All)).await;
    let mut want = vec![None];
    want.extend(cursors(&["p1", "p2", "p3"]));
    assert_eq!(asked(&r), want);
}

#[tokio::test(start_paused = true)]
async fn a_page_that_lands_after_the_tab_changed_stays_with_its_tab() {
    let all = (0..6).map(|p| page(p, "at_user", 6, 0)).collect();
    let r = start_with(pages(all)).await;
    sent(&r, show(ActivityFilter::All)).await;
    let gate = Arc::new(Semaphore::new(0));
    *r.s.feed_gate.lock().unwrap() = Some(gate.clone());
    let v = sent(&r, unreads(true)).await;
    assert!(list(&v).unwrap().loading_more);
    *r.s.feed_gate.lock().unwrap() = None;
    let v = sent(&r, show(ActivityFilter::Threads)).await;
    assert!(list(&v).unwrap().items.is_empty());
    asked(&r);
    gate.add_permits(1);
    r.settle().await;
    let v = r.core.view();
    assert!(list(&v).unwrap().items.is_empty());
    // Nor does the hidden tab page on.
    assert_eq!(asked(&r), []);
}

/// A choice made while an open list reads its first page again: the older pages follow that
/// page, so none goes missing between them.
#[tokio::test(start_paused = true)]
async fn older_pages_wait_for_a_running_first_page() {
    let all = (0..3).map(|p| page(p, "at_user", 6, 0)).collect();
    let r = start_with(pages(all)).await;
    sent(&r, show(ActivityFilter::All)).await;
    asked(&r);
    let gate = Arc::new(Semaphore::new(0));
    *r.s.feed_gate.lock().unwrap() = Some(gate.clone());
    sent(&r, show(ActivityFilter::All)).await;
    sent(&r, unreads(true)).await;
    sent(&r, Command::LoadMoreActivity).await;
    assert_eq!(asked(&r), [None]);
    gate.add_permits(10);
    r.settle().await;
    assert_eq!(asked(&r), cursors(&["p1", "p2"]));
    assert_eq!(list(&r.core.view()).unwrap().items.len(), 18);
}

/// The first page is asked for before a mark reaches Slack, or before the mark is made: the
/// item stays read either way.
#[tokio::test(start_paused = true)]
async fn a_first_page_keeps_a_read_mark_made_around_it() {
    let read = |key: &str| Command::ActivityMarkRead {
        key: key.into(),
        read: true,
    };
    let r = start().await;
    r.activity(ActivityFilter::All, 3).await;
    let marks = Arc::new(Semaphore::new(0));
    *r.s.mark_gate.lock().unwrap() = Some(marks.clone());
    // This one is still on its way when the page is read.
    sent(&r, read(KEY_M)).await;
    let gate = Arc::new(Semaphore::new(0));
    *r.s.feed_gate.lock().unwrap() = Some(gate.clone());
    sent(&r, show(ActivityFilter::All)).await;
    // This one is made while it is read.
    sent(&r, read(KEY_T)).await;
    // Slack has both before the page lands.
    marks.add_permits(10);
    r.settle().await;
    gate.add_permits(10);
    r.settle().await;
    let v = r.core.view();
    assert_eq!(unread_of(&v, KEY_M), Some(false));
    assert_eq!(unread_of(&v, KEY_T), Some(false));
    assert_eq!(v.activity_unread, 0);
    // Later Slack's word counts again.
    r.s.read.lock().unwrap().clear();
    let v = sent(&r, show(ActivityFilter::All)).await;
    assert_eq!(unread_of(&v, KEY_M), Some(true));
}

/// The first page failed over items kept from before: asking for more reads it again, then
/// pages on; a server that still fails is asked once.
#[tokio::test(start_paused = true)]
async fn load_more_after_a_failed_first_page_retries_it() {
    let all = (0..3).map(|p| page(p, "at_user", 6, 0)).collect();
    let r = start_with(pages(all)).await;
    sent(&r, show(ActivityFilter::All)).await;
    r.s.fail_feed.store(true, Ordering::SeqCst);
    let v = sent(&r, show(ActivityFilter::All)).await;
    assert!(matches!(
        v.side.as_ref().unwrap().state,
        ViewStatus::Error(_)
    ));
    assert_eq!(list(&v).unwrap().items.len(), 6);
    asked(&r);
    let v = sent(&r, Command::LoadMoreActivity).await;
    assert_eq!(asked(&r), [None], "one try");
    assert!(matches!(
        v.side.as_ref().unwrap().state,
        ViewStatus::Error(_)
    ));
    r.s.fail_feed.store(false, Ordering::SeqCst);
    let v = sent(&r, Command::LoadMoreActivity).await;
    assert_eq!(asked(&r), [None, Some("p1".to_string())]);
    assert_eq!(v.side.as_ref().unwrap().state, ViewStatus::Ready);
    assert_eq!(list(&v).unwrap().items.len(), 12);
}

#[tokio::test(start_paused = true)]
async fn an_empty_list_says_when_unreads_and_kinds_both_filter() {
    let r = start_with(pages(vec![page(0, "at_user", 3, 0)])).await;
    sent(&r, show(ActivityFilter::All)).await;
    let v = sent(&r, unreads(true)).await;
    assert_eq!(drawn(&v, &[]).1, Some(SideEmpty::Unreads));
    let v = sent(&r, kind(ActivityKind::Reaction, false)).await;
    assert_eq!(drawn(&v, &[]).1, Some(SideEmpty::UnreadsOfKinds));
    // Another tab ignores the kinds.
    let v = sent(&r, show(ActivityFilter::Mentions)).await;
    assert_eq!(drawn(&v, &[]).1, Some(SideEmpty::Unreads));
}

#[tokio::test(start_paused = true)]
async fn only_vips_flags_the_others_on_the_all_tab() {
    let r = start_with(Shared {
        vips: "U1,U2",
        ..Shared::default()
    })
    .await;
    r.activity(ActivityFilter::All, 3).await;
    let only = |on| Command::SetSideChoice(SideChoice::ActivityVipOnly(on));
    let v = sent(&r, only(true)).await;
    assert!(list(&v).unwrap().vip_only);
    // The thread is by Ann's reply, the reaction by the one who reacted.
    assert_eq!(drawn(&v, &[]).0, [KEY_T, KEY_R, KEY_M2]);
    // Someone else's is never held.
    assert_eq!(drawn(&v, &[KEY_M]).0, [KEY_T, KEY_R, KEY_M2]);
    let v = sent(&r, unreads(true)).await;
    assert_eq!(drawn(&v, &[]).0, [KEY_T]);
    let v = sent(&r, kind(ActivityKind::Thread, false)).await;
    assert_eq!(drawn(&v, &[]), (vec![], Some(SideEmpty::UnreadsOfVips)));
    let v = sent(&r, unreads(false)).await;
    assert_eq!(drawn(&v, &[]).0, [KEY_R, KEY_M2]);
    // The other tabs ignore the check.
    let v = sent(&r, show(ActivityFilter::Mentions)).await;
    assert_eq!(drawn(&v, &[]).0[0], KEY_M);
}

#[tokio::test(start_paused = true)]
async fn only_vips_loads_older_pages_and_has_its_own_empty_line() {
    let r = start_with(Shared {
        vips: "U1",
        ..pages(vec![
            page(0, "at_user", 2, 0),
            page(1, "at_user", 2, 0),
            page(2, "at_user", 2, 0),
            page(3, "at_user", 2, 0),
        ])
    })
    .await;
    sent(&r, show(ActivityFilter::All)).await;
    asked(&r);
    let v = sent(
        &r,
        Command::SetSideChoice(SideChoice::ActivityVipOnly(true)),
    )
    .await;
    assert_eq!(asked(&r), cursors(&["p1", "p2", "p3"]));
    assert_eq!(drawn(&v, &[]), (vec![], Some(SideEmpty::Vips)));
}
