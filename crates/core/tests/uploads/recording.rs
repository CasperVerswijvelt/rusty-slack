//! A recording is sent as a file of the message, and every send says how it ended.
use super::*;

pub(super) const ID: &str = "1766239402000-7-000001";
/// [`ID`] was made at 2025-12-20 14:03:22 UTC.
pub(super) const NAME: &str = "Audio clip 2025-12-20 at 14.03.22.m4a";

pub(super) fn recording(dir: &Path) -> PathBuf {
    write(dir, &format!("{ID}.m4a"), b"voice")
}

impl Run {
    pub(super) fn record(&self, id: &str, key: &str, path: &Path, text: &str, broadcast: bool) {
        self.core.send(Command::SendRecording {
            id: id.into(),
            key: key.into(),
            path: path.into(),
            doc: Doc::from_mrkdwn(text),
            broadcast,
        });
    }

    /// The next outcome after `seq`.
    pub(super) async fn outcome(&self, seq: u64) -> RecordingOutcome {
        let next = |v: &ViewState| v.recordings_sent.iter().find(|o| o.seq > seq).cloned();
        self.until(|v| next(v).is_some()).await;
        next(&self.core.view()).unwrap()
    }
}

pub(super) fn failed(o: &RecordingOutcome) -> &str {
    let why = o.result.as_ref().expect_err("it failed");
    assert!(!why.is_empty() && !why.contains(ID) && !why.contains('/'));
    why
}

#[tokio::test]
async fn a_recording_uploads_only_on_send() {
    let (_tmp, dir) = scratch();
    let (a, path) = (write(&dir, "a.txt", b"aaa"), recording(&dir));
    let f = Fake::default();
    let (slots, uploaded, completed) = (f.slots.clone(), f.uploaded.clone(), f.completed.clone());
    let run = Run::start(f).await;
    run.attach("C1", vec![a]);
    run.until(|v| uploaded_all(&v.pending_files.get("C1").cloned(), 1))
        .await;
    assert_eq!(slots.lock().unwrap().len(), 1, "only the attached file");
    run.record(ID, "C1", &path, "/listen <now>", false);
    let o = run.outcome(0).await;
    assert_eq!((o.id.as_str(), o.key.as_str()), (ID, "C1"));
    assert_eq!((&o.result, &o.text), (&Ok(()), &None));
    assert_eq!(slots.lock().unwrap()[1], (NAME.to_string(), 5));
    assert_eq!(uploaded.lock().unwrap()[1].1, b"voice");
    let calls = completed.lock().unwrap().clone();
    let files = [("F1", "a.txt"), ("F2", NAME)].map(|(i, n)| (i.to_string(), n.to_string()));
    assert_eq!(calls.len(), 1, "one message");
    assert_eq!(calls[0].0, files);
    assert_eq!(calls[0].3.as_deref(), Some("/listen &lt;now&gt;"));
    run.until(|v| {
        let posted = v.messages.iter().find(|m| m.ts == POSTED);
        posted.is_some_and(|m| m.files.len() == 2) && !v.pending_files.contains_key("C1")
    })
    .await;
    assert!(path.exists(), "the core only reads the file");
    run.core.recordings_seen(o.seq);
    run.core.send(Command::Refresh);
    run.until(|v| v.recordings_sent.is_empty()).await;
}

#[tokio::test]
async fn a_failed_upload_keeps_the_text_and_leaves_no_strip_item() {
    let (_tmp, dir) = scratch();
    let (a, path) = (write(&dir, "a.txt", b"aaa"), recording(&dir));
    let gate = Arc::new(Semaphore::new(1));
    let f = Fake {
        gate: Some(gate.clone()),
        fail_once: Mutex::new([NAME.to_string()].into()),
        ..Fake::default()
    };
    let completed = f.completed.clone();
    let run = Run::start(f).await;
    run.attach("C1", vec![a]);
    run.until(|v| uploaded_all(&v.pending_files.get("C1").cloned(), 1))
        .await;
    run.record(ID, "C1", &path, "listen", false);
    run.until(|v| v.pending_files.get("C1").is_some_and(|s| s.sending))
        .await;
    assert_eq!(
        run.strip("C1").unwrap().files.len(),
        1,
        "never in the strip"
    );
    gate.add_permits(1);
    let o = run.outcome(0).await;
    assert_eq!(failed(&o), "The upload did not go through.");
    assert_eq!(o.text, Some(Doc::from_mrkdwn("listen")));
    let v = run.core.view();
    assert!(v.toast.is_none() && v.composer_restores.is_empty());
    let s = &v.pending_files["C1"];
    assert!(s.files.len() == 1 && s.can_send_files, "a.txt stays");
    assert!(completed.lock().unwrap().is_empty());
    // Retry uploads it again.
    gate.add_permits(1);
    run.record(ID, "C1", &path, "listen", false);
    assert!(run.outcome(o.seq).await.result.is_ok());
    assert!(path.exists());
}

