//! Taking back a message while live events come in.

use crate::realtime_support::*;
use slack_api::Event;
use slack_core::Command;

const D: &str = "1700000400.000100";
const E: &str = "1700000500.000100";

/// "typo" sent to #general, open with two older messages.
async fn typo() -> Run {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    r.send(send_text("C1", "typo"));
    r.until(|v| v.messages.len() == 3 && v.messages.iter().all(|m| m.local_id.is_none()))
        .await;
    r
}

#[tokio::test(start_paused = true)]
async fn only_the_message_sent_here_goes_and_its_late_echo_stays_away() {
    let r = typo().await;
    r.event(new_message("C1", msg(D, "U1", "theirs")));
    r.event(new_message("C1", msg(E, ME, "from my phone")));
    r.until(|v| v.messages.len() == 5).await;
    r.send(Command::TakeBack("C1".into()));
    r.until(|v| v.taken_back == 1).await;
    r.event(new_message("C1", msg(&posted_ts(0), ME, "typo")));
    r.event(Event::MessageDeleted {
        channel: "C1".into(),
        ts: posted_ts(0),
    });
    r.send(Command::TakeBack("C1".into()));
    r.settle().await;
    let v = r.core.view();
    assert_eq!(texts(&v.messages)[2..], ["theirs", "from my phone"]);
    assert_eq!((v.taken_back, v.composer_restores.len()), (1, 1));
}

#[tokio::test(start_paused = true)]
async fn one_deleted_elsewhere_or_sent_there_is_not_offered() {
    let r = typo().await;
    r.event(Event::MessageDeleted {
        channel: "C1".into(),
        ts: posted_ts(0),
    });
    r.event(new_message("C1", msg(E, ME, "from my phone")));
    r.send(Command::TakeBack("C1".into()));
    r.settle().await;
    let v = r.core.view();
    assert_eq!(texts(&v.messages)[2..], ["from my phone"]);
    assert_eq!((v.taken_back, v.composer_restores.len()), (0, 0));
}

/// "typo" sent, its delete and every look without an answer: it shows again.
async fn lost(store: Store) -> (Run, Arc<AtomicBool>) {
    let (f, gw) = fake();
    let lost = f.lost.clone();
    let r = start_on(store, f, gw).await;
    r.open("C1", 2).await;
    r.send(send_text("C1", "typo"));
    r.until(|v| v.messages.len() == 3 && v.messages.iter().all(|m| m.local_id.is_none()))
        .await;
    lost.store(true, Ordering::SeqCst);
    r.send(Command::TakeBack("C1".into()));
    tokio::time::sleep(Duration::from_secs(5)).await;
    let v = r.core.view();
    assert_eq!((v.messages.len(), v.taken_back), (3, 0));
    (r, lost)
}

#[tokio::test(start_paused = true)]
async fn a_lost_answer_and_then_the_deletion_gives_the_text_back_through_the_draft() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("cache.db");
    let (r, _lost) = lost(with_workspace(Store::open(&path).unwrap())).await;
    r.event(Event::MessageDeleted {
        channel: "C1".into(),
        ts: posted_ts(0),
    });
    let v = r.until(|v| v.taken_back == 1).await;
    assert_eq!((v.messages.len(), v.composer_restores.len()), (2, 1));
    // On disk before the box has it.
    let store = Store::open(&path).unwrap();
    let drafts = store.drafts_timed().unwrap();
    assert_eq!((drafts.len(), store.outbox().unwrap().len()), (1, 0));
    assert!(drafts[0].1.contains("typo"), "{drafts:?}");
}

/// The deletion was missed too: the connection or a reopened conversation finds out.
#[tokio::test(start_paused = true)]
async fn a_lost_answer_and_a_missed_deletion_are_settled_later() {
    for reconnects in [true, false] {
        let (r, lost) = lost(store_with_workspace()).await;
        lost.store(false, Ordering::SeqCst);
        if reconnects {
            reconnect(&r).await;
        } else {
            r.send(Command::OpenChannel("C1".into()));
        }
        let v = r.until(|v| v.taken_back == 1).await;
        assert_eq!(v.composer_restores[0].text, "typo");
        r.settle().await;
        assert_eq!(r.core.view().messages.len(), 2);
    }
}

/// Nothing is told and nothing reopened: a last look before the limit finds out.
#[tokio::test(start_paused = true)]
async fn a_last_look_settles_a_lost_answer() {
    let (r, lost) = lost(store_with_workspace()).await;
    lost.store(false, Ordering::SeqCst);
    let v = r.until(|v| v.taken_back == 1).await;
    assert_eq!(v.composer_restores[0].text, "typo");
}
