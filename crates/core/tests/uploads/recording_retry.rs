//! A recording is reported sent only when its message is on Slack, and never posts twice.
use super::recording::{ID, failed, recording};
use super::*;
use slack_core::record::{RecordKind, RecordTarget, RecordingStore};

const UNCONFIRMED: &str = "Slack did not confirm it. Try again to check.";
const CHECK: &str = "Slack did not confirm it. Check the conversation before you try again.";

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
        let (_tmp, at) = scratch();
        let path = recording(&at);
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
    let (_tmp, dir) = scratch();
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
    let (_tmp, at) = scratch();
    for (name, answer) in [
        ("unnamed", Answer::Unnamed),
        ("lost", Answer::LostPosted),
        ("nowhere", Answer::Nowhere),
    ] {
        let path = recording(&at);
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
    let (_tmp, at) = scratch();
    let path = recording(&at);
    let f = fake(&[Answer::Refused("file_not_found"), Answer::Posted]);
    let (slots, posts) = (f.slots.clone(), f.posts.clone());
    let run = Run::start(f).await;
    run.record(ID, "C1", &path, "hi", false);
    let o = run.outcome(0).await;
    assert_eq!(failed(&o), "Slack returned an error (file_not_found).");
    run.record(ID, "C1", &path, "hi", false);
    assert!(run.outcome(o.seq).await.result.is_ok());
    assert_eq!(slots.lock().unwrap().len(), 2);
    assert_eq!(posts.lock().unwrap().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_reply_also_sent_to_channel_reports_sent_only_when_shared() {
    let (_tmp, at) = scratch();
    let path = recording(&at);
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
    assert_eq!(failed(&o), "You are not in this channel.");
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
    let (_tmp, at) = scratch();
    let path = recording(&at);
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
    let (_tmp, at) = scratch();
    for (name, answer, gone) in [
        ("refused", Answer::Refused("not_in_channel"), vec!["F1"]),
        ("unclear", Answer::Refused("internal_error"), vec![]),
        ("lost", Answer::LostPosted, vec![]),
    ] {
        let path = recording(&at);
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

/// A failed connect posted nothing: a plain failure, and Retry posts at once.
#[tokio::test]
async fn a_post_that_never_reached_slack_is_a_plain_failure() {
    let (_tmp, at) = scratch();
    let path = recording(&at);
    let f = fake(&[Answer::Unreached, Answer::Posted]);
    let (completed, slots) = (f.completed.clone(), f.slots.clone());
    let run = Run::start(f).await;
    run.record(ID, "C1", &path, "hi", false);
    let o = run.outcome(0).await;
    assert_ne!(failed(&o), UNCONFIRMED);
    run.record(ID, "C1", &path, "hi", false);
    assert!(run.outcome(o.seq).await.result.is_ok());
    assert_eq!(completed.lock().unwrap().len(), 2);
    assert_eq!(slots.lock().unwrap().len(), 1, "uploaded once");
}

/// A full page whose oldest message is `ts`, with more before it.
pub(super) fn page(ts: &str, cursor: Option<&str>) -> HistoryPage {
    // Slack repeats the root on every page of its thread: it says nothing of the page's age.
    let messages = [ROOT, ts].map(|ts| Message {
        ts: ts.into(),
        ..Default::default()
    });
    HistoryPage {
        messages: messages[usize::from(cursor.is_none())..].to_vec(),
        has_more: true,
        next_cursor: cursor.map(Into::into),
    }
}

/// This computer's clock is an hour ahead: messages newer than the send look older than it. The
/// look goes on to the one that was sent, and does not send it twice.
#[tokio::test(start_paused = true)]
async fn a_wrong_clock_does_not_end_the_look_early() {
    let (_tmp, at) = scratch();
    let path = recording(&at);
    let mut f = fake(&[Answer::LostPosted, Answer::Posted]);
    f.clock = -3600;
    let (completed, offline, pages) = (f.completed.clone(), f.offline.clone(), f.pages.clone());
    let run = Run::start(f).await;
    offline.store(true, Ordering::SeqCst);
    run.record(ID, "C1", &path, "", false);
    let o = run.outcome(0).await;
    assert_eq!(failed(&o), UNCONFIRMED);
    offline.store(false, Ordering::SeqCst);
    let newer = format!("{}.000100", chrono::Utc::now().timestamp() - 3600);
    pages.lock().unwrap().push_back(page(&newer, None));
    run.record(ID, "C1", &path, "", false);
    assert_eq!(run.outcome(o.seq).await.result, Ok(()));
    assert_eq!(completed.lock().unwrap().len(), 1, "sent once");
}

/// The look for a lost message pages back until it is found, or passed.
#[tokio::test(start_paused = true)]
async fn a_look_pages_back_to_the_send_and_no_further() {
    let now = chrono::Utc::now().timestamp();
    let (recent, old) = (format!("{now}.000100"), format!("{}.000100", now - 3600));
    let thread = composer_key("C1", Some(ROOT));
    for (key, cursor) in [("C1", None), (thread.as_str(), Some("older"))] {
        let recent = page(&recent, cursor);
        let no_cursor = HistoryPage {
            next_cursor: None,
            ..recent.clone()
        };
        let next = cursor.map_or(recent.messages[0].ts.as_str(), |c| c);
        // The pages, the calls that post, and why it fails. Every one was posted.
        let mut cases = vec![
            ("second page", vec![recent.clone()], 1, None),
            ("before the send", vec![page(&old, cursor)], 2, None),
            ("too many", vec![recent.clone(); 10], 1, Some(CHECK)),
        ];
        if cursor.is_some() {
            cases.push(("no cursor", vec![no_cursor.clone()], 1, Some(CHECK)));
        }
        for (name, pages, calls, why) in cases {
            let (_tmp, at) = scratch();
            let name = format!("{name} of {key}");
            let path = recording(&at);
            let f = fake(&[Answer::LostPosted, Answer::Posted]);
            let (completed, offline) = (f.completed.clone(), f.offline.clone());
            let (left, befores) = (f.pages.clone(), f.befores.clone());
            let cursors = f.reply_cursors.clone();
            let run = Run::start(f).await;
            offline.store(true, Ordering::SeqCst);
            run.record(ID, key, &path, "", false);
            let o = run.outcome(0).await;
            assert_eq!(failed(&o), UNCONFIRMED);
            befores.lock().unwrap().clear();
            cursors.lock().unwrap().clear();
            let more = pages.len();
            left.lock().unwrap().extend(pages);
            offline.store(false, Ordering::SeqCst);
            run.record(ID, key, &path, "", false);
            let o = run.outcome(o.seq).await;
            assert_eq!(o.result.as_ref().err().map(String::as_str), why, "{name}");
            assert_eq!(completed.lock().unwrap().len(), calls, "{name}");
            let asked = if cursor.is_some() { &cursors } else { &befores };
            let asked = asked.lock().unwrap().clone();
            let looks = more + usize::from(name.starts_with("second"));
            assert!(asked.len() >= looks, "{name}: {asked:?}");
            let mut expected = vec![Some(next.to_string()); looks];
            expected[0] = None;
            assert_eq!(asked[..looks], expected, "{name}");
        }
    }
}

/// No look reaches back to the lost send: the user is told to check, and the retry after that
/// posts.
#[tokio::test(start_paused = true)]
async fn a_look_that_cannot_reach_the_send_asks_to_check_once() {
    let (_tmp, at) = scratch();
    let path = recording(&at);
    let recent = format!("{}.000100", chrono::Utc::now().timestamp());
    let f = fake(&[Answer::Lost, Answer::Posted]);
    let (completed, offline) = (f.completed.clone(), f.offline.clone());
    let pages = f.pages.clone();
    let run = Run::start(f).await;
    offline.store(true, Ordering::SeqCst);
    run.record(ID, "C1", &path, "", false);
    let o = run.outcome(0).await;
    offline.store(false, Ordering::SeqCst);
    pages.lock().unwrap().extend(vec![page(&recent, None); 10]);
    run.record(ID, "C1", &path, "", false);
    let o = run.outcome(o.seq).await;
    assert_eq!(failed(&o), CHECK);
    assert_eq!(completed.lock().unwrap().len(), 1);
    pages.lock().unwrap().extend(vec![page(&recent, None); 10]);
    run.record(ID, "C1", &path, "", false);
    assert_eq!(run.outcome(o.seq).await.result, Ok(()));
    assert_eq!(completed.lock().unwrap().len(), 2);
}

/// Quitting deletes the private file a refused share left, never one a message may hold; a
/// Retry after that uploads it again.
#[tokio::test(flavor = "multi_thread")]
async fn a_flush_deletes_only_what_no_message_holds_and_retry_uploads_again() {
    let (_tmp, at) = scratch();
    for (name, code, gone) in [
        ("refused", "not_in_channel", vec!["F1"]),
        ("in doubt", "internal_error", vec![]),
    ] {
        let path = recording(&at);
        let key = composer_key("C1", Some(ROOT));
        let f = fake(&[Answer::Refused(code), Answer::Posted]);
        let (deleted, offline, slots) = (f.deleted.clone(), f.offline.clone(), f.slots.clone());
        let run = Run::start(f).await;
        offline.store(true, Ordering::SeqCst);
        run.record(ID, &key, &path, "", true);
        let o = run.outcome(0).await;
        assert!(o.result.is_err());
        tokio::task::block_in_place(|| run.core.flush_drafts());
        assert_eq!(*deleted.lock().unwrap(), gone, "{name}");
        offline.store(false, Ordering::SeqCst);
        run.record(ID, &key, &path, "", true);
        assert_eq!(run.outcome(o.seq).await.result, Ok(()), "{name}");
        assert_eq!(slots.lock().unwrap().len(), 1 + gone.len(), "{name}");
    }
}

/// A sidecar for [`ID`] beside its file, as the app leaves it after Stop.
fn kept(dir: &Path, started: bool) -> (PathBuf, RecordingStore) {
    kept_as(dir, RecordKind::Voice, "m4a", started)
}

fn kept_as(dir: &Path, kind: RecordKind, ext: &str, started: bool) -> (PathBuf, RecordingStore) {
    let store = RecordingStore::new(dir.into());
    let target = RecordTarget {
        team: "T1".into(),
        composer: "C1".into(),
    };
    let name = format!("{ID}.{ext}");
    store.create(&target, kind, &name).unwrap();
    let path = write(dir, &name, b"clip");
    store.finish(ID, 1.0, &[1]).unwrap();
    store.set_send_started(ID, started).unwrap();
    (path, store)
}

fn marked(store: &RecordingStore) -> bool {
    store.entry(ID).expect("the sidecar").send_started
}

/// Quitting now, the message may still arrive: the disk says so before the call leaves.
#[tokio::test]
async fn the_disk_says_a_send_started_before_the_call_that_posts() {
    let (_tmp, at) = scratch();
    let (path, store) = kept(&at, false);
    let gate = Arc::new(Semaphore::new(0));
    let f = Fake {
        complete_gate: Some(gate.clone()),
        ..Fake::default()
    };
    let completed = f.completed.clone();
    let run = Run::start(f).await;
    run.record(ID, "C1", &path, "hi", false);
    while completed.lock().unwrap().is_empty() {
        run.settle().await;
    }
    assert!(marked(&store));
    gate.add_permits(1);
    assert!(run.outcome(0).await.result.is_ok());
    // Still marked: the app deletes it, and may not get to that.
    assert!(marked(&store));
}

/// A first attempt that surely posted nothing leaves no mark. One an earlier run left stays:
/// this attempt says nothing of that send.
#[tokio::test(start_paused = true)]
async fn a_failure_clears_only_a_mark_the_attempt_made() {
    for (name, answer, stays) in [
        ("lost", Answer::Lost, true),
        ("lost-posted", Answer::LostPosted, true),
        ("unclear", Answer::Refused("internal_error"), true),
        ("refused", Answer::Refused("not_in_channel"), false),
        ("unreached", Answer::Unreached, false),
    ] {
        for before in [false, true] {
            let (_tmp, at) = scratch();
            let (path, store) = kept(&at, before);
            let f = fake(&[answer]);
            f.offline.store(true, Ordering::SeqCst);
            let run = Run::start(f).await;
            run.record(ID, "C1", &path, "hi", false);
            assert!(run.outcome(0).await.result.is_err());
            assert_eq!(marked(&store), stays || before, "{name} {before}");
        }
    }
}

/// An upload that fails posts nothing, nor does a send refused at once: neither clears the
/// mark of an earlier run.
#[tokio::test]
async fn a_failure_before_the_post_keeps_an_earlier_mark() {
    let (_tmp, at) = scratch();
    let (path, store) = kept(&at, true);
    let f = Fake {
        fail_once: Mutex::new(["Audio clip 2025-12-20 at 14.03.22.m4a".to_string()].into()),
        ..Fake::default()
    };
    let run = Run::start(f).await;
    run.record(ID, "C1", &path, "hi", false);
    let o = run.outcome(0).await;
    assert_eq!(failed(&o), "The upload did not go through.");
    assert!(marked(&store));
    run.record(ID, "C404", &path, "hi", false);
    assert!(run.outcome(o.seq).await.result.is_err());
    assert!(marked(&store));
}

/// A retry that looks, finds nothing and is refused clears the mark its own run made. The
/// look cannot answer for an earlier run's send, so that mark stays.
#[tokio::test(start_paused = true)]
async fn a_retry_that_finds_nothing_clears_only_this_runs_mark() {
    for before in [false, true] {
        let (_tmp, at) = scratch();
        let (path, store) = kept(&at, before);
        let f = fake(&[Answer::Lost, Answer::Refused("not_in_channel")]);
        let (offline, completed) = (f.offline.clone(), f.completed.clone());
        let run = Run::start(f).await;
        offline.store(true, Ordering::SeqCst);
        run.record(ID, "C1", &path, "hi", false);
        let o = run.outcome(0).await;
        assert!(marked(&store));
        offline.store(false, Ordering::SeqCst);
        run.record(ID, "C1", &path, "hi", false);
        let o = run.outcome(o.seq).await;
        assert_eq!(failed(&o), "You are not in this channel.");
        assert_eq!(completed.lock().unwrap().len(), 2);
        assert_eq!(marked(&store), before, "{before}");
    }
}

/// While an attempt's answer is open, a later one that fails early proves nothing.
#[tokio::test(start_paused = true)]
async fn a_later_refusal_keeps_the_mark_of_an_open_attempt() {
    let (_tmp, at) = scratch();
    let (path, store) = kept(&at, false);
    let f = fake(&[Answer::LostPosted]);
    f.offline.store(true, Ordering::SeqCst);
    let run = Run::start(f).await;
    run.record(ID, "C1", &path, "hi", false);
    let o = run.outcome(0).await;
    run.record(ID, "C404", &path, "hi", false);
    assert!(run.outcome(o.seq).await.result.is_err());
    assert!(marked(&store));
}

#[tokio::test(start_paused = true)]
async fn a_videos_send_is_marked_and_a_refusal_clears_it() {
    let (_tmp, dir) = scratch();
    let (path, store) = kept_as(&dir, RecordKind::Video, "mov", false);
    let run = Run::start(fake(&[Answer::Refused("not_in_channel"), Answer::Posted])).await;
    run.record(ID, "C1", &path, "", false);
    let o = run.outcome(0).await;
    assert!(o.result.is_err());
    assert!(!marked(&store));
    run.record(ID, "C1", &path, "", false);
    assert!(run.outcome(o.seq).await.result.is_ok());
    assert!(marked(&store));
}
