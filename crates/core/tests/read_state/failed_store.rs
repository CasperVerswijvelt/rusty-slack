use super::*;

#[tokio::test(start_paused = true)]
async fn failed_store_write_still_raises_mark_all_wish_and_row() {
    let t4 = "1700000400.000000";
    let (r, _fs) = mark_all_then_failed_sync("failed-write-raise", t4).await;
    // The failed sync raised row and wish together: Undo leaves C40 at the other device's
    // read, and its queued mark goes out at that newer read.
    r.send(Command::UndoMarkAllRead);
    r.until(|v| unread_ids(v).contains(&"C1".to_string())).await;
    tokio::time::sleep(Duration::from_secs(150)).await;
    assert!(!row(&r.core.view(), "C40").unread);
    assert_eq!(sent(&r, "C40"), [t4]);
}

#[tokio::test(start_paused = true)]
async fn failed_store_write_keeps_mark_all_row_and_wish_in_step() {
    let t4 = "1700000400.000000";
    // The next good sync agrees with the raise: Undo still leaves C40 alone.
    let (r, fs) = mark_all_then_failed_sync("failed-write-next", t4).await;
    fs.fail(false);
    r.send(Command::Refresh);
    r.until(|v| v.status == Status::Ready).await;
    r.settle().await;
    r.send(Command::UndoMarkAllRead);
    r.until(|v| unread_ids(v).contains(&"C1".to_string())).await;
    tokio::time::sleep(Duration::from_secs(150)).await;
    assert!(!row(&r.core.view(), "C40").unread);
    assert_eq!(sent(&r, "C40"), [t4]);
}

#[tokio::test(start_paused = true)]
async fn counts_fetched_before_a_mark_settles_do_not_unread_the_row() {
    let r = start().await;
    let gate = hold_counts(&r).await;
    // A reconnect's counts are fetched while C1 is still unread at T1.
    r.gw.send(GatewayEvent::Connected).unwrap();
    r.settle().await;
    mark_c1_read(&r).await;
    gate.add_permits(10);
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert!(!row(&r.core.view(), "C1").unread);
    assert_eq!(sent(&r, "C1"), [T3]);
}

#[tokio::test(start_paused = true)]
async fn full_sync_fetched_before_a_mark_settles_does_not_unread_the_row() {
    let r = start().await;
    r.open("C1").await;
    let gate = Arc::new(Semaphore::new(0));
    *r.s.boot_gate.lock().unwrap() = Some(gate.clone());
    // A full sync fetches while C1 is still unread at T1.
    r.send(Command::Refresh);
    r.settle().await;
    mark_c1_read(&r).await;
    gate.add_permits(10);
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(r.core.view().status, Status::Ready);
    assert!(!row(&r.core.view(), "C1").unread);
    assert_eq!(sent(&r, "C1"), [T3]);
}

#[tokio::test(start_paused = true)]
async fn counts_fetched_after_a_mark_still_apply() {
    let r = start().await;
    let gate = hold_counts(&r).await;
    mark_c1_read(&r).await;
    // Then another device read C1 to t4, and a mention came at t5.
    let (t4, t5) = ("1700000400.000000", "1700000500.000000");
    *r.s.counts_payload.lock().unwrap() = Some(Counts {
        channels: vec![ConversationCounts {
            latest: Some(t5.into()),
            ..counts("C1", true, 1, Some(t4))
        }],
        mpims: vec![],
        ims: vec![],
        threads: Default::default(),
    });
    r.gw.send(GatewayEvent::Connected).unwrap();
    r.settle().await;
    gate.add_permits(10);
    tokio::time::sleep(Duration::from_secs(2)).await;
    let v = r.core.view();
    assert!(row(&v, "C1").unread);
    assert_eq!(row(&v, "C1").mentions, 1);
    assert_eq!(sent(&r, "C1"), [T3]);
}

#[tokio::test(start_paused = true)]
async fn refresh_during_failed_sync_runs_again() {
    let r = start().await;
    let gate = Arc::new(Semaphore::new(0));
    *r.s.boot_gate.lock().unwrap() = Some(gate.clone());
    r.s.boot_fail.store(1, Ordering::SeqCst);
    let boots = r.s.boots.load(Ordering::SeqCst);
    r.send(Command::Refresh);
    r.settle().await;
    assert_eq!(r.s.boots.load(Ordering::SeqCst), boots + 1);
    // Asked for while the first one waits in `user_boot`, which then fails.
    r.send(Command::Refresh);
    r.settle().await;
    gate.add_permits(10);
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(r.s.boots.load(Ordering::SeqCst), boots + 2);
    assert_eq!(r.core.view().status, Status::Ready);
}

#[tokio::test(start_paused = true)]
async fn failing_sync_without_refresh_does_not_retry() {
    let r = start().await;
    r.s.boot_fail.store(1, Ordering::SeqCst);
    let boots = r.s.boots.load(Ordering::SeqCst);
    r.send(Command::Refresh);
    r.until(|v| matches!(v.status, Status::Error(_))).await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(r.s.boots.load(Ordering::SeqCst), boots + 1);
    assert!(matches!(r.core.view().status, Status::Error(_)));
}

#[tokio::test(start_paused = true)]
async fn retry_after_failed_sync_refetches_open_conversation() {
    let r = start().await;
    r.open("C1").await;
    r.settle().await;
    let gate = Arc::new(Semaphore::new(0));
    *r.s.boot_gate.lock().unwrap() = Some(gate.clone());
    r.s.boot_fail.store(1, Ordering::SeqCst);
    let fetched = r.s.histories.lock().unwrap().len();
    r.send(Command::Refresh);
    r.settle().await;
    // A new conversation asks for a sync without a refetch while the Refresh waits.
    r.gw.send(GatewayEvent::Event(Event::MpimJoined {
        channel: "G9".into(),
    }))
    .unwrap();
    r.settle().await;
    gate.add_permits(10);
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(r.core.view().status, Status::Ready);
    // The retry run does the failed Refresh's refetch.
    assert_eq!(r.s.histories.lock().unwrap()[fetched..], ["C1"]);
}
