use super::*;

#[tokio::test]
async fn attach_starts_upload_and_reports_progress() {
    let dir = temp_dir("progress");
    let path = write(&dir, "notes.txt", &[7u8; 1000]);
    let gate = Arc::new(Semaphore::new(0));
    let f = Fake {
        gate: Some(gate.clone()),
        ..Fake::default()
    };
    let (slots, uploaded) = (f.slots.clone(), f.uploaded.clone());
    let run = Run::start(f).await;
    run.attach("C1", vec![path]);
    run.until(|v| {
        v.pending_files
            .get("C1")
            .is_some_and(|s| s.files.len() == 1 && s.files[0].progress == Some(0.5))
    })
    .await;
    let s = run.strip("C1").unwrap();
    let row = &s.files[0];
    assert_eq!(row.name, "notes.txt");
    assert_eq!(row.size_label, "1000 B");
    assert_eq!(row.kind_label, "Plain Text");
    assert_eq!(row.preview, None, "not an image");
    assert!(s.can_send_files, "Send may be pressed while uploading");
    assert_eq!(*slots.lock().unwrap(), [("notes.txt".to_string(), 1000)]);
    gate.add_permits(1);
    run.until(|v| uploaded_all(&v.pending_files.get("C1").cloned(), 1))
        .await;
    assert_eq!(
        *uploaded.lock().unwrap(),
        [("F1".to_string(), vec![7u8; 1000])]
    );
    // No signed URL anywhere in the view.
    assert!(!format!("{:?}", run.core.view()).contains("SIGNED-SECRET"));
}

#[tokio::test]
async fn send_waits_for_uploads_then_completes_once_with_all_ids_and_text() {
    let dir = temp_dir("send");
    let a = write(&dir, "a.txt", b"aaa");
    let b = write(&dir, "b.pdf", b"bbb");
    let gate = Arc::new(Semaphore::new(0));
    let f = Fake {
        gate: Some(gate.clone()),
        ..Fake::default()
    };
    let completed = f.completed.clone();
    let run = Run::start(f).await;
    run.attach("C1", vec![a, b]);
    run.until(|v| {
        v.pending_files
            .get("C1")
            .is_some_and(|s| s.files.len() == 2)
    })
    .await;
    run.send(None, "hello <there>");
    run.until(|v| v.pending_files.get("C1").is_some_and(|s| s.sending))
        .await;
    run.settle().await;
    let v = run.core.view();
    assert!(
        !v.messages.iter().any(|m| m.local_id.is_some()),
        "no local row while uploads run"
    );
    assert!(!v.pending_files["C1"].can_send_files, "sending");
    assert!(
        completed.lock().unwrap().is_empty(),
        "waits for the uploads"
    );
    gate.add_permits(2);
    run.until(|v| !v.pending_files.contains_key("C1")).await;
    let calls = completed.lock().unwrap().clone();
    assert_eq!(calls.len(), 1, "one complete call");
    let (files, channel, thread, comment) = &calls[0];
    assert_eq!(
        *files,
        [
            ("F1".to_string(), "a.txt".to_string()),
            ("F2".to_string(), "b.pdf".to_string())
        ]
    );
    assert_eq!(channel, "C1");
    assert_eq!(*thread, None);
    assert_eq!(comment.as_deref(), Some("hello &lt;there&gt;"));
    // The posted message shows with its files.
    run.until(|v| {
        v.messages
            .iter()
            .any(|m| m.ts == POSTED && m.files.len() == 2)
    })
    .await;
}

