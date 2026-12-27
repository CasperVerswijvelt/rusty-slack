//! Which posted notifications are taken back.

use crate::realtime_support::*;
use slack_core::NoticeCommand;

const ROOT: &str = "1700000100.000100";

async fn run() -> Run {
    let (f, gw) = fake();
    start(f, gw).await
}

/// The ids of what is posted after `events`.
async fn posted(r: &Run, events: Vec<Event>) -> Vec<String> {
    for e in events {
        r.event(e);
    }
    r.settle().await;
    r.core.take_notifications().iter().map(|n| n.id()).collect()
}

/// The ids taken back after `events`.
async fn gone(r: &Run, events: Vec<Event>) -> Vec<String> {
    for e in events {
        r.event(e);
    }
    r.settle().await;
    r.core.take_withdrawn()
}

fn marked(channel: &str, ts: &str) -> Event {
    Event::Marked {
        channel: channel.into(),
        ts: ts.into(),
        unread_count: None,
        mention_count: None,
    }
}

fn thread_marked(channel: &str, last_read: &str) -> Event {
    Event::ThreadMarked {
        channel: channel.into(),
        thread_ts: ROOT.into(),
        last_read: Some(last_read.into()),
    }
}

/// A reply in D1's thread.
fn answer(ts: &str) -> Event {
    new_message("D1", reply(ts, ROOT, "U1", "answer"))
}

#[tokio::test(start_paused = true)]
async fn a_read_mark_takes_back_what_it_covers() {
    let r = run().await;
    let sent = vec![
        new_message("D1", msg(C, "U1", "one")),
        new_message("D1", msg(E, "U1", "two")),
        new_message("C2", msg(D, "U1", "<!here> three")),
    ];
    let ids = posted(&r, sent).await;
    assert_eq!(ids.len(), 3);
    assert!(!ids[0].contains("one"));
    assert_eq!(gone(&r, vec![marked("D1", D)]).await, ids[..1]);
    assert_eq!(gone(&r, vec![marked("D1", E)]).await, ids[1..2]);
    // Unread again brings nothing back.
    assert!(gone(&r, vec![marked("C2", ROOT)]).await.is_empty());
    assert_eq!(gone(&r, vec![marked("C2", D)]).await, ids[2..]);
    assert!(gone(&r, vec![marked("C2", E)]).await.is_empty());
}

#[tokio::test(start_paused = true)]
async fn mark_all_read_takes_them_back() {
    let r = run().await;
    let ids = posted(&r, vec![new_message("D1", msg(C, "U1", "one"))]).await;
    r.send(Command::MarkAllRead);
    assert_eq!(gone(&r, vec![]).await, ids);
}

#[tokio::test(start_paused = true)]
async fn one_read_before_it_is_posted_is_not_posted() {
    let r = run().await;
    r.event(new_message("D1", msg(C, "U1", "one")));
    r.event(marked("D1", C));
    r.settle().await;
    assert!(r.core.take_notifications().is_empty());
    assert!(r.core.take_withdrawn().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_thread_seen_on_screen_takes_back_its_replies() {
    let r = run().await;
    let ids = posted(&r, vec![answer(C), answer(E)]).await;
    r.send(Command::Notices(NoticeCommand::ThreadSeen {
        channel: "D1".into(),
        root: ROOT.into(),
        ts: D.into(),
    }));
    assert_eq!(gone(&r, vec![]).await, ids[..1]);
}

#[tokio::test(start_paused = true)]
async fn a_thread_reply_needs_the_thread_read() {
    let r = run().await;
    let ids = posted(&r, vec![answer(C), answer(E)]).await;
    assert_eq!(ids.len(), 2);
    // The channel's mark does not read a thread.
    assert!(gone(&r, vec![marked("D1", E)]).await.is_empty());
    assert_eq!(gone(&r, vec![thread_marked("D1", D)]).await, ids[..1]);
    assert_eq!(gone(&r, vec![thread_marked("D1", E)]).await, ids[1..]);
}

#[tokio::test(start_paused = true)]
async fn a_reply_also_sent_to_the_channel_goes_with_its_mark() {
    let r = run().await;
    let mut broadcast = reply(C, ROOT, "U1", "for all");
    broadcast.subtype = Some("thread_broadcast".into());
    let ids = posted(&r, vec![new_message("D1", broadcast.clone())]).await;
    assert_eq!(gone(&r, vec![marked("D1", C)]).await, ids);
}

#[tokio::test(start_paused = true)]
async fn a_reply_also_sent_to_the_channel_goes_with_its_threads_mark() {
    let r = run().await;
    let mut broadcast = reply(C, ROOT, "U1", "for all");
    broadcast.subtype = Some("thread_broadcast".into());
    let ids = posted(&r, vec![new_message("D1", broadcast)]).await;
    assert_eq!(gone(&r, vec![thread_marked("D1", C)]).await, ids);
}

#[tokio::test(start_paused = true)]
async fn a_mark_on_a_join_line_reads_what_came_before_it() {
    let r = run().await;
    let join = |ts| {
        let mut line = msg(ts, "U2", "has joined the channel");
        line.subtype = Some("channel_join".into());
        new_message("C2", line)
    };
    // The mark is on the first of two lines that show as one row.
    let sent = vec![
        new_message("C2", msg(C, "U1", "<!here> one")),
        join(D),
        join(E),
        new_message("C2", msg("1700000900.000100", "U1", "<!here> two")),
    ];
    let ids = posted(&r, sent).await;
    assert_eq!(ids.len(), 2);
    assert_eq!(gone(&r, vec![marked("C2", D)]).await, ids[..1]);
}

#[tokio::test(start_paused = true)]
async fn a_deleted_message_takes_its_notification_away() {
    let r = run().await;
    let sent = vec![answer(C), new_message("D1", msg(E, "U1", "two"))];
    let ids = posted(&r, sent).await;
    let delete = Event::MessageDeleted {
        channel: "D1".into(),
        ts: C.into(),
    };
    assert_eq!(gone(&r, vec![delete]).await, ids[..1]);
}

#[tokio::test(start_paused = true)]
async fn signing_out_takes_all_of_them() {
    let r = run().await;
    let sent = vec![answer(C), new_message("D1", msg(E, "U1", "two"))];
    let ids = posted(&r, sent).await;
    r.send(Command::SignOut);
    assert_eq!(gone(&r, vec![]).await, ids);
}

#[tokio::test(start_paused = true)]
async fn an_earlier_runs_notifications_go_once_read() {
    let r = run().await;
    let ids = posted(&r, vec![new_message("D1", msg(C, "U1", "one"))]).await;
    let other = run().await;
    other.send(Command::Notices(NoticeCommand::Adopt(ids.clone())));
    assert!(gone(&other, vec![]).await.is_empty());
    assert_eq!(gone(&other, vec![marked("D1", C)]).await, ids);
}
