//! A snippet is one file of one message, and is never posted twice.
use super::recording_retry::page;
use super::*;

fn draft(text: &str) -> SnippetDraft {
    SnippetDraft {
        title: "deploy".into(),
        kind: SNIPPET_TYPES.iter().find(|t| t.id == "python").unwrap(),
        text: text.into(),
    }
}

fn answers(answers: &[Answer]) -> Fake {
    Fake {
        answers: Mutex::new(answers.iter().copied().collect()),
        ..Fake::default()
    }
}

impl Run {
    fn snippet(&self, cmd: SnippetCommand) {
        self.core.send(Command::Snippet(cmd));
    }

    fn create(&self, key: &str, text: &str) {
        self.snippet(SnippetCommand::Send {
            key: key.into(),
            draft: draft(text),
            from: 1,
        });
    }

    async fn phase(&self, key: &str, is: impl Fn(&SnippetPhase) -> bool) -> SnippetSend {
        self.until(|v| v.snippets.get(key).is_some_and(|s| is(&s.phase)))
            .await;
        self.core.view().snippets[key].clone()
    }

    /// How the send after `seq` ended.
    async fn ended(&self, key: &str, seq: u64) -> SnippetSend {
        let over =
            |s: &SnippetSend| s.seq > seq && !matches!(s.phase, SnippetPhase::Sending { .. });
        self.until(|v| v.snippets.get(key).is_some_and(over)).await;
        self.core.view().snippets[key].clone()
    }
}

#[tokio::test]
async fn a_snippet_posts_as_one_file_and_leaves_the_box_alone() {
    let (_tmp, at) = scratch();
    let a = write(&at, "a.txt", b"aaa");
    let f = Fake::default();
    let (slots, types) = (f.slots.clone(), f.snippet_types.clone());
    let (uploaded, completed) = (f.uploaded.clone(), f.completed.clone());
    let run = Run::start(f).await;
    run.attach("C1", vec![a]);
    run.until(|v| uploaded_all(&v.pending_files.get("C1").cloned(), 1))
        .await;
    run.create("C1", " x = 1\n");
    let sent = run.ended("C1", 0).await;
    assert_eq!(sent.phase, SnippetPhase::Sent);
    assert_eq!(slots.lock().unwrap()[1], ("deploy.py".to_string(), 7));
    assert_eq!(*types.lock().unwrap(), [Some("python".to_string())]);
    assert_eq!(uploaded.lock().unwrap()[1].1, b" x = 1\n", "as typed");
    let file = ("F2".to_string(), "deploy.py".to_string());
    let call = (vec![file], Some("C1".into()), None, None);
    assert_eq!(*completed.lock().unwrap(), [call]);
    run.until(|v| {
        v.messages
            .iter()
            .any(|m| m.ts == POSTED && m.files.len() == 1)
    })
    .await;
    assert_eq!(run.strip("C1").unwrap().files.len(), 1, "the file stays");
    // A second click before the app saw the end posts nothing.
    run.create("C1", " x = 1\n");
    run.settle().await;
    assert_eq!(completed.lock().unwrap().len(), 1);
    run.snippet(SnippetCommand::Seen {
        key: "C1".into(),
        seq: sent.seq,
    });
    run.until(|v| v.snippets.is_empty()).await;
}

#[tokio::test]
async fn a_snippet_of_a_thread_goes_to_that_thread() {
    let f = Fake::default();
    let completed = f.completed.clone();
    let run = Run::start(f).await;
    let key = composer_key("C1", Some(ROOT));
    run.create(&key, "x");
    assert_eq!(run.ended(&key, 0).await.phase, SnippetPhase::Sent);
    let calls = completed.lock().unwrap().clone();
    assert_eq!(calls[0].1.as_deref(), Some("C1"));
    assert_eq!(calls[0].2.as_deref(), Some(ROOT));
}

#[tokio::test]
async fn an_unknown_type_is_asked_again_once_without_it() {
    let unknown = "unknown_snippet_type";
    for (refusals, sent) in [(1, true), (2, false)] {
        let f = Fake {
            refuse_snippets: Mutex::new(vec![unknown; refusals].into()),
            ..Fake::default()
        };
        let (types, slots) = (f.snippet_types.clone(), f.slots.clone());
        let run = Run::start(f).await;
        run.create("C1", "x");
        let end = run.ended("C1", 0).await;
        assert_eq!(*types.lock().unwrap(), [Some("python".into()), None]);
        assert_eq!(end.phase == SnippetPhase::Sent, sent);
        if sent {
            assert_eq!(slots.lock().unwrap()[0].0, "deploy.py");
        }
    }
}

