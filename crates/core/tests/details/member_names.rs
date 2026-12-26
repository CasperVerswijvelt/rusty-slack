//! The member list's find field, and "Copy member names": the whole list, one name a line.

use super::details_support::*;
use slack_core::*;
use std::sync::Arc;
use std::sync::atomic::Ordering;

fn copy(v: &ViewState) -> Option<&MemberNames> {
    v.details.as_ref()?.copy_names.as_ref()
}

async fn named(r: &Run) -> Arc<ViewState> {
    r.open("C2", DetailsTab::Members).await;
    r.until(|v| copy(v).is_some()).await
}

#[tokio::test(start_paused = true)]
async fn member_names_are_everyone_whatever_the_query() {
    let s = Shared::plain();
    *s.member_pages.lock().unwrap() =
        vec![vec!["U0".into(), "U2".into(), "U1".into(), "U3".into()]];
    let r = start(s).await;
    let v = named(&r).await;
    let all = copy(&v).unwrap().clone();
    // As the list shows them: you first, then by name.
    assert_eq!(all.text, "Me\nAnn\nBob\nCy");
    assert_eq!(all.toast, "Member names copied");
    r.send(Command::SetMemberQuery {
        query: "bob".into(),
    });
    let v = r.until(|v| names(v) == ["Bob"]).await;
    assert_eq!(copy(&v), Some(&all));
}

#[tokio::test(start_paused = true)]
async fn member_names_wait_while_names_are_looked_up() {
    let s = Shared::plain();
    *s.member_pages.lock().unwrap() = vec![vec!["U0".into(), "U2".into()]];
    let r = start(s).await;
    r.s.hold_users.store(true, Ordering::SeqCst);
    r.open("C2", DetailsTab::Members).await;
    let v = r
        .until(|v| {
            let d = v.details.as_ref();
            d.is_some_and(|d| matches!(d.members, Loadable::Ready(_)))
        })
        .await;
    assert_eq!(copy(&v), None);
    r.s.hold_users.store(false, Ordering::SeqCst);
    r.s.release_users.notify_waiters();
    r.until(|v| copy(v).is_some()).await;
}

#[tokio::test(start_paused = true)]
async fn member_names_leave_out_who_cannot_be_named() {
    let s = Shared::plain();
    *s.member_pages.lock().unwrap() = vec![vec!["U0".into(), "U2".into(), "U1".into()]];
    *s.unnamed.lock().unwrap() = Some("U2");
    let r = start(s).await;
    let v = named(&r).await;
    let c = copy(&v).unwrap();
    assert_eq!(c.text, "Me\nAnn");
    assert_eq!(c.toast, "Copied 2 member names, 1 without a name");
}

/// The paging ran out before the list did: the toast says how many it got.
#[tokio::test(start_paused = true)]
async fn member_names_of_a_cut_list_say_how_many() {
    let s = Shared::plain();
    *s.member_pages.lock().unwrap() = (0..51).map(|i| vec![format!("U{i}")]).collect();
    let r = start(s).await;
    let v = named(&r).await;
    let c = copy(&v).unwrap();
    assert_eq!(c.text.lines().count(), 50);
    assert_eq!(c.toast, "Copied the first 50 member names");
}

fn details(v: &ViewState) -> &DetailsView {
    v.details.as_ref().expect("details open")
}

#[tokio::test(start_paused = true)]
async fn member_query_filters() {
    let r = start(Shared::plain()).await;
    r.members("C2").await;
    r.send(Command::SetMemberQuery { query: "BO".into() });
    let v = r.until(|v| details(v).member_query == "BO").await;
    assert_eq!(names(&v), ["Bob"]);
    // The real name matches too.
    r.send(Command::SetMemberQuery {
        query: " archer".into(),
    });
    let v = r.until(|v| details(v).member_query == " archer").await;
    assert_eq!(names(&v), ["Ann"]);
    r.send(Command::SetMemberQuery {
        query: "zzz".into(),
    });
    let v = r.until(|v| details(v).member_query == "zzz").await;
    assert!(names(&v).is_empty());
    // The count stays the channel's.
    assert_eq!(details(&v).member_count, 5);
    r.send(Command::SetMemberQuery {
        query: String::new(),
    });
    let v = r.until(|v| details(v).member_query.is_empty()).await;
    assert_eq!(names(&v).len(), 5);
}
