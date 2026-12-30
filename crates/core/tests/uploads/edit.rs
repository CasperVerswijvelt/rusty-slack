//! Naming, describing and moving pending files.
use super::*;

/// A run with these files uploaded in composer `key`, in turn: "F1" is the first.
async fn uploaded(f: Fake, key: &str, names: &[&str]) -> (tempfile::TempDir, Run) {
    let (tmp, dir) = scratch();
    let run = Run::start(f).await;
    for (i, name) in names.iter().enumerate() {
        run.attach(key, vec![write(&dir, name, b"abc")]);
        run.until(|v| uploaded_all(&v.pending_files.get(key).cloned(), i + 1))
            .await;
    }
    (tmp, run)
}

impl Run {
    fn row(&self, key: &str, at: usize) -> PendingFileRow {
        self.strip(key).unwrap().files[at].clone()
    }

    fn edit(&self, local_id: u64, title: &str, description: &str) {
        self.core.send(Command::Files(FilesCommand::EditPending {
            local_id,
            title: title.into(),
            description: description.into(),
        }));
    }

    fn titles(&self, key: &str) -> Vec<String> {
        let files = self.strip(key).unwrap().files;
        files.into_iter().map(|f| f.title).collect()
    }

    async fn titled(&self, key: &str, want: &[&str]) {
        self.until(|v| {
            let strip = v.pending_files.get(key);
            strip.is_some_and(|s| s.files.iter().map(|f| f.title.as_str()).eq(want.to_vec()))
        })
        .await;
    }
}

fn pairs(want: &[(&str, &str)]) -> Vec<(String, String)> {
    want.iter()
        .map(|(id, title)| (id.to_string(), title.to_string()))
        .collect()
}

#[tokio::test]
async fn name_description_and_order_are_sent() {
    let f = Fake::default();
    let (alts, slots, completed) = (f.alts.clone(), f.slots.clone(), f.completed.clone());
    let (_tmp, run) = uploaded(f, "C1", &["a.png", "b.pdf", "c.txt"]).await;
    let (a, b) = (run.row("C1", 0), run.row("C1", 1));
    assert!(a.can_edit && a.can_describe && a.can_move);
    assert!(b.can_edit && !b.can_describe);

    run.edit(a.local_id, "Beach", "  Waves at noon ");
    // Not a picture: its description is not taken, nothing goes up again.
    run.edit(b.local_id, "Floor plan", "ignored");
    run.titled("C1", &["Beach.png", "Floor plan.pdf", "c.txt"])
        .await;
    run.until(|v| uploaded_all(&v.pending_files.get("C1").cloned(), 3))
        .await;
    assert_eq!(run.row("C1", 0).alt.as_deref(), Some("Waves at noon"));
    assert_eq!(run.row("C1", 0).name, "a.png");
    assert_eq!(run.row("C1", 1).alt, None);
    let to_end = run.strip("C1").unwrap().step(a.local_id, false).unwrap();
    assert_eq!(to_end.says, "Beach.png, 2 of 3");
    run.core.send(to_end.command);
    run.titled("C1", &["Floor plan.pdf", "Beach.png", "c.txt"])
        .await;

    run.send(None, "look");
    run.until(|v| !v.pending_files.contains_key("C1")).await;
    assert_eq!(slots.lock().unwrap()[3], ("a.png".to_string(), 3));
    assert_eq!(
        *alts.lock().unwrap(),
        [None, None, None, Some("Waves at noon".to_string())]
    );
    let calls = completed.lock().unwrap().clone();
    assert_eq!(calls.len(), 1);
    // F1, uploaded without the description, is never completed.
    let want = [
        ("F2", "Floor plan.pdf"),
        ("F4", "Beach.png"),
        ("F3", "c.txt"),
    ];
    assert_eq!(calls[0].0, pairs(&want));
    // The answer says no description: the message has it all the same.
    run.until(|v| {
        let posted = v.messages.iter().find(|m| m.ts == POSTED);
        posted.is_some_and(|m| m.files[1].alt.as_deref() == Some("Waves at noon"))
    })
    .await;
}

#[tokio::test]
async fn only_a_changed_description_uploads_again() {
    let f = Fake::default();
    let alts = f.alts.clone();
    let (_tmp, run) = uploaded(f, "C1", &["a.png"]).await;
    let id = run.row("C1", 0).local_id;
    let again = async |title: &str, alt: &str| {
        run.edit(id, title, alt);
        run.titled("C1", &[&format!("{title}.png")]).await;
        run.until(|v| uploaded_all(&v.pending_files.get("C1").cloned(), 1))
            .await;
        alts.lock().unwrap().len()
    };
    assert_eq!(again("one", "").await, 1);
    assert_eq!(again("two", "Waves").await, 2);
    assert_eq!(again("three", " Waves ").await, 2);
    assert_eq!(again("four", "").await, 3, "clearing it is a change");
    assert_eq!(alts.lock().unwrap().last(), Some(&None));
}