#[tokio::test]
async fn a_failure_at_any_step_posts_nothing_and_can_be_tried_again() {
    let slot = Fake {
        refuse_snippets: Mutex::new(["snippet_too_large"].into()),
        ..Fake::default()
    };
    let upload = Fake {
        fail_once: Mutex::new(["deploy.py".to_string()].into()),
        ..Fake::default()
    };
    let refused = answers(&[Answer::Refused("file_not_found")]);
    let unreached = answers(&[Answer::Unreached]);
    for (f, why, uploads, calls) in [
        (slot, "The snippet is over 1 MB.", 1, 1),
        (upload, "The upload did not go through.", 2, 1),
        // The upload may be gone.
        (refused, "Slack returned an error (file_not_found).", 2, 2),
        (unreached, "The upload did not go through.", 1, 2),
    ] {
        let (slots, completed) = (f.slots.clone(), f.completed.clone());
        let run = Run::start(f).await;
        run.create("C1", "x");
        let end = run.ended("C1", 0).await;
        assert_eq!(end.phase, SnippetPhase::Failed(why.into()));
        run.create("C1", "x");
        assert_eq!(run.ended("C1", end.seq).await.phase, SnippetPhase::Sent);
        assert_eq!(slots.lock().unwrap().len(), uploads, "{why}");
        assert_eq!(completed.lock().unwrap().len(), calls, "{why}");
    }
}

/// The reply is lost and Slack cannot be asked: it was posted, or not.
#[tokio::test(start_paused = true)]
async fn an_unknown_outcome_is_never_posted_twice() {
    for (first, calls) in [(Answer::LostPosted, 1), (Answer::Lost, 2)] {
        let f = answers(&[first, Answer::Posted]);
        let (slots, completed) = (f.slots.clone(), f.completed.clone());
        let (posts, offline) = (f.posts.clone(), f.offline.clone());
        let run = Run::start(f).await;
        offline.store(true, Ordering::SeqCst);
        run.create("C1", "x");
        let end = run.ended("C1", 0).await;
        assert_eq!(end.phase, SnippetPhase::Unknown);
        assert_eq!(completed.lock().unwrap().len(), 1, "no retry by itself");
        // The dialog closed and came back: still no way to know, so no post on a guess.
        run.snippet(SnippetCommand::Seen {
            key: "C1".into(),
            seq: end.seq,
        });
        run.create("C1", "x");
        let end = run.ended("C1", end.seq).await;
        assert_eq!(end.phase, SnippetPhase::Unknown);
        assert_eq!(completed.lock().unwrap().len(), 1);
        offline.store(false, Ordering::SeqCst);
        run.create("C1", "x");
        assert_eq!(run.ended("C1", end.seq).await.phase, SnippetPhase::Sent);
        assert_eq!(completed.lock().unwrap().len(), calls);
        assert_eq!(posts.lock().unwrap().len(), 1, "one message");
        assert_eq!(slots.lock().unwrap().len(), 1, "the same file");
        run.until(|v| v.messages.iter().any(|m| m.ts == POSTED))
            .await;
    }
}

#[tokio::test(start_paused = true)]
async fn a_lost_reply_is_settled_by_the_message_itself() {
    for (answer, phase) in [
        (Answer::LostPosted, SnippetPhase::Sent),
        (Answer::Unnamed, SnippetPhase::Sent),
        (Answer::Nowhere, SnippetPhase::Unknown),
        (Answer::Refused("internal_error"), SnippetPhase::Unknown),
    ] {
        let f = answers(&[answer]);
        let completed = f.completed.clone();
        let run = Run::start(f).await;
        run.create("C1", "x");
        assert_eq!(run.ended("C1", 0).await.phase, phase);
        assert_eq!(completed.lock().unwrap().len(), 1);
    }
}

