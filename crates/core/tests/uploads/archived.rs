//! An archived channel takes no files, recording or snippet, also when it is archived while
//! the bytes are on their way up. Nothing of them is lost.
use super::recording::{ID, failed, recording};
use super::*;

const GONE: &str = "This conversation is not available.";

fn refused(v: &ViewState) -> bool {
    v.toast.as_ref().is_some_and(|t| t.text == GONE)
}

fn live(mut f: Fake) -> (Fake, UnboundedSender<GatewayEvent>) {
    let (tx, rx) = unbounded_channel();
    f.realtime = Mutex::new(Some(rx));
    (f, tx)
}

async fn archive(run: &Run, tx: &UnboundedSender<GatewayEvent>, channel: &str) {
    let event = Event::ChannelArchived {
        channel: channel.into(),
        archived: true,
    };
    tx.send(GatewayEvent::Event(event)).unwrap();
    run.until(|v| v.is_archived(channel)).await;
}

#[tokio::test]
async fn files_stay_attached() {
    let (_tmp, at) = scratch();
    let a = write(&at, "a.txt", b"aaa");
    let (f, tx) = live(Fake::default());
    let (completed, shared) = (f.completed.clone(), f.shared.clone());
    let run = Run::start(f).await;
    run.attach("C1", vec![a]);
    run.until(|v| uploaded_all(&v.pending_files.get("C1").cloned(), 1))
        .await;
    archive(&run, &tx, "C1").await;
    let mut toast = 0;
    for (broadcast, text) in [(false, "with a file"), (true, "to the channel too")] {
        run.send_with(None, text, broadcast);
        let own = |v: &ViewState| {
            let back = v.composer_restores.last();
            refused(v)
                && v.toast.as_ref().is_some_and(|t| t.seq > toast)
                && back.is_some_and(|r| r.text == text)
        };
        run.until(own).await;
        toast = run.core.view().toast.as_ref().unwrap().seq;
        run.settle().await;
        assert!(completed.lock().unwrap().is_empty() && shared.lock().unwrap().is_empty());
        assert!(uploaded_all(&run.strip("C1"), 1));
    }
}

/// Slack's own answer, before its event arrives: as a refusal before sending.
#[tokio::test]
async fn files_refused_as_archived_stay_attached() {
    let (_tmp, at) = scratch();
    let a = write(&at, "a.txt", b"aaa");
    let f = Fake::default();
    f.answers
        .lock()
        .unwrap()
        .push_back(Answer::Refused("is_archived"));
    let run = Run::start(f).await;
    run.attach("C1", vec![a]);
    run.until(|v| uploaded_all(&v.pending_files.get("C1").cloned(), 1))
        .await;
    run.send(None, "with a file");
    run.until(refused).await;
    let v = run.core.view();
    assert_eq!(v.composer_restores.last().unwrap().text, "with a file");
    run.until(|v| v.is_archived("C1")).await;
    assert!(uploaded_all(&run.strip("C1"), 1));
}

#[tokio::test]
async fn an_archive_during_the_upload_stops_the_post() {
    let (_tmp, at) = scratch();
    let a = write(&at, "a.txt", b"aaa");
    let gate = Arc::new(Semaphore::new(0));
    let (f, tx) = live(Fake {
        gate: Some(gate.clone()),
        ..Fake::default()
    });
    let completed = f.completed.clone();
    let run = Run::start(f).await;
    run.attach("C1", vec![a]);
    run.send(None, "on its way");
    run.until(|v| v.pending_files.get("C1").is_some_and(|s| s.sending))
        .await;
    archive(&run, &tx, "C1").await;
    gate.add_permits(1);
    run.until(refused).await;
    run.settle().await;
    assert!(completed.lock().unwrap().is_empty());
    let v = run.core.view();
    assert_eq!(v.composer_restores.last().unwrap().text, "on its way");
    assert!(uploaded_all(&run.strip("C1"), 1));
}

#[tokio::test]
async fn a_recording_is_kept() {
    let (_tmp, at) = scratch();
    let path = recording(&at);
    let (f, tx) = live(Fake::default());
    let (slots, completed) = (f.slots.clone(), f.completed.clone());
    let run = Run::start(f).await;
    archive(&run, &tx, "C1").await;
    run.record(ID, "C1", &path, "listen", false);
    let o = run.outcome(0).await;
    assert_eq!(failed(&o), GONE);
    assert_eq!(o.text, Some(Doc::from_mrkdwn("listen")));
    assert!(slots.lock().unwrap().is_empty() && completed.lock().unwrap().is_empty());
    assert!(path.exists());
}