#[tokio::test]
async fn a_send_waits_for_the_new_upload_and_the_old_one_never_wins() {
    let gate = Arc::new(Semaphore::new(0));
    let f = Fake {
        gate: Some(gate.clone()),
        ..Fake::default()
    };
    let (dropped, completed) = (f.dropped.clone(), f.completed.clone());
    let uploads = f.uploaded.clone();
    let (_tmp, dir) = scratch();
    let run = Run::start(f).await;
    run.attach("C1", vec![write(&dir, "a.png", b"abc")]);
    let half = |v: &ViewState| {
        let strip = v.pending_files.get("C1");
        strip.is_some_and(|s| s.files[0].progress.is_some_and(|p| p > 0.0))
    };
    run.until(half).await;
    run.send(None, "look");
    run.until(|v| v.pending_files.get("C1").is_some_and(|s| s.sending))
        .await;
    let row = run.row("C1", 0);
    assert!(row.can_edit, "still going up");
    run.edit(row.local_id, "a", "Waves");
    run.until(|v| v.pending_files["C1"].files[0].alt.is_some())
        .await;
    run.until(half).await;
    assert!(dropped.load(Ordering::SeqCst), "the first upload ended");
    assert!(completed.lock().unwrap().is_empty());
    gate.add_permits(2);
    run.until(|v| !v.pending_files.contains_key("C1")).await;
    assert_eq!(completed.lock().unwrap()[0].0, pairs(&[("F2", "a.png")]));
    let ids: Vec<String> = (uploads.lock().unwrap().iter())
        .map(|u| u.0.clone())
        .collect();
    assert_eq!(ids, ["F2"]);
}

#[tokio::test]
async fn the_description_survives_a_failed_upload_and_retry() {
    let f = Fake::default();
    let alts = f.alts.clone();
    let (tmp, run) = uploaded(f, "C1", &["a.png"]).await;
    let file = tmp.path().join("a.png");
    let id = run.row("C1", 0).local_id;
    std::fs::remove_file(&file).unwrap();
    run.edit(id, "Beach", "Waves");
    run.until(|v| v.pending_files["C1"].files[0].failed.is_some())
        .await;
    let toast = run.core.view().toast.clone().expect("a toast");
    assert_eq!(
        toast.text,
        "Couldn't upload Beach.png. Couldn't read the file."
    );
    assert_eq!(run.row("C1", 0).alt.as_deref(), Some("Waves"));
    std::fs::write(&file, b"abc").unwrap();
    run.core.send(Command::RetryPending {
        key: "C1".into(),
        local_id: id,
    });
    run.until(|v| uploaded_all(&v.pending_files.get("C1").cloned(), 1))
        .await;
    let row = run.row("C1", 0);
    assert_eq!(
        (row.title.as_str(), row.alt.as_deref()),
        ("Beach.png", Some("Waves"))
    );
    assert_eq!(
        alts.lock().unwrap().last(),
        Some(&Some("Waves".to_string()))
    );
}

#[tokio::test]
async fn a_failed_send_keeps_names_descriptions_and_order() {
    let f = Fake {
        fail_complete: true,
        ..Fake::default()
    };
    let (_tmp, run) = uploaded(f, "C1", &["a.png", "b.txt"]).await;
    let id = run.row("C1", 0).local_id;
    run.edit(id, "Beach", "Waves");
    run.titled("C1", &["Beach.png", "b.txt"]).await;
    let step = run.strip("C1").unwrap().step(id, false).unwrap();
    run.core.send(step.command);
    run.titled("C1", &["b.txt", "Beach.png"]).await;
    run.send(None, "look");
    run.until(|v| !v.composer_restores.is_empty()).await;
    assert_eq!(run.titles("C1"), ["b.txt", "Beach.png"]);
    let row = run.row("C1", 1);
    assert_eq!(row.alt.as_deref(), Some("Waves"));
    assert!(row.can_edit && row.can_move);
}

#[tokio::test]
async fn nothing_changes_while_the_message_is_posted() {
    let gate = Arc::new(Semaphore::new(0));
    let f = Fake {
        complete_gate: Some(gate.clone()),
        ..Fake::default()
    };
    let (alts, completed) = (f.alts.clone(), f.completed.clone());
    let (_tmp, run) = uploaded(f, "C1", &["a.png", "b.txt"]).await;
    let before = run.strip("C1").unwrap();
    let id = before.files[0].local_id;
    run.send(None, "look");
    run.until(|v| v.pending_files["C1"].files[0].completing)
        .await;
    let strip = run.strip("C1").unwrap();
    assert!(!strip.files[0].can_edit && !strip.files[0].can_move);
    assert_eq!(strip.step(id, false), None);
    // A command that was already on its way.
    run.core.send(before.step(id, false).unwrap().command);
    run.edit(id, "Beach", "Waves");
    run.until(|v| v.toast.is_some()).await;
    assert_eq!(run.titles("C1"), ["a.png", "b.txt"]);
    assert_eq!(run.row("C1", 0).alt, None);
    gate.add_permits(1);
    run.until(|v| !v.pending_files.contains_key("C1")).await;
    assert_eq!(alts.lock().unwrap().len(), 2);
    let sent = completed.lock().unwrap()[0].0.clone();
    assert_eq!(sent, pairs(&[("F1", "a.png"), ("F2", "b.txt")]));
}

