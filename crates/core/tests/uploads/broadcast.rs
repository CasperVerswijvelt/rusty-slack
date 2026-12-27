//! Thread replies with files and "Also send to the channel" (#54): a channel-less complete,
//! then `files.share`.
use super::*;

/// A run with `a.txt` uploaded in the thread composer of [`ROOT`].
async fn uploaded_in_thread(f: Fake) -> (tempfile::TempDir, Run, String) {
    let (tmp, dir) = scratch();
    let a = write(&dir, "a.txt", b"aaa");
    let run = Run::start(f).await;
    let key = composer_key("C1", Some(ROOT));
    run.attach(&key, vec![a]);
    run.until(|v| uploaded_all(&v.pending_files.get(&key).cloned(), 1))
        .await;
    (tmp, run, key)
}

/// The shared message shows in the channel as a broadcast with its file.
async fn shows_broadcast(run: &Run) {
    run.until(|v| {
        v.messages
            .iter()
            .any(|m| m.ts == SHARED && m.broadcast && m.files.len() == 1)
    })
    .await;
}

#[tokio::test]
async fn broadcast_reply_with_files_completes_without_channel_then_shares() {
    let f = Fake::default();
    let (completed, shared) = (f.completed.clone(), f.shared.clone());
    let (_tmp, run, key) = uploaded_in_thread(f).await;
    run.send_with(Some(ROOT), "hello <there>", true);
    run.until(|v| !v.pending_files.contains_key(&key)).await;
    let calls = completed.lock().unwrap().clone();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, [("F1".to_string(), "a.txt".to_string())]);
    assert_eq!((calls[0].1.as_deref(), calls[0].2.as_deref()), (None, None));
    assert_eq!(calls[0].3, None, "the text goes with the share");
    let shares = shared.lock().unwrap().clone();
    assert_eq!(shares.len(), 1);
    let s = &shares[0];
    assert_eq!(s.files, ["F1"]);
    assert_eq!(s.channel, "C1");
    assert_eq!(s.thread_ts.as_deref(), Some(ROOT));
    assert!(s.broadcast);
    assert_eq!(s.comment, "hello &lt;there&gt;");
    assert_eq!(s.client_msg_id.len(), 36, "a uuid");
    shows_broadcast(&run).await;
}

#[tokio::test]
async fn reply_with_files_without_broadcast_completes_once() {
    let f = Fake::default();
    let (completed, shared) = (f.completed.clone(), f.shared.clone());
    let (_tmp, run, key) = uploaded_in_thread(f).await;
    run.send(Some(ROOT), "");
    run.until(|v| !v.pending_files.contains_key(&key)).await;
    let calls = completed.lock().unwrap().clone();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].1.as_deref(), Some("C1"));
    assert_eq!(calls[0].2.as_deref(), Some(ROOT));
    assert_eq!(calls[0].3, None, "blank text: no comment");
    assert!(shared.lock().unwrap().is_empty());
}

