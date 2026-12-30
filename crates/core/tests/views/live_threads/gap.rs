//! What a reconnect brings the listed threads.

use super::*;

fn reconnect(r: &Run) {
    let retry_in = Duration::ZERO;
    let off = GatewayEvent::Disconnected { retry_in };
    r.gw.send(off).unwrap();
    r.gw.send(GatewayEvent::Connected).unwrap();
}

fn asked(r: &Run) -> usize {
    r.s.thread_pages.lock().unwrap().len()
}

fn missed(r: &Run, root: &str, m: Message) {
    r.s.gap.lock().unwrap().insert(root.into(), vec![m]);
}

#[tokio::test(start_paused = true)]
async fn a_reply_from_the_gap_shows_in_place_after_a_reconnect() {
    let r = loaded_list().await;
    r.settle().await;
    let before = asked(&r);
    missed(&r, R1, reply(NEWS, R1, "U1", "gap"));
    // R3 was read elsewhere meanwhile.
    r.s.read_to.lock().unwrap().insert(R3.into(), T6.into());
    reconnect(&r);
    let order = [(R3.into(), 0), (R2.into(), 2), (R1.into(), 1)];
    let v = r.until(|v| threads(v) == order).await;
    assert_eq!(replies(&v, R1).last().unwrap(), "gap");
    assert_eq!((replies(&v, R1).len(), hidden(&v, R1)), (3, Some(1)));
    r.settle().await;
    assert_eq!(asked(&r), before + 1);
}

#[tokio::test(start_paused = true)]
async fn a_reconnect_with_the_view_closed_asks_for_no_threads() {
    let r = loaded_list().await;
    r.open("C2").await;
    r.settle().await;
    let before = asked(&r);
    reconnect(&r);
    r.settle().await;
    assert_eq!(asked(&r), before);
}

#[tokio::test(start_paused = true)]
async fn what_happens_while_the_reconnect_asks_survives_its_answer() {
    let r = loaded_list().await;
    r.settle().await;
    missed(&r, R1, reply(NEWS, R1, "U1", "gap"));
    hold(&r.s.threads_gate);
    reconnect(&r);
    r.settle().await;
    react(&r, R3);
    deleted(&r, T6);
    arrives(&r, reply("1700000701.000000", R1, "U1", "after"));
    marked(&r, R2, T4);
    r.settle().await;
    release(&r.s.threads_gate);
    let v = r.until(|v| replies(v, R1).iter().any(|t| t == "gap")).await;
    assert_eq!(replies(&v, R1)[2..], ["gap", "after"]);
    assert_eq!(listed(&v, R3, R3).unwrap().reactions.len(), 1);
    assert!(listed(&v, R3, T6).is_none());
    let order = [(R3.into(), 1), (R2.into(), 0), (R1.into(), 2)];
    assert_eq!(threads(&v), order);
}

#[tokio::test(start_paused = true)]
async fn an_answer_after_the_view_closed_changes_nothing() {
    let r = loaded_list().await;
    r.settle().await;
    missed(&r, R1, reply(NEWS, R1, "U1", "gap"));
    hold(&r.s.threads_gate);
    reconnect(&r);
    r.settle().await;
    r.open("C2").await;
    release(&r.s.threads_gate);
    r.settle().await;
    r.s.gap.lock().unwrap().clear();
    hold(&r.s.threads_gate);
    let v = r.show(ViewKind::Threads).await;
    assert!(!replies(&v, R1).iter().any(|t| t == "gap"));
}

/// The answer names a reply still being sent: it is one row, before and after.
#[tokio::test(start_paused = true)]
async fn a_reply_being_sent_is_not_doubled_by_the_reconnect() {
    let r = loaded_list().await;
    r.settle().await;
    r.s.posts_land.store(true, Ordering::SeqCst);
    hold(&r.s.post_gate);
    send(&r, R1, "mine");
    r.until(|v| replies(v, R1).len() == 3).await;
    // Slack's ts of it is after the send began.
    missed(&r, R1, reply("4000000000.000000", R1, ME, "mine"));
    reconnect(&r);
    r.settle().await;
    let mine = |v: &ViewState| replies(v, R1).iter().filter(|t| *t == "mine").count();
    assert_eq!(mine(&r.core.view()), 1);
    release(&r.s.post_gate);
    r.settle().await;
    let v = r.core.view();
    assert_eq!((mine(&v), item(&v, R1).unwrap().unread), (1, 0));
}

/// Counts after a reconnect say "unread" before the gap shows which thread it is.
#[tokio::test(start_paused = true)]
async fn a_read_gap_reply_leaves_the_threads_row_plain() {
    let s = Shared::default();
    *s.read_threads.lock().unwrap() = [R2.into(), R3.into()].into();
    let r = listing(s).await;
    let bold = |v: &ViewState| v.top_items[1].bold;
    assert!(!bold(&r.core.view()));
    r.s.threads_unread.store(true, Ordering::SeqCst);
    missed(&r, R1, reply(NEWS, R1, "U1", "gap"));
    reconnect(&r);
    r.until(|v| replies(v, R1).iter().any(|t| t == "gap")).await;
    assert!(bold(&r.core.view()));
    marked(&r, R1, NEWS);
    r.settle().await;
    assert!(!bold(&r.core.view()));
}

/// An unread thread the list does not hold keeps the row bold through a gap.
#[tokio::test(start_paused = true)]
async fn an_unlisted_unread_thread_keeps_the_row_bold_after_a_gap_reply_is_read() {
    let s = Shared::default();
    s.threads_unread.store(true, Ordering::SeqCst);
    *s.read_threads.lock().unwrap() = [R2.into(), R3.into()].into();
    let r = listing(s).await;
    missed(&r, R1, reply(NEWS, R1, "U1", "gap"));
    reconnect(&r);
    r.until(|v| replies(v, R1).iter().any(|t| t == "gap")).await;
    marked(&r, R1, NEWS);
    r.settle().await;
    assert!(r.core.view().top_items[1].bold);
}