#[tokio::test]
async fn a_description_over_the_limit_is_refused() {
    let f = Fake::default();
    let alts = f.alts.clone();
    let (_tmp, run) = uploaded(f, "C1", &["a.png"]).await;
    let id = run.row("C1", 0).local_id;
    run.edit(id, "Beach", &"é".repeat(DESCRIPTION_MAX + 1));
    run.until(|v| v.toast.is_some()).await;
    let row = run.row("C1", 0);
    assert_eq!((row.title.as_str(), row.alt), ("a.png", None));
    assert_eq!(alts.lock().unwrap().len(), 1);
    let full = "é".repeat(DESCRIPTION_MAX);
    run.edit(id, "Beach", &full);
    run.until(|v| v.pending_files["C1"].files[0].alt.as_ref() == Some(&full))
        .await;
}

#[tokio::test]
async fn files_move_up_to_the_ends() {
    let (_tmp, run) = uploaded(Fake::default(), "C1", &["a.txt", "b.txt", "c.txt"]).await;
    let strip = run.strip("C1").unwrap();
    let [a, b, c] = [0, 1, 2].map(|i| strip.files[i].local_id);
    assert_eq!(strip.step(a, true), None);
    assert_eq!(strip.step(c, false), None);
    use slack_core::arrange::Side;
    assert_eq!(strip.move_beside(a, b, Side::Before), None, "it is there");
    assert_eq!(strip.move_beside(a, 999, Side::Before), None);
    let last = strip.move_beside(a, c, Side::After).unwrap();
    assert_eq!(last.says, "a.txt, 3 of 3");
    run.core.send(last.command);
    run.titled("C1", &["b.txt", "c.txt", "a.txt"]).await;
    let first = run.strip("C1").unwrap().step(c, true).unwrap();
    run.core.send(first.command);
    run.titled("C1", &["c.txt", "b.txt", "a.txt"]).await;
}

#[tokio::test]
async fn a_broadcast_reply_keeps_names_and_order_over_a_retry() {
    let f = Fake::default();
    f.fail_share.store(1, Ordering::SeqCst);
    let (completed, shared) = (f.completed.clone(), f.shared.clone());
    let key = composer_key("C1", Some(ROOT));
    let (_tmp, run) = uploaded(f, &key, &["a.png", "b.txt"]).await;
    let id = run.row(&key, 0).local_id;
    run.edit(id, "Beach", "Waves");
    run.titled(&key, &["Beach.png", "b.txt"]).await;
    let step = run.strip(&key).unwrap().step(id, false).unwrap();
    run.core.send(step.command);
    run.titled(&key, &["b.txt", "Beach.png"]).await;
    run.send_with(Some(ROOT), "look", true);
    run.until(|v| !v.composer_restores.is_empty()).await;
    // Slack has the names now.
    let row = run.row(&key, 1);
    assert!(!row.can_edit && row.can_move);
    run.send_with(Some(ROOT), "look", true);
    run.until(|v| !v.pending_files.contains_key(&key)).await;
    let calls = completed.lock().unwrap().clone();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, pairs(&[("F2", "b.txt"), ("F3", "Beach.png")]));
    for share in shared.lock().unwrap().iter() {
        assert_eq!(share.files, ["F2", "F3"]);
    }
    run.until(|v| {
        let posted = v.messages.iter().find(|m| m.ts == SHARED);
        posted.is_some_and(|m| m.files[1].alt.as_deref() == Some("Waves"))
    })
    .await;
}

#[tokio::test]
async fn a_new_message_keeps_names_and_order() {
    const NEW: &str = NEW_MESSAGE_KEY;
    let open = Arc::new(Semaphore::new(0));
    let f = Fake {
        open_gate: Some(open.clone()),
        ..Fake::default()
    };
    let completed = f.completed.clone();
    let (_tmp, run) = uploaded(f, NEW, &["a.png", "b.txt"]).await;
    let id = run.row(NEW, 0).local_id;
    run.edit(id, "Beach", "Waves");
    run.titled(NEW, &["Beach.png", "b.txt"]).await;
    let step = run.strip(NEW).unwrap().step(id, false).unwrap();
    run.core.send(step.command);
    run.titled(NEW, &["b.txt", "Beach.png"]).await;
    run.core.send(Command::OpenDmAndSendDoc {
        users: vec!["U1".into()],
        doc: Doc::from_mrkdwn("look"),
    });
    run.until(|v| v.pending_files.get(NEW).is_some_and(|s| s.sending))
        .await;
    let row = run.row(NEW, 0);
    assert!(!row.can_edit && !row.can_move, "its conversation opens");
    open.add_permits(1);
    run.until(|v| v.new_message.is_some() && v.pending_files.is_empty())
        .await;
    let calls = completed.lock().unwrap().clone();
    assert_eq!(calls[0].1.as_deref(), Some("D9"));
    assert_eq!(calls[0].0, pairs(&[("F2", "b.txt"), ("F3", "Beach.png")]));
}