/// The second post of a file is refused: that may be because the first one went through.
#[tokio::test(start_paused = true)]
async fn a_refusal_after_a_lost_reply_stays_unknown() {
    let refused = Answer::Refused("file_not_found");
    let f = answers(&[Answer::Lost, refused, Answer::Posted]);
    let (slots, posts) = (f.slots.clone(), f.posts.clone());
    let run = Run::start(f).await;
    let mut seq = 0;
    for phase in [
        SnippetPhase::Unknown,
        SnippetPhase::Unknown,
        SnippetPhase::Sent,
    ] {
        run.create("C1", "x");
        let end = run.ended("C1", seq).await;
        assert_eq!(end.phase, phase);
        seq = end.seq;
    }
    assert_eq!(slots.lock().unwrap().len(), 2, "uploaded again after it");
    assert_eq!(posts.lock().unwrap().len(), 1);
}

/// The first version was posted after all: the changed one is neither lost nor posted unasked.
#[tokio::test(start_paused = true)]
async fn a_changed_snippet_waits_when_its_first_version_was_posted() {
    let f = answers(&[Answer::LostPosted, Answer::Posted]);
    let (completed, offline) = (f.completed.clone(), f.offline.clone());
    let run = Run::start(f).await;
    offline.store(true, Ordering::SeqCst);
    run.create("C1", "x");
    let end = run.ended("C1", 0).await;
    offline.store(false, Ordering::SeqCst);
    run.create("C1", "y");
    let end = run.ended("C1", end.seq).await;
    assert!(end.phase.error().unwrap().contains("earlier version"));
    assert_eq!(completed.lock().unwrap().len(), 1);
    run.create("C1", "y");
    assert_eq!(run.ended("C1", end.seq).await.phase, SnippetPhase::Sent);
    assert_eq!(completed.lock().unwrap().len(), 2);
}

/// A channel with more messages after the send than one look reads.
fn too_far(pages: &Mutex<VecDeque<HistoryPage>>) {
    let now = chrono::Utc::now().timestamp();
    *pages.lock().unwrap() = vec![page(&format!("{now}.000100"), None); 10].into();
}

/// The look cannot reach back to the lost send: that holds nobody up. The user was told to
/// check, so the same snippet goes out when asked for again, and another one at once.
#[tokio::test(start_paused = true)]
async fn a_look_that_cannot_reach_the_send_blocks_nothing() {
    for (text, files) in [("x", 1), ("y", 2)] {
        let f = answers(&[Answer::Lost, Answer::Posted]);
        let (slots, completed) = (f.slots.clone(), f.completed.clone());
        let (offline, pages) = (f.offline.clone(), f.pages.clone());
        let run = Run::start(f).await;
        offline.store(true, Ordering::SeqCst);
        run.create("C1", "x");
        let end = run.ended("C1", 0).await;
        assert_eq!(end.phase, SnippetPhase::Unknown);
        assert_eq!(completed.lock().unwrap().len(), 1, "never by itself");
        offline.store(false, Ordering::SeqCst);
        too_far(&pages);
        run.create("C1", text);
        let end = run.ended("C1", end.seq).await;
        assert_eq!(end.phase, SnippetPhase::Sent, "{text}");
        assert_eq!(completed.lock().unwrap().len(), 2, "{text}");
        assert_eq!(slots.lock().unwrap().len(), files, "{text}");
    }
}

/// Slack cannot be asked: another snippet is not the lost one, so it goes out.
#[tokio::test(start_paused = true)]
async fn another_snippet_does_not_wait_for_a_lost_one() {
    let f = answers(&[Answer::Lost, Answer::Posted]);
    let (completed, offline) = (f.completed.clone(), f.offline.clone());
    let run = Run::start(f).await;
    offline.store(true, Ordering::SeqCst);
    run.create("C1", "x");
    let end = run.ended("C1", 0).await;
    run.create("C1", "y");
    assert_eq!(run.ended("C1", end.seq).await.phase, SnippetPhase::Sent);
    assert_eq!(completed.lock().unwrap().len(), 2);
}

/// Slack refuses the file a second time and the look does not reach: the next one uploads
/// again instead of asking for ever.
#[tokio::test(start_paused = true)]
async fn a_refused_file_starts_over_when_no_look_reaches() {
    let refused = Answer::Refused("file_not_found");
    let f = answers(&[Answer::Lost, refused, Answer::Posted]);
    let (slots, offline, pages) = (f.slots.clone(), f.offline.clone(), f.pages.clone());
    let run = Run::start(f).await;
    offline.store(true, Ordering::SeqCst);
    run.create("C1", "x");
    let end = run.ended("C1", 0).await;
    offline.store(false, Ordering::SeqCst);
    too_far(&pages);
    run.create("C1", "x");
    let end = run.ended("C1", end.seq).await;
    assert_eq!(end.phase, SnippetPhase::Unknown, "it may be posted");
    too_far(&pages);
    run.create("C1", "x");
    assert_eq!(run.ended("C1", end.seq).await.phase, SnippetPhase::Sent);
    assert_eq!(slots.lock().unwrap().len(), 2);
}

