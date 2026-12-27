//! A post whose answer lacks the ts or was lost, against the shared fake source.

mod pins_support;

use pins_support::*;
use slack_api::Message;
use slack_core::*;
use std::sync::atomic::Ordering;

/// The local ids of the pending and failed rows shown.
fn local_rows(v: &ViewState) -> Vec<u64> {
    v.messages.iter().filter_map(|m| m.local_id).collect()
}

/// Another page of C1.
async fn reopen(r: &Run) {
    for id in ["C2", "C1"] {
        r.send(Command::OpenChannel(id.into()));
        r.settle().await;
    }
}

/// A plain text has no id of its own to know it by.
#[tokio::test(start_paused = true)]
async fn a_plain_post_without_a_ts_goes_once_a_page_has_its_text() {
    let s = Shared::plain();
    s.post_ok.store(true, Ordering::SeqCst);
    s.post_unnamed.store(true, Ordering::SeqCst);
    let r = start(s).await;
    r.open("C1").await;
    let page = |ts: &str, user: &str| {
        let text = "hi".into();
        let (ts, user) = (ts.into(), Some(user.into()));
        r.s.history.lock().unwrap().push(Message {
            ts,
            user,
            text,
            ..Default::default()
        });
    };
    // Neither an older one nor another's is it.
    page("1700000901.000000", ME);
    page("4000000000.000000", "U1");
    for _ in 0..2 {
        r.send(Command::Send {
            channel: "C1".into(),
            thread_ts: None,
            text: "hi".into(),
            broadcast: false,
        });
    }
    r.settle().await;
    assert_eq!(local_rows(&r.core.view()).len(), 2);
    // Each message stands for one row, on every page.
    page("4000000001.000000", ME);
    for _ in 0..2 {
        reopen(&r).await;
        assert_eq!(local_rows(&r.core.view()).len(), 1);
    }
    page("4000000002.000000", ME);
    reopen(&r).await;
    let v = r.until(|v| local_rows(v).is_empty()).await;
    assert_eq!(
        v.messages.iter().filter(|m| m.ts.starts_with('4')).count(),
        3
    );
}

/// This computer's clock is an hour ahead: what Slack holds looks older than the row.
#[tokio::test(start_paused = true)]
async fn a_wrong_clock_does_not_keep_the_row_of_a_message_that_went() {
    let s = Shared::plain();
    s.post_ok.store(true, Ordering::SeqCst);
    s.post_unnamed.store(true, Ordering::SeqCst);
    s.clock.store(-3600, Ordering::SeqCst);
    let r = start(s).await;
    r.open("C1").await;
    let slack = chrono::Utc::now().timestamp() - 3600;
    r.send(Command::Send {
        channel: "C1".into(),
        thread_ts: None,
        text: "hi".into(),
        broadcast: false,
    });
    r.settle().await;
    assert_eq!(local_rows(&r.core.view()).len(), 1);
    r.s.history.lock().unwrap().push(Message {
        ts: format!("{slack}.000100"),
        user: Some(ME.into()),
        text: "hi".into(),
        ..Default::default()
    });
    reopen(&r).await;
    r.until(|v| local_rows(v).is_empty()).await;
}

/// The posts of both kinds: a plain text has no id of its own, a document has.
fn posts(r: &Run) -> usize {
    r.s.posts.lock().unwrap().len() + r.s.block_posts.lock().unwrap().len()
}

/// A failed row of "hi", as a plain text or as a document, whose answer was lost; its local id
/// and the message as Slack would hold it.
async fn lost(r: &Run, doc: bool) -> (u64, Message) {
    r.open("C1").await;
    r.send(match doc {
        true => Command::SendDoc {
            conversation: "C1".into(),
            thread: None,
            doc: Doc::from_mrkdwn("hi"),
            broadcast: false,
        },
        false => Command::Send {
            channel: "C1".into(),
            thread_ts: None,
            text: "hi".into(),
            broadcast: false,
        },
    });
    let failed = |v: &ViewState| {
        let mut rows = v.messages.iter();
        rows.any(|m| m.send_state == SendState::Failed)
    };
    let v = r.until(failed).await;
    let sent = r.s.block_posts.lock().unwrap().last().cloned();
    let there = Message {
        ts: "4000000000.000000".into(),
        user: Some(ME.into()),
        text: "hi".into(),
        client_msg_id: sent.map(|p| p.client_msg_id),
        ..Default::default()
    };
    (local_rows(&v)[0], there)
}

/// Retry looks first: posted, not posted, and no way to tell.
#[tokio::test(start_paused = true)]
async fn a_retry_after_a_lost_answer_never_posts_twice() {
    for doc in [true, false] {
        let r = start(Shared::plain()).await;
        let (local_id, there) = lost(&r, doc).await;
        r.s.post_ok.store(true, Ordering::SeqCst);
        r.s.history_down.store(true, Ordering::SeqCst);
        r.send(Command::RetrySend { local_id });
        r.settle().await;
        let v = r.core.view();
        assert_eq!((posts(&r), local_rows(&v)), (1, vec![local_id]));
        assert!(v.send_errors[&local_id].contains("may have been sent"));
        r.s.history_down.store(false, Ordering::SeqCst);
        r.s.history.lock().unwrap().push(there);
        r.send(Command::RetrySend { local_id });
        let v = r.until(|v| local_rows(v).is_empty()).await;
        assert_eq!(v.messages.last().unwrap().ts, "4000000000.000000");
        assert_eq!(posts(&r), 1, "document: {doc}");

        let r = start(Shared::plain()).await;
        let (local_id, _) = lost(&r, doc).await;
        r.s.post_ok.store(true, Ordering::SeqCst);
        r.send(Command::RetrySend { local_id });
        r.until(|v| local_rows(v).is_empty()).await;
        assert_eq!(posts(&r), 2, "document: {doc}");
    }
}
