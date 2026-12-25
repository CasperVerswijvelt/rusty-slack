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