/// A look that surely found nothing settles the lost send: later ones do not look for it.
#[tokio::test(start_paused = true)]
async fn a_look_that_finds_nothing_settles_the_lost_send() {
    let f = answers(&[Answer::Lost, Answer::Unreached, Answer::Posted]);
    let (befores, offline) = (f.befores.clone(), f.offline.clone());
    let run = Run::start(f).await;
    offline.store(true, Ordering::SeqCst);
    run.create("C1", "x");
    let end = run.ended("C1", 0).await;
    offline.store(false, Ordering::SeqCst);
    run.create("C1", "x");
    let end = run.ended("C1", end.seq).await;
    assert!(matches!(end.phase, SnippetPhase::Failed(_)));
    befores.lock().unwrap().clear();
    run.create("C1", "x");
    assert_eq!(run.ended("C1", end.seq).await.phase, SnippetPhase::Sent);
    assert!(befores.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_send_stops_only_before_the_last_call() {
    let (gate, last) = (Arc::new(Semaphore::new(0)), Arc::new(Semaphore::new(0)));
    let f = Fake {
        gate: Some(gate.clone()),
        complete_gate: Some(last.clone()),
        ..Fake::default()
    };
    let (slots, completed) = (f.slots.clone(), f.completed.clone());
    let dropped = f.dropped.clone();
    let run = Run::start(f).await;
    let cancel = || SnippetCommand::Cancel { key: "C1".into() };
    run.create("C1", "x");
    let sending = |can| move |p: &SnippetPhase| *p == SnippetPhase::Sending { can_cancel: can };
    run.phase("C1", sending(true)).await;
    while slots.lock().unwrap().is_empty() {
        tokio::task::yield_now().await;
    }
    run.snippet(cancel());
    run.until(|v| v.snippets.is_empty()).await;
    while !dropped.load(Ordering::SeqCst) {
        tokio::task::yield_now().await;
    }
    gate.add_permits(2);
    run.create("C1", "x");
    run.phase("C1", sending(false)).await;
    assert!(
        completed.lock().unwrap().len() <= 1,
        "the first never posts"
    );
    // Too late, and a second click changes nothing.
    run.snippet(cancel());
    run.create("C1", "x");
    last.add_permits(2);
    assert_eq!(run.ended("C1", 0).await.phase, SnippetPhase::Sent);
    assert_eq!(completed.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn nothing_is_asked_for_a_place_or_text_that_cannot_be() {
    let f = Fake::default();
    let types = f.snippet_types.clone();
    let run = Run::start(f).await;
    let big = "x".repeat(SNIPPET_MAX_BYTES + 1);
    for (key, text, why) in [
        ("C9", "x", "This conversation is not available."),
        (NEW_MESSAGE_KEY, "x", "This conversation is not available."),
        ("C1", " ", "The snippet is empty."),
        ("C1", &big, "The snippet is over 1 MB."),
    ] {
        let before = run.core.view().snippets.get(key).map_or(0, |s| s.seq);
        run.create(key, text);
        let end = run.ended(key, before).await;
        assert_eq!(end.phase, SnippetPhase::Failed(why.into()));
    }
    assert!(types.lock().unwrap().is_empty());
}

#[tokio::test]
async fn signing_out_ends_a_running_send() {
    for posting in [false, true] {
        let closed = Some(Arc::new(Semaphore::new(0)));
        let mut f = Fake::default();
        match posting {
            true => f.complete_gate = closed,
            false => f.gate = closed,
        }
        let run = Run::start(f).await;
        run.create("C1", "x");
        run.phase("C1", |p| {
            *p == SnippetPhase::Sending {
                can_cancel: !posting,
            }
        })
        .await;
        run.core.send(Command::SignOut);
        let phase = run.ended("C1", 0).await.phase;
        assert_eq!(phase == SnippetPhase::Unknown, posting, "{phase:?}");
    }
}