#[tokio::test]
async fn send_in_thread_passes_thread_ts() {
    let dir = temp_dir("thread");
    let a = write(&dir, "a.txt", b"aaa");
    let f = Fake::default();
    let completed = f.completed.clone();
    let run = Run::start(f).await;
    let key = composer_key("C1", Some(ROOT));
    run.attach(&key, vec![a]);
    run.until(|v| uploaded_all(&v.pending_files.get(&key).cloned(), 1))
        .await;
    // "Also send to" is ignored with files (D3).
    run.send(Some(ROOT), "");
    run.until(|v| !v.pending_files.contains_key(&key)).await;
    let calls = completed.lock().unwrap().clone();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].2.as_deref(), Some(ROOT));
    assert_eq!(calls[0].3, None, "blank text: no comment");
}

#[tokio::test]
async fn remove_pending_cancels_upload_and_drops_file() {
    let dir = temp_dir("remove");
    let a = write(&dir, "a.txt", b"aaaa");
    let gate = Arc::new(Semaphore::new(0));
    let f = Fake {
        gate: Some(gate.clone()),
        ..Fake::default()
    };
    let (dropped, uploaded) = (f.dropped.clone(), f.uploaded.clone());
    let run = Run::start(f).await;
    run.attach("C1", vec![a.clone()]);
    run.until(|v| {
        v.pending_files
            .get("C1")
            .is_some_and(|s| s.files[0].progress == Some(0.5))
    })
    .await;
    let id = run.strip("C1").unwrap().files[0].local_id;
    run.core.send(Command::RemovePending {
        key: "C1".into(),
        local_id: id,
    });
    run.until(|v| !v.pending_files.contains_key("C1")).await;
    run.settle().await;
    assert!(dropped.load(Ordering::SeqCst), "the upload was cancelled");
    gate.add_permits(1);
    run.settle().await;
    assert!(uploaded.lock().unwrap().is_empty());
    assert!(a.exists(), "the user's file is untouched");
}

#[tokio::test]
async fn remove_disabled_while_completing() {
    let dir = temp_dir("completing");
    let a = write(&dir, "a.txt", b"aaa");
    let gate = Arc::new(Semaphore::new(0));
    let f = Fake {
        complete_gate: Some(gate.clone()),
        ..Fake::default()
    };
    let run = Run::start(f).await;
    run.attach("C1", vec![a]);
    run.until(|v| uploaded_all(&v.pending_files.get("C1").cloned(), 1))
        .await;
    assert!(!run.strip("C1").unwrap().files[0].completing);
    run.send(None, "hi");
    run.until(|v| {
        v.pending_files
            .get("C1")
            .is_some_and(|s| s.files[0].completing)
    })
    .await;
    let id = run.strip("C1").unwrap().files[0].local_id;
    run.core.send(Command::RemovePending {
        key: "C1".into(),
        local_id: id,
    });
    run.settle().await;
    assert_eq!(run.strip("C1").unwrap().files.len(), 1, "remove refused");
    gate.add_permits(1);
    run.until(|v| !v.pending_files.contains_key("C1")).await;
}

