//! The header's people and what its loads count as pending.

use super::details_support::*;
use slack_core::*;
use std::sync::atomic::Ordering;

#[tokio::test(start_paused = true)]
async fn header_people_count_then_first_faces() {
    let s = Shared::plain();
    *s.member_pages.lock().unwrap() = vec![vec![
        "U0".into(),
        "U1".into(),
        "U2".into(),
        "U3".into(),
        "U4".into(),
    ]];
    let r = start(s).await;
    // The count comes with the facts read on open; no faces until the members load.
    let v = r.open("C2", DetailsTab::About).await;
    assert_eq!(v.header_people.count, 5);
    assert!(v.header_people.faces.is_empty());
    let v = r.members("C2").await;
    assert_eq!(v.header_people.count, 5);
    let ids: Vec<_> = v
        .header_people
        .faces
        .iter()
        .map(|f| f.user.as_str())
        .collect();
    assert_eq!(ids, ["U0", "U1", "U2"]);
}

/// What the open channel's header waits on is counted: a `--snap --settle` capture waits for it.
#[tokio::test(start_paused = true)]
async fn pending_loads_cover_the_facts_of_the_open_channel() {
    let s = Shared::plain();
    s.hold_info.store(true, Ordering::SeqCst);
    let r = start(s).await;
    r.send(Command::OpenChannel("C2".into()));
    let v = r
        .until(|v| v.selected.as_deref() == Some("C2") && r.core.pending_loads() > 0)
        .await;
    assert_eq!(v.header_people.count, 0);
    r.s.release_info.notify_one();
    r.idle().await;
    let v = r.core.view();
    assert_eq!(v.header_people.count, 5);
    assert_eq!(v.channel_topic, "Ship it");
}

/// A facts load that fails ends the wait too: the capture shows the header without them.
#[tokio::test(start_paused = true)]
async fn failed_facts_load_stops_counting_as_pending() {
    let s = Shared::plain();
    s.infos.lock().unwrap().remove("C2");
    let r = start(s).await;
    r.send(Command::OpenChannel("C2".into()));
    r.until(|v| v.selected.as_deref() == Some("C2")).await;
    r.idle().await;
    assert_eq!(r.core.view().header_people.count, 0);
    assert!(r.s.info_calls.load(Ordering::SeqCst) >= 1);
}

/// Counting a load costs no publish: one open is as many view changes as its loads make.
#[tokio::test(start_paused = true)]
async fn counting_loads_adds_no_publish() {
    let r = start(Shared::plain()).await;
    let before = r.changes.load(Ordering::SeqCst);
    r.send(Command::OpenChannel("C2".into()));
    r.until(|v| v.selected.as_deref() == Some("C2")).await;
    r.idle().await;
    r.settle().await;
    let opened = r.changes.load(Ordering::SeqCst) - before;
    assert!(opened <= LIMIT, "one open published {opened} times");
}

/// Publishes one open makes: 6 with the counter silent, 10 when each load's end published.
const LIMIT: usize = 6;