#[tokio::test]
async fn failed_share_restores_text_and_keeps_files() {
    let f = Fake::default();
    f.fail_share.store(1, Ordering::SeqCst);
    let (completed, shared) = (f.completed.clone(), f.shared.clone());
    let (_tmp, run, key) = uploaded_in_thread(f).await;
    run.send_with(Some(ROOT), "keep me", true);
    run.until(|v| !v.composer_restores.is_empty()).await;
    let v = run.core.view();
    let r = v.composer_restores.last().unwrap().clone();
    assert_eq!((r.key.as_str(), r.text.as_str()), (key.as_str(), "keep me"));
    let s = &v.pending_files[&key];
    assert_eq!(s.files.len(), 1, "the files stay");
    assert!(!s.sending && s.can_send_files, "Send works again");
    assert!(v.toast.is_some());
    assert_eq!(completed.lock().unwrap().len(), 1);
    assert_eq!(shared.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn share_retry_does_not_complete_twice() {
    let f = Fake::default();
    f.fail_share.store(1, Ordering::SeqCst);
    let (completed, shared) = (f.completed.clone(), f.shared.clone());
    let (_tmp, run, key) = uploaded_in_thread(f).await;
    run.send_with(Some(ROOT), "again", true);
    run.until(|v| !v.composer_restores.is_empty()).await;
    run.send_with(Some(ROOT), "again", true);
    run.until(|v| !v.pending_files.contains_key(&key)).await;
    assert_eq!(completed.lock().unwrap().len(), 1, "completed once");
    let shares = shared.lock().unwrap().clone();
    assert_eq!(shares.len(), 2);
    assert_eq!(shares[1].files, ["F1"]);
    assert_eq!(shares[1].comment, "again");
    shows_broadcast(&run).await;
}

#[tokio::test]
async fn share_retry_reuses_client_msg_id() {
    // The first share's reply is lost: Slack may have posted it, so the retry must carry the
    // same id for Slack to drop a duplicate.
    let f = Fake {
        share_lost: AtomicUsize::new(1),
        ..Fake::default()
    };
    f.fail_share.store(1, Ordering::SeqCst);
    let shared = f.shared.clone();
    let (_tmp, run, key) = uploaded_in_thread(f).await;
    run.send_with(Some(ROOT), "once", true);
    run.until(|v| !v.composer_restores.is_empty()).await;
    run.send_with(Some(ROOT), "once", true);
    run.until(|v| !v.pending_files.contains_key(&key)).await;
    let shares = shared.lock().unwrap().clone();
    assert_eq!(shares.len(), 2);
    assert_eq!(shares[0].client_msg_id.len(), 36, "a uuid");
    assert_eq!(shares[0].client_msg_id, shares[1].client_msg_id);
}

/// Sends `a.txt` as a broadcast whose share fails `sends` times, then removes it from the
/// strip.
async fn remove_after_failed_share(f: Fake, sends: u64) {
    let (_tmp, run, key) = uploaded_in_thread(f).await;
    let mut seen = 0;
    for _ in 0..sends {
        run.send_with(Some(ROOT), "never mind", true);
        run.until(|v| v.composer_restores.last().is_some_and(|r| r.seq > seen))
            .await;
        seen = run.core.view().composer_restores.last().unwrap().seq;
    }
    let local_id = run.core.view().pending_files[&key].files[0].local_id;
    run.core.send(Command::RemovePending {
        key: key.clone(),
        local_id,
    });
    run.until(|v| !v.pending_files.contains_key(&key)).await;
}

#[tokio::test]
async fn removing_completed_unshared_file_deletes_it() {
    let f = Fake::default();
    f.fail_share.store(1, Ordering::SeqCst);
    let deleted = f.deleted.clone();
    remove_after_failed_share(f, 1).await;
    for _ in 0..100 {
        if !deleted.lock().unwrap().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(*deleted.lock().unwrap(), ["F1"], "the private orphan goes");
}

#[tokio::test(flavor = "multi_thread")]
async fn quitting_deletes_refused_share_files_left_in_a_strip() {
    let f = Fake::default();
    f.fail_share.store(1, Ordering::SeqCst);
    let deleted = f.deleted.clone();
    let (_tmp, run, _key) = uploaded_in_thread(f).await;
    run.send_with(Some(ROOT), "never mind", true);
    run.until(|v| !v.composer_restores.is_empty()).await;
    assert!(deleted.lock().unwrap().is_empty());
    // Quit flushes twice (on_quit and its cleanup): the file goes once.
    tokio::task::block_in_place(|| run.core.flush_drafts());
    tokio::task::block_in_place(|| run.core.flush_drafts());
    assert_eq!(
        *deleted.lock().unwrap(),
        ["F1"],
        "the private orphan goes on quit"
    );
}

#[tokio::test]
async fn signing_out_deletes_refused_share_files_left_in_a_strip() {
    let f = Fake::default();
    f.fail_share.store(1, Ordering::SeqCst);
    let deleted = f.deleted.clone();
    let (_tmp, run, _key) = uploaded_in_thread(f).await;
    run.send_with(Some(ROOT), "never mind", true);
    run.until(|v| !v.composer_restores.is_empty()).await;
    run.core.send(Command::SignOut);
    for _ in 0..100 {
        if !deleted.lock().unwrap().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(*deleted.lock().unwrap(), ["F1"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn discarding_deletes_refused_share_files_once() {
    let f = Fake::default();
    f.fail_share.store(1, Ordering::SeqCst);
    let deleted = f.deleted.clone();
    let (_tmp, run, key) = uploaded_in_thread(f).await;
    run.send_with(Some(ROOT), "never mind", true);
    run.until(|v| !v.composer_restores.is_empty()).await;
    run.core.send(Command::DiscardPending { key: key.clone() });
    run.until(|v| !v.pending_files.contains_key(&key)).await;
    for _ in 0..100 {
        if !deleted.lock().unwrap().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    // Quit finds nothing left to delete.
    tokio::task::block_in_place(|| run.core.flush_drafts());
    assert_eq!(*deleted.lock().unwrap(), ["F1"]);
}

// Paused time: the sleep ends once every task that can run has run.
#[tokio::test(start_paused = true)]
async fn removing_file_after_lost_share_reply_deletes_nothing() {
    let f = Fake {
        share_lost: AtomicUsize::new(1),
        ..Fake::default()
    };
    f.fail_share.store(1, Ordering::SeqCst);
    let deleted = f.deleted.clone();
    remove_after_failed_share(f, 1).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(
        deleted.lock().unwrap().is_empty(),
        "the share may have posted it"
    );
}

// Paused time: the sleep ends once every task that can run has run.
#[tokio::test(start_paused = true)]
async fn removal_after_ambiguous_then_refused_share_deletes_nothing() {
    // The reply to the first share is lost; Slack refuses the retry (already shared).
    let f = Fake {
        share_lost: AtomicUsize::new(1),
        ..Fake::default()
    };
    f.fail_share.store(2, Ordering::SeqCst);
    let (deleted, shared) = (f.deleted.clone(), f.shared.clone());
    remove_after_failed_share(f, 2).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(shared.lock().unwrap().len(), 2);
    assert!(
        deleted.lock().unwrap().is_empty(),
        "the first share may have posted it"
    );
}

// Paused time: the sleep ends once every task that can run has run.
#[tokio::test(start_paused = true)]
async fn removing_uncompleted_file_deletes_nothing() {
    let f = Fake::default();
    let deleted = f.deleted.clone();
    let (_tmp, run, key) = uploaded_in_thread(f).await;
    let local_id = run.core.view().pending_files[&key].files[0].local_id;
    run.core.send(Command::RemovePending {
        key: key.clone(),
        local_id,
    });
    run.until(|v| !v.pending_files.contains_key(&key)).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(deleted.lock().unwrap().is_empty());
}
