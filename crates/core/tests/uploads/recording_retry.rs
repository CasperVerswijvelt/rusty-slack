//! A recording is reported sent only when its message is on Slack, and never posts twice.
use super::recording::{ID, failed, recording};
use super::*;

const UNCONFIRMED: &str = "Slack did not confirm it. Try again to check.";

fn fake(answers: &[Answer]) -> Fake {
    Fake {
        answers: Mutex::new(answers.iter().copied().collect()),
        ..Fake::default()
    }
}

#[tokio::test(start_paused = true)]
async fn retry_reuses_the_upload_and_never_posts_twice() {
    // The reply is lost and Slack cannot be asked: it was posted, or not.
    for (name, first, calls) in [("posted", Answer::LostPosted, 1), ("lost", Answer::Lost, 2)] {
        let path = recording(&temp_dir(&format!("record-retry-{name}")));
        let f = fake(&[first, Answer::Posted]);
        let (slots, completed) = (f.slots.clone(), f.completed.clone());
        let (posts, offline) = (f.posts.clone(), f.offline.clone());
        let run = Run::start(f).await;
        offline.store(true, Ordering::SeqCst);
        run.record(ID, "C1", &path, "hi", false);
        let o = run.outcome(0).await;
        assert_eq!(failed(&o), UNCONFIRMED);
        // Still no way to know: it does not post on a guess.
        run.record(ID, "C1", &path, "hi", false);
        let o = run.outcome(o.seq).await;
        assert_eq!(failed(&o), UNCONFIRMED);
        assert_eq!(completed.lock().unwrap().len(), 1, "{name}");
        offline.store(false, Ordering::SeqCst);
        run.record(ID, "C1", &path, "hi", false);
        let o = run.outcome(o.seq).await;
        assert_eq!((&o.result, &o.text), (&Ok(()), &None), "{name}");
        assert_eq!(completed.lock().unwrap().len(), calls, "{name}");
        assert_eq!(posts.lock().unwrap().len(), 1, "{name}: one message");
        assert_eq!(slots.lock().unwrap().len(), 1, "{name}: uploaded once");
        run.until(|v| v.messages.iter().any(|m| m.ts == POSTED))
            .await;
    }
}

