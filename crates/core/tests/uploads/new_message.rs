//! Files of the New message pane: attached under [`NEW_MESSAGE_KEY`], moved to the opened
//! conversation by its first Send.

use super::*;

const NEW: &str = NEW_MESSAGE_KEY;

fn send_new(run: &Run, users: &[&str], text: &str) {
    run.core.send(Command::OpenDmAndSendDoc {
        users: users.iter().map(|u| u.to_string()).collect(),
        doc: Doc::from_mrkdwn(text),
    });
}

async fn attached(run: &Run, key: &str, names: &[&str]) -> tempfile::TempDir {
    let (tmp, dir) = scratch();
    let paths = names.iter().map(|n| write(&dir, n, b"abc")).collect();
    run.attach(key, paths);
    run.until(|v| uploaded_all(&v.pending_files.get(key).cloned(), names.len()))
        .await;
    tmp
}

fn outcome(v: &ViewState) -> Option<Option<String>> {
    v.new_message.as_ref().map(|o| o.opened.clone())
}

#[tokio::test]
async fn files_without_and_with_text_go_to_the_opened_conversation() {
    for (text, comment) in [("", None), ("hello", Some("hello".to_string()))] {
        let f = Fake::default();
        let completed = f.completed.clone();
        let run = Run::start(f).await;
        let _files1 = attached(&run, NEW, &["a.txt"]).await;
        send_new(&run, &["U1", "U2"], text);
        run.until(|v| v.selected.as_deref() == Some("D9") && v.pending_files.is_empty())
            .await;
        assert_eq!(outcome(&run.core.view()), Some(Some("D9".into())));
        let calls = completed.lock().unwrap().clone();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].1.as_deref(), Some("D9"));
        assert_eq!(calls[0].3, comment);
    }
}

/// The app closes the pane on the view that says where it went. An earlier one with the old
/// conversation still selected would let a page opened in between be dropped by the next.
fn ends_with_its_conversation(run: &Run, case: &str) {
    let ends = run.ends.lock().unwrap();
    let ends: Vec<_> = ends.iter().filter(|(to, _)| to.is_some()).collect();
    assert!(!ends.is_empty(), "{case}");
    for (to, selected) in ends {
        assert_eq!(selected, to, "{case}");
    }
}

#[tokio::test]
async fn the_view_that_ends_the_pane_has_its_conversation_selected() {
    for case in ["text", "group", "files", "handed", "open", "msg"] {
        let run = Run::start(Fake::default()).await;
        let _there = match case {
            "handed" => Some(attached(&run, "D9", &["old.txt"]).await),
            _ => None,
        };
        let _here = match case {
            "files" | "handed" => Some(attached(&run, NEW, &["new.txt"]).await),
            _ => None,
        };
        if case == "open" {
            run.core.send(Command::OpenDm {
                users: vec!["U1".into()],
            });
            run.until(|v| v.selected.as_deref() == Some("D9")).await;
        }
        match case {
            "group" => send_new(&run, &["U1", "U2"], "hello"),
            "msg" => run.core.send(Command::RunPaneSlash(msg_u1())),
            _ => send_new(&run, &["U1"], "hello"),
        }
        run.until(|v| v.selected.as_deref() == Some("D9")).await;
        run.settle().await;
        ends_with_its_conversation(&run, case);
    }
}

/// `/msg @U1 hi`.
fn msg_u1() -> Doc {
    let word = |t: &str| Inline::Text {
        text: t.into(),
        style: Default::default(),
    };
    let to = Inline::User("U1".into(), Default::default());
    Doc {
        blocks: vec![DocBlock::Paragraph(vec![word("/msg "), to, word(" hi")])],
    }
}