#[tokio::test]
async fn failed_upload_blocks_send_until_removed_or_retried() {
    let dir = temp_dir("failed");
    let good = write(&dir, "good.txt", b"ggg");
    let once = write(&dir, "once.txt", b"ooo");
    let bad = write(&dir, "bad.txt", b"bbb");
    let f = Fake {
        fail_once: Mutex::new(["once.txt".to_string()].into()),
        fail_always: ["bad.txt".to_string()].into(),
        ..Fake::default()
    };
    let completed = f.completed.clone();
    let run = Run::start(f).await;
    run.attach("C1", vec![good, once, bad]);
    let failed = |v: &ViewState, n: usize| {
        v.pending_files
            .get("C1")
            .is_some_and(|s| s.files.iter().filter(|f| f.failed.is_some()).count() == n)
    };
    run.until(|v| failed(v, 2)).await;
    let v = run.core.view();
    let s = &v.pending_files["C1"];
    assert!(!s.can_send_files);
    let msg = s.files[2].failed.clone().unwrap();
    assert!(!msg.contains("SIGNED") && !msg.contains("http"), "{msg}");
    assert!(
        v.toast
            .as_ref()
            .unwrap()
            .text
            .starts_with("Couldn't upload ")
    );
    // Send is refused: nothing completes, the text goes back to the composer.
    run.send(None, "blocked");
    run.until(|v| {
        v.composer_restore
            .as_ref()
            .is_some_and(|r| r.key == "C1" && r.text == "blocked")
    })
    .await;
    assert_eq!(
        run.core.view().toast.as_ref().unwrap().text,
        "Couldn't upload once.txt"
    );
    assert!(completed.lock().unwrap().is_empty());
    // Retry fixes one, removing the other unblocks.
    let ids: Vec<u64> = run
        .strip("C1")
        .unwrap()
        .files
        .iter()
        .map(|f| f.local_id)
        .collect();
    run.core.send(Command::RetryPending {
        key: "C1".into(),
        local_id: ids[1],
    });
    run.until(|v| failed(v, 1)).await;
    assert!(!run.strip("C1").unwrap().can_send_files);
    run.core.send(Command::RemovePending {
        key: "C1".into(),
        local_id: ids[2],
    });
    run.until(|v| uploaded_all(&v.pending_files.get("C1").cloned(), 2))
        .await;
    assert!(run.strip("C1").unwrap().can_send_files);
    run.send(None, "now");
    run.until(|v| !v.pending_files.contains_key("C1")).await;
    let calls = completed.lock().unwrap().clone();
    assert_eq!(calls.len(), 1);
    let names: Vec<&str> = calls[0].0.iter().map(|(_, t)| t.as_str()).collect();
    assert_eq!(names, ["good.txt", "once.txt"]);
}

#[tokio::test]
async fn failed_complete_restores_text_and_keeps_files() {
    let dir = temp_dir("complete");
    let a = write(&dir, "a.txt", b"aaa");
    let f = Fake {
        fail_complete: true,
        ..Fake::default()
    };
    let completed = f.completed.clone();
    let run = Run::start(f).await;
    run.attach("C1", vec![a]);
    run.until(|v| uploaded_all(&v.pending_files.get("C1").cloned(), 1))
        .await;
    run.send(None, "keep me");
    run.until(|v| v.composer_restore.is_some()).await;
    let v = run.core.view();
    let r = v.composer_restore.clone().unwrap();
    assert_eq!((r.key.as_str(), r.text.as_str()), ("C1", "keep me"));
    let s = &v.pending_files["C1"];
    assert_eq!(s.files.len(), 1, "the files stay");
    assert!(!s.sending && s.can_send_files, "Send works again");
    assert!(v.toast.is_some());
    assert_eq!(completed.lock().unwrap().len(), 1);
    // A second failure is a new signal.
    run.send(None, "again");
    run.until(|v| {
        v.composer_restore
            .as_ref()
            .is_some_and(|x| x.seq > r.seq && x.text == "again")
    })
    .await;
}

#[tokio::test]
async fn pasted_bytes_upload_with_pasted_name() {
    let f = Fake::default();
    let (slots, uploaded) = (f.slots.clone(), f.uploaded.clone());
    let run = Run::start(f).await;
    let png = b"\x89PNG\r\n\x1a\nfake".to_vec();
    run.core.send(Command::AttachBytes {
        key: "C1".into(),
        name: None,
        bytes: png.clone(),
        mime: "image/png".into(),
    });
    run.until(|v| uploaded_all(&v.pending_files.get("C1").cloned(), 1))
        .await;
    let (name, len) = slots.lock().unwrap()[0].clone();
    assert!(
        name.starts_with("Pasted image ") && name.ends_with(".png"),
        "{name}"
    );
    assert_eq!(len, png.len() as u64);
    assert_eq!(uploaded.lock().unwrap()[0].1, png);
    let row = run.strip("C1").unwrap().files[0].clone();
    assert_eq!(row.name, name);
    assert_eq!(row.kind_label, "PNG");
    assert!(row.preview.is_some(), "a pasted image previews");
}
