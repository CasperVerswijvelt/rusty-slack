//! The repliers under a thread's parent, as replies and `message_replied` arrive.

use crate::realtime_support::*;

const ROOT: &str = "1700000100.000100";
const R1: &str = "1700000200.000100";

fn answer(n: u32, user: &str) -> Event {
    let ts = format!("17000003{n:02}.000100");
    new_message("C1", reply(&ts, ROOT, user, "answer"))
}

/// `message_replied` or an edit: the parent as Slack has it.
fn parent(count: u32, users: &[&str]) -> Event {
    let mut m = msg(ROOT, "U1", "question");
    m.thread_ts = Some(ROOT.into());
    m.reply_count = count;
    m.reply_users = users.iter().map(|u| u.to_string()).collect();
    m.latest_reply = (count > 0).then(|| "1700000309.000100".into());
    Event::MessageChanged {
        channel: "C1".into(),
        message: m,
    }
}

fn repliers(v: &ViewState) -> Vec<String> {
    let row = &v.messages[0];
    row.repliers.iter().map(|r| r.initial.clone()).collect()
}

async fn open() -> Run {
    let (f, gw) = fake();
    let mut root = msg(ROOT, "U1", "question");
    root.thread_ts = Some(ROOT.into());
    root.reply_count = 1;
    root.reply_users = vec!["U1".into()];
    root.latest_reply = Some(R1.into());
    f.history.lock().unwrap().insert(
        "C1".into(),
        HistoryPage {
            messages: vec![root],
            ..empty_page()
        },
    );
    let r = start(f, gw).await;
    r.open("C1", 1).await;
    r
}

#[tokio::test(start_paused = true)]
async fn a_reply_adds_its_author_once_up_to_five() {
    let r = open().await;
    let authors = ["U2", "U2", "U3", "U1", "U4", "U5", "U6"];
    for (n, user) in authors.iter().enumerate() {
        r.event(answer(n as u32, user));
    }
    let v = r.until(|v| v.messages[0].reply_count == 8).await;
    assert_eq!(v.messages[0].repliers.len(), 5, "{:?}", repliers(&v));
    assert!(v.messages[0].last_reply.is_some());
}

#[tokio::test(start_paused = true)]
async fn message_replied_after_the_reply_counts_nothing_twice() {
    let r = open().await;
    r.event(answer(9, "U2"));
    r.until(|v| v.messages[0].reply_count == 2).await;
    r.event(parent(2, &["U1", "U2"]));
    r.settle().await;
    let v = r.until(|v| v.messages[0].repliers.len() == 2).await;
    assert_eq!(v.messages[0].reply_count, 2);
}

#[tokio::test(start_paused = true)]
async fn message_replied_before_the_reply_counts_nothing_twice() {
    let r = open().await;
    r.event(parent(2, &["U1", "U2"]));
    r.until(|v| v.messages[0].reply_count == 2).await;
    r.event(answer(9, "U2"));
    r.settle().await;
    let v = r.until(|v| v.messages[0].repliers.len() == 2).await;
    assert_eq!(v.messages[0].reply_count, 2);
}

/// Slack sends the parent again after a delete: its list wins, and with no replies left the
/// repliers go. A version without the list keeps the known one.
#[tokio::test(start_paused = true)]
async fn the_parent_of_a_deleted_reply_replaces_the_repliers() {
    let r = open().await;
    r.event(answer(9, "U2"));
    r.until(|v| v.messages[0].repliers.len() == 2).await;
    r.event(parent(2, &[]));
    r.settle().await;
    assert_eq!(r.until(|_| true).await.messages[0].repliers.len(), 2);
    r.event(parent(1, &["U1"]));
    r.until(|v| v.messages[0].repliers.len() == 1).await;
    r.event(parent(0, &[]));
    let v = r.until(|v| v.messages[0].reply_count == 0).await;
    assert!(v.messages[0].repliers.is_empty() && v.messages[0].last_reply.is_none());
}