#[tokio::test]
async fn an_upload_still_running_finishes_in_the_opened_conversation() {
    let (_tmp, at) = scratch();
    let gate = Arc::new(Semaphore::new(0));
    let f = Fake {
        gate: Some(gate.clone()),
        ..Fake::default()
    };
    let completed = f.completed.clone();
    let run = Run::start(f).await;
    let a = write(&at, "a.txt", b"abc");
    run.attach(NEW, vec![a]);
    send_new(&run, &["U1"], "");
    run.until(|v| v.selected.as_deref() == Some("D9")).await;
    let s = run.strip("D9").unwrap();
    assert!(s.sending && s.files.len() == 1);
    assert!(run.strip(NEW).is_none());
    assert!(completed.lock().unwrap().is_empty());
    gate.add_permits(1);
    run.until(|v| v.pending_files.is_empty()).await;
    assert_eq!(completed.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn failed_open_keeps_the_files_in_the_pane() {
    let open = Arc::new(Semaphore::new(0));
    let f = Fake {
        fail_open: AtomicUsize::new(1),
        open_gate: Some(open.clone()),
        ..Fake::default()
    };
    let completed = f.completed.clone();
    let run = Run::start(f).await;
    let _files2 = attached(&run, NEW, &["a.txt"]).await;
    send_new(&run, &["U1"], "hello");
    run.until(|v| v.pending_files.get(NEW).is_some_and(|s| s.sending))
        .await;
    // Closing the pane while it opens does not drop what was sent.
    run.core.send(Command::DiscardPending { key: NEW.into() });
    open.add_permits(1);
    run.until(|v| outcome(v) == Some(None)).await;
    let s = run.strip(NEW).unwrap();
    assert!(!s.sending && s.can_send_files && s.files.len() == 1);
    assert!(run.core.view().composer_restores.is_empty());
    assert!(completed.lock().unwrap().is_empty());
    // Send again works.
    open.add_permits(1);
    send_new(&run, &["U1"], "hello");
    run.until(|v| v.pending_files.is_empty()).await;
    assert_eq!(completed.lock().unwrap()[0].3.as_deref(), Some("hello"));
}

#[tokio::test]
async fn failed_upload_leaves_files_and_text_in_the_opened_composer() {
    let (_tmp, at) = scratch();
    let open = Arc::new(Semaphore::new(0));
    let gate = Arc::new(Semaphore::new(0));
    let f = Fake {
        gate: Some(gate.clone()),
        open_gate: Some(open.clone()),
        fail_always: ["bad.txt".to_string()].into(),
        ..Fake::default()
    };
    let completed = f.completed.clone();
    let run = Run::start(f).await;
    let bad = write(&at, "bad.txt", b"abc");
    run.attach(NEW, vec![bad]);
    send_new(&run, &["U1"], "keep me");
    run.until(|v| v.pending_files.get(NEW).is_some_and(|s| s.sending))
        .await;
    open.add_permits(1);
    run.until(|v| v.selected.as_deref() == Some("D9")).await;
    gate.add_permits(1);
    run.until(|v| !v.composer_restores.is_empty()).await;
    let v = run.core.view();
    let r = v.composer_restores.last().unwrap();
    assert_eq!(r.key, "D9");
    assert_eq!(r.doc, Some(Doc::from_mrkdwn("keep me")));
    assert!(v.pending_files["D9"].files[0].failed.is_some());
    assert!(completed.lock().unwrap().is_empty());
}

#[tokio::test]
async fn waiting_files_there_get_the_new_ones_without_sending() {
    let f = Fake::default();
    let completed = f.completed.clone();
    let run = Run::start(f).await;
    let _files3 = attached(&run, "D9", &["old.txt"]).await;
    let _files4 = attached(&run, NEW, &["new.txt"]).await;
    send_new(&run, &["U1"], "hello");
    run.until(|v| v.selected.as_deref() == Some("D9")).await;
    run.settle().await;
    let v = run.core.view();
    assert_eq!(outcome(&v), Some(Some("D9".into())));
    let s = run.strip("D9").unwrap();
    let names: Vec<&str> = s.files.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["old.txt", "new.txt"]);
    assert!(!s.sending && s.can_send_files);
    assert!(run.strip(NEW).is_none());
    let r = v.composer_restores.last().unwrap();
    assert_eq!(
        (r.key.as_str(), &r.doc),
        ("D9", &Some(Doc::from_mrkdwn("hello")))
    );
    assert_eq!(
        v.toast.as_ref().map(|t| t.text.as_str()),
        Some("Check the files waiting here, then send.")
    );
    assert!(completed.lock().unwrap().is_empty());
}

#[tokio::test]
async fn over_the_file_limit_there_keeps_it_all_in_the_pane() {
    let f = Fake::default();
    let completed = f.completed.clone();
    let run = Run::start(f).await;
    let names: Vec<String> = (0..MAX_FILES).map(|i| format!("{i}.txt")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let _files5 = attached(&run, "D9", &names).await;
    let _files6 = attached(&run, NEW, &["new.txt"]).await;
    send_new(&run, &["U1"], "hello");
    run.until(|v| outcome(v) == Some(None)).await;
    assert_eq!(run.strip(NEW).unwrap().files[0].name, "new.txt");
    assert_eq!(run.strip("D9").unwrap().files.len(), MAX_FILES);
    let v = run.core.view();
    assert!(v.composer_restores.is_empty());
    assert_eq!(
        v.toast.as_ref().map(|t| t.text.as_str()),
        Some("You can attach up to 10 files to a message")
    );
    assert!(completed.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_gif_waiting_there_keeps_it_all_in_the_pane() {
    let f = Fake::default();
    let completed = f.completed.clone();
    let run = Run::start(f).await;
    run.core.send(Command::Gif(GifCommand::Attach {
        key: "D9".into(),
        tile: GifTile {
            gif: Gif {
                url: "https://media0.giphy.example/1/200w.webp".into(),
                alt: "a cat".into(),
                width: 200,
                height: 150,
                bytes: 1000,
            },
            picture: MediaKey("demo:gif-1".into()),
        },
    }));
    let _files7 = attached(&run, NEW, &["new.txt"]).await;
    send_new(&run, &["U1"], "hello");
    run.until(|v| outcome(v) == Some(None)).await;
    assert_eq!(run.strip(NEW).unwrap().files[0].name, "new.txt");
    let there = run.strip("D9").unwrap();
    assert_eq!((there.gifs.len(), there.files.len()), (1, 0));
    let toast = run.core.view().toast.clone().unwrap().text;
    assert!(toast.contains("GIF waiting"), "{toast}");
    assert!(completed.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_send_running_there_takes_nothing_more() {
    let (_tmp, dir) = scratch();
    let gate = Arc::new(Semaphore::new(0));
    let f = Fake {
        gate: Some(gate.clone()),
        ..Fake::default()
    };
    let completed = f.completed.clone();
    let run = Run::start(f).await;
    run.attach(NEW, vec![write(&dir, "first.txt", b"abc")]);
    send_new(&run, &["U1"], "");
    run.until(|v| v.selected.as_deref() == Some("D9")).await;
    run.attach(NEW, vec![write(&dir, "late.txt", b"abc")]);
    run.until(|v| v.pending_files.contains_key(NEW)).await;
    send_new(&run, &["U1"], "too soon");
    run.until(|v| v.new_message.as_ref().is_some_and(|o| o.seq == 2))
        .await;
    assert_eq!(outcome(&run.core.view()), Some(None));
    assert_eq!(run.strip(NEW).unwrap().files[0].name, "late.txt");
    gate.add_permits(10);
    run.until(|v| !v.pending_files.contains_key("D9")).await;
    let calls = completed.lock().unwrap().clone();
    assert_eq!((calls.len(), calls[0].0.len()), (1, 1));
}

#[tokio::test]
async fn a_text_only_new_message_keeps_that_conversations_draft() {
    let run = Run::start(Fake::default()).await;
    run.core.send(Command::SaveDraft {
        key: "D9".into(),
        text: "half written".into(),
    });
    run.until(|v| v.drafts.contains_key("D9")).await;
    send_new(&run, &["U1"], "hello");
    run.until(|v| {
        v.messages
            .iter()
            .any(|m| m.is_own && m.send_state == SendState::Sent)
    })
    .await;
    run.settle().await;
    assert_eq!(
        run.core.view().drafts.get("D9").map(String::as_str),
        Some("half written")
    );
}

#[tokio::test]
async fn removing_an_uploading_file_keeps_that_conversations_draft() {
    let (_tmp, at) = scratch();
    let f = Fake {
        gate: Some(Arc::new(Semaphore::new(0))),
        ..Fake::default()
    };
    let run = Run::start(f).await;
    run.core.send(Command::SaveDraft {
        key: "D9".into(),
        text: "half written".into(),
    });
    run.until(|v| v.drafts.contains_key("D9")).await;
    run.attach(NEW, vec![write(&at, "a.txt", b"abc")]);
    send_new(&run, &["U1"], "hello");
    run.until(|v| v.selected.as_deref() == Some("D9")).await;
    let id = run.strip("D9").unwrap().files[0].local_id;
    run.core.send(Command::RemovePending {
        key: "D9".into(),
        local_id: id,
    });
    run.until(|v| {
        v.messages
            .iter()
            .any(|m| m.is_own && m.send_state == SendState::Sent)
    })
    .await;
    run.settle().await;
    assert_eq!(
        run.core.view().drafts.get("D9").map(String::as_str),
        Some("half written")
    );
}

#[tokio::test]
async fn removing_an_uploading_file_keeps_a_draft_typed_after_send() {
    let (_tmp, at) = scratch();
    let f = Fake {
        gate: Some(Arc::new(Semaphore::new(0))),
        ..Fake::default()
    };
    let run = Run::start(f).await;
    run.attach("C1", vec![write(&at, "a.txt", b"abc")]);
    run.until(|v| v.pending_files.contains_key("C1")).await;
    run.send(None, "hello");
    run.until(|v| v.pending_files.get("C1").is_some_and(|s| s.sending))
        .await;
    run.core.send(Command::SaveDraft {
        key: "C1".into(),
        text: "typed after".into(),
    });
    run.until(|v| v.drafts.contains_key("C1")).await;
    let id = run.strip("C1").unwrap().files[0].local_id;
    run.core.send(Command::RemovePending {
        key: "C1".into(),
        local_id: id,
    });
    run.until(|v| {
        v.messages
            .iter()
            .any(|m| m.is_own && m.send_state == SendState::Sent)
    })
    .await;
    run.settle().await;
    assert_eq!(
        run.core.view().drafts.get("C1").map(String::as_str),
        Some("typed after")
    );
}

#[tokio::test]
async fn discard_drops_the_files_and_cancels_uploads() {
    let (_tmp, at) = scratch();
    let f = Fake {
        gate: Some(Arc::new(Semaphore::new(0))),
        ..Fake::default()
    };
    let dropped = f.dropped.clone();
    let run = Run::start(f).await;
    let a = write(&at, "a.txt", b"abc");
    run.attach(NEW, vec![a]);
    run.until(|v| {
        v.pending_files
            .get(NEW)
            .is_some_and(|s| s.files[0].progress.is_some_and(|p| p > 0.0))
    })
    .await;
    run.core.send(Command::DiscardPending { key: NEW.into() });
    run.until(|v| v.pending_files.is_empty()).await;
    run.settle().await;
    assert!(dropped.load(Ordering::SeqCst));
}

#[test]
fn can_send_needs_someone_and_something() {
    let strip = |files: usize, ok: bool| PendingStrip {
        gifs: Vec::new(),
        files: (0..files)
            .map(|i| PendingFileRow {
                local_id: i as u64,
                name: "a".into(),
                title: "a".into(),
                alt: None,
                size_label: "3 B".into(),
                kind_label: "File".into(),
                class: FileClass::Other,
                preview: None,
                progress: None,
                failed: None,
                completing: false,
                can_edit: true,
                can_describe: false,
                can_move: false,
            })
            .collect(),
        sending: false,
        can_send_files: ok,
    };
    assert!(new_message_can_send(true, true, None));
    assert!(!new_message_can_send(true, false, None));
    assert!(!new_message_can_send(false, true, None));
    assert!(new_message_can_send(true, false, Some(&strip(1, true))));
    assert!(!new_message_can_send(false, false, Some(&strip(1, true))));
    // A failed or busy file blocks Send, text or not.
    assert!(!new_message_can_send(true, true, Some(&strip(1, false))));
}

struct File(tempfile::TempDir);

impl File {
    fn new() -> File {
        File(tempfile::tempdir().unwrap())
    }

    fn open(&self) -> Store {
        Store::open(&self.0.path().join("cache.sqlite")).unwrap()
    }

    async fn run(&self, f: Fake) -> Run {
        Run::start_on(with_workspace(self.open()), f, MediaOptions::default()).await
    }

    fn draft(&self, key: &str) -> Option<String> {
        let mut drafts = self.open().drafts_timed().unwrap().into_iter();
        drafts.find(|d| d.0 == key).map(|d| d.1)
    }
}

fn kept(run: &Run) -> Option<(Vec<String>, Doc)> {
    let v = run.core.view();
    let k = v.new_message_kept.as_ref()?;
    let people = k.people.iter().map(|p| p.id.clone()).collect();
    Some((people, k.doc.clone()))
}

fn opening() -> Fake {
    Fake {
        open_gate: Some(Arc::new(Semaphore::new(0))),
        ..Fake::default()
    }
}

#[tokio::test(start_paused = true)]
async fn a_quit_while_the_conversation_opens_keeps_people_and_text() {
    let file = File::new();
    file.open().save_draft("D9", "their own draft", 1).unwrap();
    let run = file.run(opening()).await;
    send_new(&run, &["U1", "U2"], "hello");
    run.settle().await;
    run.core.flush_drafts();
    drop(run);

    let f = Fake::default();
    let (completed, posts) = (f.completed.clone(), f.posts.clone());
    let run = file.run(f).await;
    let want = (
        vec!["U1".to_string(), "U2".into()],
        Doc::from_mrkdwn("hello"),
    );
    assert_eq!(kept(&run), Some(want));
    assert_eq!(file.draft("D9").as_deref(), Some("their own draft"));
    assert!(completed.lock().unwrap().is_empty() && posts.lock().unwrap().is_empty());
    // Closing the pane gives it up.
    run.core.send(Command::DiscardPending { key: NEW.into() });
    run.settle().await;
    assert_eq!(kept(&run), None);
    drop(run);
    assert_eq!(kept(&file.run(Fake::default()).await), None);
}

#[tokio::test(start_paused = true)]
async fn a_new_message_queued_for_a_busy_core_at_quit_is_kept() {
    let file = File::new();
    let run = file.run(opening()).await;
    send_new(&run, &["U1"], "hello");
    run.core.flush_drafts_within(Duration::ZERO);
    drop(run);
    let run = file.run(Fake::default()).await;
    assert_eq!(kept(&run).unwrap().1, Doc::from_mrkdwn("hello"));
}

#[tokio::test(start_paused = true)]
async fn the_kept_new_message_goes_once_opened_or_back_in_the_pane() {
    for (name, fail) in [("opened", 0), ("failed", 1)] {
        let file = File::new();
        let f = Fake {
            fail_open: AtomicUsize::new(fail),
            ..Fake::default()
        };
        let run = file.run(f).await;
        send_new(&run, &["U1"], "hello");
        run.until(|v| v.new_message.is_some()).await;
        run.settle().await;
        run.core.flush_drafts();
        drop(run);
        assert_eq!(kept(&file.run(Fake::default()).await), None, "{name}");
    }
}

/// The text joins the files waiting there: it is in that draft before the kept copy goes.
#[tokio::test(start_paused = true)]
async fn a_text_handed_to_waiting_files_is_in_their_draft() {
    let file = File::new();
    file.open().save_draft("D9", "their own draft", 1).unwrap();
    let run = file.run(Fake::default()).await;
    let _there = attached(&run, "D9", &["old.txt"]).await;
    let _here = attached(&run, NEW, &["new.txt"]).await;
    send_new(&run, &["U1"], "hello");
    run.until(|v| v.new_message.is_some()).await;
    run.settle().await;
    let both = Doc::from_draft("their own draft\n\nhello").to_draft();
    assert_eq!(file.draft("D9"), Some(both));
}

fn keep_edit(run: &Run, users: &[&str], text: &str) {
    run.core.send(Command::KeepNewMessage {
        users: users.iter().map(|u| u.to_string()).collect(),
        doc: Doc::from_mrkdwn(text),
    });
}

/// A New message kept from a quit, then changed in its pane.
#[tokio::test(start_paused = true)]
async fn a_restored_panes_text_and_people_stay_kept() {
    let file = File::new();
    let run = file.run(opening()).await;
    send_new(&run, &["U1"], "hello");
    run.settle().await;
    run.core.flush_drafts();
    drop(run);

    let run = file.run(Fake::default()).await;
    keep_edit(&run, &["U1", "U2"], "hello again");
    tokio::time::sleep(Duration::from_secs(1)).await;
    drop(run);
    let want = |text: &str| {
        let people = vec!["U1".to_string(), "U2".into()];
        Some((people, Doc::from_mrkdwn(text)))
    };
    let run = file.run(Fake::default()).await;
    assert_eq!(kept(&run), want("hello again"));
    // A quit inside the delay.
    keep_edit(&run, &["U1", "U2"], "and more");
    run.core.flush_drafts_within(Duration::ZERO);
    drop(run);
    let run = file.run(Fake::default()).await;
    assert_eq!(kept(&run), want("and more"));
    // Emptied: nothing is kept.
    keep_edit(&run, &[], "");
    run.settle().await;
    drop(run);
    assert_eq!(kept(&file.run(Fake::default()).await), None);
}

/// The kept copy goes in the same write that stores the text elsewhere: a quit between two
/// writes would show it twice.
#[tokio::test(start_paused = true)]
async fn a_delivered_new_message_is_never_stored_twice() {
    for case in ["text", "files", "handed"] {
        let file = File::new();
        let run = file.run(Fake::default()).await;
        let _there = match case {
            "handed" => Some(attached(&run, "D9", &["old.txt"]).await),
            _ => None,
        };
        let _here = match case {
            "text" => None,
            _ => Some(attached(&run, NEW, &["new.txt"]).await),
        };
        // The kept copy cannot be removed, and a stored message stays stored.
        let db = rusqlite::Connection::open(file.0.path().join("cache.sqlite")).unwrap();
        db.execute_batch(
            "CREATE TRIGGER t1 BEFORE DELETE ON unsent WHEN old.name = 'new-message'
                 BEGIN SELECT RAISE(ABORT, 'no'); END;
             CREATE TRIGGER t2 BEFORE DELETE ON outbox BEGIN SELECT RAISE(ABORT, 'no'); END;",
        )
        .unwrap();
        send_new(&run, &["U1"], "hello");
        run.until(|v| v.new_message.is_some()).await;
        run.settle().await;
        let count = |sql: &str| db.query_row(sql, [], |r| r.get::<_, u32>(0)).unwrap();
        let kept = count("SELECT count(*) FROM unsent WHERE name = 'new-message'");
        let stored = count("SELECT count(*) FROM outbox WHERE text = 'hello'")
            + count("SELECT count(*) FROM drafts WHERE text LIKE '%hello%'");
        assert_eq!((kept, stored), (1, 0), "{case}");
    }
}

/// `/msg` from the pane sends nothing when files added meanwhile cannot come along.
#[tokio::test]
async fn a_command_that_leaves_the_pane_waits_for_room_for_its_files() {
    let run = Run::start(Fake::default()).await;
    let names: Vec<String> = (0..MAX_FILES).map(|i| format!("{i}.txt")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let _there = attached(&run, "D9", &names).await;
    let _here = attached(&run, NEW, &["new.txt"]).await;
    let doc = msg_u1();
    run.core.send(Command::RunPaneSlash(doc.clone()));
    run.until(|v| !v.composer_restores.is_empty()).await;
    run.settle().await;
    let v = run.core.view();
    let back = v.composer_restores.last().unwrap();
    assert_eq!((back.key.as_str(), &back.doc), (NEW, &Some(doc)));
    assert!(v.slash_open.is_none());
    assert_ne!(v.selected.as_deref(), Some("D9"));
    assert_eq!(run.strip(NEW).unwrap().files.len(), 1);
    let toast = v.toast.as_ref().map(|t| t.text.as_str());
    assert_eq!(toast, Some("You can attach up to 10 files to a message"));
}

/// Files added while `/msg` left the pane join its conversation unsent, or stay when they
/// cannot.
#[tokio::test]
async fn files_added_while_the_pane_is_left_move_or_stay() {
    let (_tmp, at) = scratch();
    let gate = Arc::new(Semaphore::new(0));
    let f = Fake {
        gate: Some(gate.clone()),
        ..Fake::default()
    };
    let completed = f.completed.clone();
    let run = Run::start(f).await;
    let leave = || run.core.send(Command::LeaveNewMessage { to: "D9".into() });
    run.attach(NEW, vec![write(&at, "late.txt", b"abc")]);
    leave();
    run.until(|v| v.pending_files.contains_key("D9")).await;
    assert!(run.strip(NEW).is_none());
    gate.add_permits(20);
    run.until(|v| uploaded_all(&v.pending_files.get("D9").cloned(), 1))
        .await;
    assert!(!run.strip("D9").unwrap().sending);

    let names: Vec<String> = (0..MAX_FILES).map(|i| format!("{i}.txt")).collect();
    let paths = names.iter().map(|n| write(&at, n, b"abc")).collect();
    run.attach(NEW, paths);
    run.until(|v| v.pending_files.contains_key(NEW)).await;
    leave();
    run.until(|v| v.toast.is_some()).await;
    assert_eq!(run.strip(NEW).unwrap().files.len(), MAX_FILES);
    assert_eq!(run.strip("D9").unwrap().files.len(), 1);
    assert!(completed.lock().unwrap().is_empty());
}