#[tokio::test]
async fn a_recording_archived_during_its_upload_is_not_posted() {
    let (_tmp, at) = scratch();
    let path = recording(&at);
    let gate = Arc::new(Semaphore::new(0));
    let (f, tx) = live(Fake {
        gate: Some(gate.clone()),
        ..Fake::default()
    });
    let (slots, completed) = (f.slots.clone(), f.completed.clone());
    let run = Run::start(f).await;
    run.record(ID, "C1", &path, "listen", false);
    run.until(|_| !slots.lock().unwrap().is_empty()).await;
    archive(&run, &tx, "C1").await;
    gate.add_permits(1);
    let o = run.outcome(0).await;
    assert_eq!(failed(&o), GONE);
    assert!(completed.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_snippet_is_not_posted() {
    let gate = Arc::new(Semaphore::new(0));
    let (f, tx) = live(Fake {
        gate: Some(gate.clone()),
        ..Fake::default()
    });
    let (slots, completed) = (f.slots.clone(), f.completed.clone());
    let run = Run::start(f).await;
    let send = || {
        run.core.send(Command::Snippet(SnippetCommand::Send {
            key: "C1".into(),
            draft: SnippetDraft {
                title: "t".into(),
                kind: &SNIPPET_TYPES[0],
                text: "x".into(),
            },
            from: 1,
        }))
    };
    let ended = |seq| {
        move |v: &ViewState| {
            let s = v.snippets.get("C1").filter(|s| s.seq > seq);
            s.is_some_and(|s| s.phase == SnippetPhase::Failed(GONE.into()))
        }
    };
    send();
    run.until(|_| !slots.lock().unwrap().is_empty()).await;
    archive(&run, &tx, "C1").await;
    gate.add_permits(1);
    run.until(ended(0)).await;
    let seq = run.core.view().snippets["C1"].seq;
    send();
    run.until(ended(seq)).await;
    assert_eq!(slots.lock().unwrap().len(), 1);
    assert!(completed.lock().unwrap().is_empty());
}

#[tokio::test]
async fn the_new_message_pane_keeps_what_it_holds() {
    let (_tmp, at) = scratch();
    let a = write(&at, "a.txt", b"aaa");
    let (f, tx) = live(Fake::default());
    let completed = f.completed.clone();
    let run = Run::start(f).await;
    run.attach(NEW_MESSAGE_KEY, vec![a]);
    run.until(|v| uploaded_all(&v.pending_files.get(NEW_MESSAGE_KEY).cloned(), 1))
        .await;
    // The conversation the pane is for, open and then archived.
    run.core.send(Command::OpenDm {
        users: vec!["U1".into(), "U2".into()],
    });
    run.until(|v| v.selected.as_deref() == Some("D9")).await;
    let listed = |v: &ViewState| {
        let mut rows = v.sections.iter().flat_map(|s| &s.rows);
        rows.any(|r| r.id == "D9")
    };
    run.until(listed).await;
    // A DM has no archived bar to wait for: its row going says the event was taken.
    let event = Event::ChannelArchived {
        channel: "D9".into(),
        archived: true,
    };
    tx.send(GatewayEvent::Event(event)).unwrap();
    run.until(|v| !listed(v)).await;
    run.core.send(Command::OpenDmAndSendDoc {
        users: vec!["U1".into(), "U2".into()],
        doc: Doc::from_mrkdwn("hello"),
    });
    run.until(refused).await;
    run.settle().await;
    let v = run.core.view();
    assert!(v.new_message.as_ref().is_some_and(|o| o.refused));
    assert!(uploaded_all(&run.strip(NEW_MESSAGE_KEY), 1));
    assert!(completed.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_failed_upload_is_not_retried() {
    let (_tmp, at) = scratch();
    let a = write(&at, "a.txt", b"aaa");
    let (f, tx) = live(Fake {
        fail_once: Mutex::new(HashSet::from(["a.txt".to_string()])),
        ..Fake::default()
    });
    let slots = f.slots.clone();
    let run = Run::start(f).await;
    run.attach("C1", vec![a]);
    let failed = |v: &ViewState| {
        let strip = v.pending_files.get("C1");
        strip.is_some_and(|s| s.files[0].failed.is_some())
    };
    run.until(failed).await;
    let local_id = run.strip("C1").unwrap().files[0].local_id;
    archive(&run, &tx, "C1").await;
    let asked = slots.lock().unwrap().len();
    let retry = || Command::RetryPending {
        key: "C1".into(),
        local_id,
    };
    run.core.send(retry());
    run.until(refused).await;
    assert!(failed(&run.core.view()));
    assert_eq!(slots.lock().unwrap().len(), asked);
    // Still retryable once the channel is back.
    let event = Event::ChannelArchived {
        channel: "C1".into(),
        archived: false,
    };
    tx.send(GatewayEvent::Event(event)).unwrap();
    run.until(|v| !v.is_archived("C1")).await;
    run.core.send(retry());
    run.until(|v| uploaded_all(&v.pending_files.get("C1").cloned(), 1))
        .await;
}
