//! Marks that did not reach Slack go out later, unless another device was further.
use super::*;

const T4: &str = "1700000400.000000";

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