/// A refused send says why, gives the text back, uploads nothing and keeps the file.
#[tokio::test]
async fn every_refused_send_reports_failed() {
    let (_tmp, dir) = scratch();
    let path = recording(&dir);
    let empty = write(&dir, "empty.m4a", b"");
    let huge = write(&dir, "huge.m4a", b"");
    let file = std::fs::OpenOptions::new().write(true).open(&huge);
    file.unwrap().set_len(MAX_FILE_BYTES + 1).unwrap();
    let ten = (0..10)
        .map(|i| write(&dir, &format!("{i}.txt"), b"x"))
        .collect();
    let bad = write(&dir, "bad.txt", b"bad");
    let f = Fake {
        fail_always: ["bad.txt".to_string()].into(),
        ..Fake::default()
    };
    let slots = f.slots.clone();
    let run = Run::start(f).await;
    let (full, broken) = (composer_key("C1", Some(ROOT)), composer_key("C1", Some(TS)));
    run.attach(&full, ten);
    run.attach(&broken, vec![bad]);
    run.until(|v| {
        uploaded_all(&v.pending_files.get(&full).cloned(), 10)
            && v.pending_files
                .get(&broken)
                .is_some_and(|s| s.files[0].failed.is_some())
    })
    .await;
    let before = slots.lock().unwrap().len();
    let mut seq = 0;
    for (key, file, why) in [
        ("C404", path.clone(), "This conversation is not available."),
        (
            NEW_MESSAGE_KEY,
            path.clone(),
            "This conversation is not available.",
        ),
        (
            "C1",
            dir.join("gone.m4a"),
            "Couldn't read the recording's file.",
        ),
        ("C1", dir.clone(), "Couldn't read the recording's file."),
        ("C1", empty, "The recording is empty."),
        ("C1", huge, "The recording is over 1 GB."),
        (
            &full,
            path.clone(),
            "You can attach up to 10 files to a message",
        ),
        (
            &broken,
            path.clone(),
            "Couldn't upload another file here. Try that one again or remove it.",
        ),
    ] {
        run.record(ID, key, &file, "keep me", false);
        let o = run.outcome(seq).await;
        assert_eq!(failed(&o), why);
        assert_eq!((o.id.as_str(), o.key.as_str()), (ID, key));
        assert_eq!(o.text, Some(Doc::from_mrkdwn("keep me")), "{why}");
        assert_eq!(
            run.core.view().recordings_sent.len(),
            1,
            "one per recording"
        );
        seq = o.seq;
    }
    assert_eq!(slots.lock().unwrap().len(), before, "nothing uploads");
    assert_eq!(run.strip(&full).unwrap().files.len(), 10);
    assert!(path.exists());
}

