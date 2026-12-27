//! Marks that did not reach Slack go out later, unless another device was further.
use super::*;

const T4: &str = "1700000400.000000";
const T9: &str = "1700000900.000000";

/// C1 and C2 marked read while Slack answers with a 5xx.
async fn read_while_down() -> Run {
    let r = start().await;
    r.s.down.store(true, Ordering::SeqCst);
    r.send(Command::MarkAllRead);
    r.until(|v| unread_ids(v).is_empty()).await;
    tokio::time::sleep(Duration::from_secs(60)).await;
    assert_eq!(r.marks().len(), 1, "one try, the others wait too");
    r.s.down.store(false, Ordering::SeqCst);
    r
}

#[tokio::test(start_paused = true)]
async fn kept_marks_go_out_on_reconnect() {
    let r = read_while_down().await;
    // The counts of the reconnect still say unread.
    r.gw.send(GatewayEvent::Connected).unwrap();
    tokio::time::sleep(Duration::from_secs(10)).await;
    for id in ["C1", "C2", "D1"] {
        assert_eq!(landed(&r, id), [T3], "{id}");
        assert!(!row(&r.core.view(), id).unread, "{id}");
    }
}

#[tokio::test(start_paused = true)]
async fn kept_marks_go_out_with_the_next_one() {
    let r = read_while_down().await;
    r.send(Command::MarkUnread {
        channel: "C3".into(),
        ts: T3.into(),
    });
    tokio::time::sleep(Duration::from_secs(10)).await;
    assert_eq!(landed(&r, "C3"), [ts_before(T3)]);
    assert_eq!(landed(&r, "C1"), [T3]);
}

/// Another device went further, seen in the counts or as an event: that stands.
#[tokio::test(start_paused = true)]
async fn a_newer_server_position_beats_a_kept_mark() {
    for unread in [false, true] {
        let r = start().await;
        r.send(Command::MarkRead {
            channel: "C1".into(),
        });
        r.until(|v| !row(v, "C1").unread).await;
        r.settle().await;
        r.s.down.store(true, Ordering::SeqCst);
        if unread {
            r.send(Command::MarkUnread {
                channel: "C1".into(),
                ts: T2.into(),
            });
            r.until(|v| row(v, "C1").unread).await;
        } else {
            r.send(Command::MarkAllRead);
        }
        r.settle().await;
        // Where it stood before is not newer.
        echo(&r, "C1", T3, 0);
        r.settle().await;
        assert_eq!(row(&r.core.view(), "C1").unread, unread);
        echo(&r, "C1", T4, 0);
        r.until(|v| !row(v, "C1").unread).await;
        r.s.down.store(false, Ordering::SeqCst);
        *r.s.counts_payload.lock().unwrap() = Some(Counts {
            channels: vec![
                counts("C1", false, 0, Some(T4)),
                counts("C2", false, 0, Some(T4)),
            ],
            mpims: vec![],
            ims: vec![],
            threads: Default::default(),
        });
        r.gw.send(GatewayEvent::Connected).unwrap();
        tokio::time::sleep(Duration::from_secs(10)).await;
        assert_eq!(landed(&r, "C1"), [T3], "marked unread: {unread}");
        assert!(landed(&r, "C2").is_empty());
    }
}

/// What Slack counts once a message at [`T9`] came to C1 and D1, whose marks it never got.
fn counts_with_a_newer_one() -> Counts {
    let newer = |id, mentions| ConversationCounts {
        latest: Some(T9.into()),
        ..counts(id, true, mentions, Some(T1))
    };
    Counts {
        channels: vec![newer("C1", 1), counts("C2", true, 2, Some(T1))],
        mpims: vec![],
        ims: vec![newer("D1", 1)],
        threads: Default::default(),
    }
}

/// A kept mark says nothing of a message written after it: that one is unread, on a reconnect
/// and after a full sync, before the mark goes out and after.
#[tokio::test(start_paused = true)]
async fn a_message_newer_than_a_kept_mark_is_unread() {
    for full in [false, true] {
        let r = read_while_down().await;
        r.s.down.store(true, Ordering::SeqCst);
        *r.s.counts_payload.lock().unwrap() = Some(counts_with_a_newer_one());
        if full {
            r.send(Command::Refresh);
        } else {
            r.gw.send(GatewayEvent::Connected).unwrap();
        }
        tokio::time::sleep(Duration::from_secs(10)).await;
        let shown = |id: &str| {
            let v = r.core.view();
            (row(&v, id).unread, row(&v, id).mentions)
        };
        for id in ["C1", "D1"] {
            assert_eq!(shown(id), (true, 1), "{id}, full sync: {full}");
        }
        assert_eq!(shown("C2"), (false, 0), "nothing newer there");
        r.s.down.store(false, Ordering::SeqCst);
        r.gw.send(GatewayEvent::Connected).unwrap();
        tokio::time::sleep(Duration::from_secs(10)).await;
        for id in ["C1", "D1"] {
            assert_eq!(landed(&r, id), [T3], "{id}");
            assert_eq!(shown(id), (true, 1), "{id} once sent, full sync: {full}");
        }
        assert_eq!(shown("C2"), (false, 0));
    }
}

/// Slack's own count for the position of the kept mark is right, also before the mark's answer.
#[tokio::test(start_paused = true)]
async fn the_event_of_a_kept_mark_brings_its_counts() {
    let r = read_while_down().await;
    r.s.down.store(true, Ordering::SeqCst);
    let mut old = counts_with_a_newer_one();
    old.ims[0].mention_count = 4;
    *r.s.counts_payload.lock().unwrap() = Some(old);
    r.gw.send(GatewayEvent::Connected).unwrap();
    r.until(|v| row(v, "D1").unread).await;
    let marked = Event::Marked {
        channel: "D1".into(),
        ts: T3.into(),
        unread_count: Some(1),
        mention_count: Some(1),
    };
    r.gw.send(GatewayEvent::Event(marked)).unwrap();
    r.until(|v| row(v, "D1").mentions == 1).await;
    assert!(row(&r.core.view(), "D1").unread);
}

/// Marked unread while Slack was away: Slack still counts it as read.
#[tokio::test(start_paused = true)]
async fn a_kept_mark_unread_stays_unread_with_a_newer_message() {
    let r = start().await;
    r.s.down.store(true, Ordering::SeqCst);
    r.send(Command::MarkUnread {
        channel: "C3".into(),
        ts: T3.into(),
    });
    r.until(|v| row(v, "C3").unread).await;
    r.settle().await;
    *r.s.counts_payload.lock().unwrap() = Some(Counts {
        channels: vec![ConversationCounts {
            latest: Some(T9.into()),
            ..counts("C3", false, 0, Some(T3))
        }],
        mpims: vec![],
        ims: vec![],
        threads: Default::default(),
    });
    r.gw.send(GatewayEvent::Connected).unwrap();
    tokio::time::sleep(Duration::from_secs(10)).await;
    assert!(row(&r.core.view(), "C3").unread);
}