/// The first attempt was sent after all: what was typed or attached since stays.
#[tokio::test(start_paused = true)]
async fn text_and_files_added_after_a_lost_reply_stay() {
    let dir = temp_dir("record-retry-more");
    let (path, a, b) = (
        recording(&dir),
        write(&dir, "a.txt", b"aaa"),
        write(&dir, "b.txt", b"bbb"),
    );
    let f = fake(&[Answer::LostPosted]);
    let (completed, offline) = (f.completed.clone(), f.offline.clone());
    let run = Run::start(f).await;
    offline.store(true, Ordering::SeqCst);
    run.attach("C1", vec![a]);
    run.record(ID, "C1", &path, "first", false);
    let o = run.outcome(0).await;
    run.attach("C1", vec![b]);
    offline.store(false, Ordering::SeqCst);
    run.record(ID, "C1", &path, "other words", false);
    let o = run.outcome(o.seq).await;
    assert!(o.result.is_ok());
    assert_eq!(o.text, Some(Doc::from_mrkdwn("other words")));
    let s = run.strip("C1").unwrap();
    let names: Vec<&str> = s.files.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["b.txt"], "a.txt went with the first");
    assert_eq!(completed.lock().unwrap().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn an_accepted_post_is_sent_only_once_its_message_is_found() {
    for (name, answer) in [
        ("unnamed", Answer::Unnamed),
        ("lost", Answer::LostPosted),
        ("nowhere", Answer::Nowhere),
    ] {
        let path = recording(&temp_dir(&format!("record-find-{name}")));
        let run = Run::start(fake(&[answer])).await;
        run.record(ID, "C1", &path, "", false);
        let o = run.outcome(0).await;
        if answer == Answer::Nowhere {
            assert_eq!(failed(&o), UNCONFIRMED);
        } else {
            assert_eq!(o.result, Ok(()), "{name}");
            run.until(|v| v.messages.iter().any(|m| m.ts == POSTED))
                .await;
        }
    }
}

/// Slack refused it, so nothing was posted: a retry uploads again, in case the upload expired.
#[tokio::test]
async fn a_refused_post_uploads_again_on_retry() {
    let path = recording(&temp_dir("record-expired"));
    let f = fake(&[Answer::Refused("file_not_found"), Answer::Posted]);
    let (slots, posts) = (f.slots.clone(), f.posts.clone());
    let run = Run::start(f).await;
    run.record(ID, "C1", &path, "hi", false);
    let o = run.outcome(0).await;
    assert_eq!(failed(&o), "Slack returned an error: file_not_found");
    run.record(ID, "C1", &path, "hi", false);
    assert!(run.outcome(o.seq).await.result.is_ok());
    assert_eq!(slots.lock().unwrap().len(), 2);
    assert_eq!(posts.lock().unwrap().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_reply_also_sent_to_channel_reports_sent_only_when_shared() {
    let path = recording(&temp_dir("record-broadcast"));
    let key = composer_key("C1", Some(ROOT));
    let f = fake(&[
        Answer::Refused("not_in_channel"),
        Answer::Lost,
        Answer::Posted,
    ]);
    let (completed, shared) = (f.completed.clone(), f.shared.clone());
    let run = Run::start(f).await;
    run.record(ID, &key, &path, "both", true);
    let o = run.outcome(0).await;
    assert_eq!(failed(&o), "Slack returned an error: not_in_channel");
    assert_eq!(
        completed.lock().unwrap()[0].1,
        None,
        "completed, not shared"
    );
    run.record(ID, &key, &path, "both", true);
    let o = run.outcome(o.seq).await;
    assert_eq!(failed(&o), UNCONFIRMED);
    run.record(ID, &key, &path, "both", true);
    assert!(run.outcome(o.seq).await.result.is_ok());
    assert_eq!(completed.lock().unwrap().len(), 1, "completed once");
    let shares = shared.lock().unwrap().clone();
    assert_eq!(shares.len(), 3);
    assert!(shares.iter().all(|s| s.broadcast));
    assert_eq!(shares[1].client_msg_id, shares[2].client_msg_id);
    run.until(|v| v.messages.iter().any(|m| m.ts == SHARED && m.broadcast))
        .await;
}

/// The lost first attempt went to the thread alone; asked for the channel too, it is not sent.
#[tokio::test(start_paused = true)]
async fn a_reply_found_in_the_thread_alone_is_not_sent_to_the_channel() {
    let path = recording(&temp_dir("record-thread-only"));
    let key = composer_key("C1", Some(ROOT));
    let f = fake(&[Answer::LostPosted]);
    let (offline, posts) = (f.offline.clone(), f.posts.clone());
    let run = Run::start(f).await;
    offline.store(true, Ordering::SeqCst);
    run.record(ID, &key, &path, "", false);
    let o = run.outcome(0).await;
    offline.store(false, Ordering::SeqCst);
    run.record(ID, &key, &path, "", true);
    let o = run.outcome(o.seq).await;
    assert_eq!(
        failed(&o),
        "It was sent to the thread, but not to the channel."
    );
    run.record(ID, &key, &path, "", false);
    assert!(run.outcome(o.seq).await.result.is_ok());
    assert_eq!(posts.lock().unwrap().len(), 1);
}

/// A discard deletes the private file a refused share left, never one a message may hold.
#[tokio::test(start_paused = true)]
async fn a_discard_deletes_only_a_file_no_message_holds() {
    for (name, answer, gone) in [
        ("refused", Answer::Refused("not_in_channel"), vec!["F1"]),
        ("unclear", Answer::Refused("internal_error"), vec![]),
        ("lost", Answer::LostPosted, vec![]),
    ] {
        let path = recording(&temp_dir(&format!("record-discard-{name}")));
        let f = fake(&[answer]);
        let (deleted, offline) = (f.deleted.clone(), f.offline.clone());
        let run = Run::start(f).await;
        offline.store(true, Ordering::SeqCst);
        run.record(ID, &composer_key("C1", Some(ROOT)), &path, "", true);
        run.outcome(0).await;
        run.core.send(Command::DiscardRecording { id: ID.into() });
        run.settle().await;
        assert_eq!(*deleted.lock().unwrap(), gone, "{name}");
        assert!(path.exists());
    }
}