#[tokio::test]
async fn a_recording_next_to_gifs_is_refused_and_kept() {
    let (_tmp, at) = scratch();
    let path = recording(&at);
    let f = Fake::default();
    let slots = f.slots.clone();
    let run = Run::start(f).await;
    run.core.send(Command::Gif(GifCommand::Attach {
        key: "C1".into(),
        tile: GifTile {
            gif: Gif {
                url: "https://media0.giphy.example/1/200w.webp".into(),
                alt: "gif".into(),
                width: 200,
                height: 150,
                bytes: 1000,
            },
            picture: MediaKey("demo:gif-1".into()),
        },
    }));
    run.record(ID, "C1", &path, "both", false);
    let o = run.outcome(0).await;
    assert_eq!(failed(&o), "Send GIFs and files in separate messages");
    assert_eq!(o.text, Some(Doc::from_mrkdwn("both")));
    assert_eq!(run.strip("C1").unwrap().gifs.len(), 1);
    assert!(path.exists() && slots.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_second_send_while_one_runs_keeps_the_recording() {
    let (_tmp, dir) = scratch();
    let (path, other) = (recording(&dir), write(&dir, "other.m4a", b"other"));
    let gate = Arc::new(Semaphore::new(0));
    let f = Fake {
        complete_gate: Some(gate.clone()),
        ..Fake::default()
    };
    let completed = f.completed.clone();
    let run = Run::start(f).await;
    run.record(ID, "C1", &path, "first", false);
    run.record("other", "C1", &other, "second", false);
    let o = run.outcome(0).await;
    assert_eq!(o.id, "other");
    assert_eq!(
        failed(&o),
        "Another message is still being sent here. Try again in a moment."
    );
    assert_eq!(o.text, Some(Doc::from_mrkdwn("second")));
    // The same one again: its text goes back, the running send alone answers.
    run.record(ID, "C1", &path, "again", false);
    run.until(|v| {
        let last = v.composer_restores.last();
        last.is_some_and(|r| r.doc == Some(Doc::from_mrkdwn("again")))
    })
    .await;
    while completed.lock().unwrap().is_empty() {
        run.settle().await;
    }
    // Neither a discard nor a closed composer drops a send being posted.
    run.core.send(Command::DiscardRecording { id: ID.into() });
    run.core.send(Command::DiscardPending { key: "C1".into() });
    run.settle().await;
    gate.add_permits(1);
    let sent = run.outcome(o.seq).await;
    assert_eq!((sent.id.as_str(), &sent.result), (ID, &Ok(())));
    // Sent, though the app has not looked yet: it is not posted again.
    run.record(ID, "C1", &path, "late", false);
    run.until(|v| v.composer_restores.len() == 2).await;
    assert_eq!(completed.lock().unwrap().len(), 1);
    assert_eq!(run.core.view().recordings_sent.len(), 2, "none is missed");
}

#[tokio::test]
async fn a_send_that_is_dropped_reports_failed() {
    let (_tmp, dir) = scratch();
    let (a, path) = (write(&dir, "a.txt", b"aaa"), recording(&dir));
    let gate = Arc::new(Semaphore::new(0));
    let f = Fake {
        gate: Some(gate.clone()),
        fail_always: ["a.txt".to_string()].into(),
        ..Fake::default()
    };
    let run = Run::start(f).await;
    // Another file of the message fails while the recording waits.
    run.attach("C1", vec![a]);
    run.record(ID, "C1", &path, "one", false);
    gate.add_permits(2);
    let o = run.outcome(0).await;
    assert!(failed(&o).starts_with("Couldn't upload another file here"));
    // The composer closes.
    let thread = composer_key("C1", Some(ROOT));
    run.record("two", &thread, &path, "two", false);
    run.core.send(Command::DiscardPending {
        key: thread.clone(),
    });
    let o = run.outcome(o.seq).await;
    assert_eq!(
        (failed(&o), o.id.as_str()),
        ("The message was discarded.", "two")
    );
    // Sign-out: the running send, one still queued, and one after the core ended.
    run.record("three", &thread, &path, "three", false);
    run.core.send(Command::SignOut);
    run.record("four", "C1", &path, "four", false);
    run.until(|v| v.recordings_sent.len() == 4).await;
    run.record("five", "C1", &path, "five", false);
    run.until(|v| v.recordings_sent.len() == 5).await;
    let v = run.core.view();
    for (o, id) in v.recordings_sent[2..].iter().zip(["three", "four", "five"]) {
        assert_eq!(o.id, id);
        assert_eq!(failed(o), "You are not signed in to this workspace.");
        assert_eq!(o.text, Some(Doc::from_mrkdwn(id)));
    }
    assert!(path.exists());
}

/// Removes the clips the demo played, also when the test fails.
struct DemoMedia;

impl Drop for DemoMedia {
    fn drop(&mut self) {
        remove_demo_media();
    }
}

/// The demo posts it as an audio file that plays.
#[tokio::test]
async fn the_demo_posts_a_recording_as_audio() {
    let _clips = DemoMedia;
    let (_tmp, at) = scratch();
    let path = recording(&at);
    let n = Arc::new(Notify::new());
    let notify = n.clone();
    let core =
        Core::start_demo_in_runtime(false, DemoWorkspace::Second, chrono_tz::UTC, move || {
            notify.notify_one()
        });
    let run = Run::of(core, n);
    run.until(|v| v.status == Status::Ready && v.selected.is_some())
        .await;
    let channel = run.core.view().selected.clone().unwrap();
    run.record(ID, &channel, &path, "", false);
    assert!(run.outcome(0).await.result.is_ok());
    let posted = |v: &ViewState| v.messages.last().filter(|m| m.files.len() == 1).cloned();
    run.until(|v| posted(v).is_some()).await;
    let msg = posted(&run.core.view()).unwrap();
    let clip = msg.files[0].clip.as_ref().expect("a clip");
    assert_eq!(clip.kind, slack_core::clip::ClipKind::Audio);
    run.core.send(Command::LoadClip(ClipKey {
        channel,
        ts: msg.ts.clone(),
        file_id: msg.files[0].id.clone(),
    }));
    run.until(|v| {
        let load = v.clip_load.as_ref();
        load.is_some_and(|l| matches!(l.state, ClipLoadState::Ready(_)))
    })
    .await;
}
