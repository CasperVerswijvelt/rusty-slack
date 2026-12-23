use super::*;

#[tokio::test]
async fn too_many_or_too_big_files_are_refused() {
    let dir = temp_dir("limits");
    let f = Fake::default();
    let slots = f.slots.clone();
    let run = Run::start(f).await;
    let eleven: Vec<PathBuf> = (0..11)
        .map(|i| write(&dir, &format!("f{i}.txt"), b"x"))
        .collect();
    run.attach("C1", eleven.clone());
    run.until(|v| v.toast.is_some()).await;
    assert!(!run.core.view().pending_files.contains_key("C1"));
    // Nine attached, then two more: eleven in one message, refused.
    run.attach("C1", eleven[..9].to_vec());
    run.until(|v| {
        v.pending_files
            .get("C1")
            .is_some_and(|s| s.files.len() == 9)
    })
    .await;
    let seq = run.core.view().toast.as_ref().map(|t| t.seq);
    run.attach("C1", eleven[9..].to_vec());
    run.until(|v| v.toast.as_ref().map(|t| t.seq) != seq).await;
    assert_eq!(run.strip("C1").unwrap().files.len(), 9);
    // Over 1 GB (a sparse file: nothing is written).
    let big = dir.join("big.bin");
    std::fs::File::create(&big)
        .unwrap()
        .set_len(1024 * 1024 * 1024 + 1)
        .unwrap();
    let seq = run.core.view().toast.as_ref().map(|t| t.seq);
    run.attach("C2", vec![big.clone()]);
    run.until(|v| v.toast.as_ref().map(|t| t.seq) != seq).await;
    assert!(
        run.core
            .view()
            .toast
            .as_ref()
            .unwrap()
            .text
            .contains("big.bin")
    );
    assert!(!run.core.view().pending_files.contains_key("C2"));
    run.settle().await;
    assert_eq!(slots.lock().unwrap().len(), 9, "refused files never upload");
    std::fs::remove_file(big).unwrap();
}

#[tokio::test]
async fn pending_files_are_per_composer_key() {
    let dir = temp_dir("keys");
    let a = write(&dir, "a.txt", b"aaa");
    let b = write(&dir, "b.txt", b"bbb");
    let f = Fake::default();
    let completed = f.completed.clone();
    let run = Run::start(f).await;
    let thread = composer_key("C1", Some(ROOT));
    run.attach("C1", vec![a]);
    run.attach(&thread, vec![b]);
    run.until(|v| {
        uploaded_all(&v.pending_files.get("C1").cloned(), 1)
            && uploaded_all(&v.pending_files.get(&thread).cloned(), 1)
    })
    .await;
    assert_eq!(run.strip("C1").unwrap().files[0].name, "a.txt");
    assert_eq!(run.strip(&thread).unwrap().files[0].name, "b.txt");
    run.send(None, "channel only");
    run.until(|v| !v.pending_files.contains_key("C1")).await;
    assert_eq!(completed.lock().unwrap()[0].0[0].1, "a.txt");
    assert_eq!(
        run.strip(&thread).unwrap().files.len(),
        1,
        "the thread keeps its file"
    );
}

#[tokio::test]
async fn local_preview_key_never_hits_network() {
    let dir = temp_dir("preview");
    let cache = temp_dir("preview-cache");
    let png = b"\x89PNG\r\n\x1a\nlocal image".to_vec();
    let path = write(&dir, "photo.png", &png);
    let f = Fake::default();
    let media_calls = f.media_calls.clone();
    let run = Run::start_with(
        f,
        MediaOptions {
            cache_dir: Some(cache.clone()),
            ..MediaOptions::default()
        },
    )
    .await;
    run.attach("C1", vec![path]);
    run.until(|v| v.pending_files.contains_key("C1")).await;
    let key = run.strip("C1").unwrap().files[0].preview.clone().unwrap();
    assert!(key.0.starts_with("local:"), "{key:?}");
    run.core.send(Command::LoadMedia(key.clone()));
    run.until(|_| matches!(run.core.media(&key), Some(MediaState::Ready(_))))
        .await;
    let Some(MediaState::Ready(bytes)) = run.core.media(&key) else {
        unreachable!()
    };
    assert_eq!(&*bytes, png.as_slice());
    assert_eq!(media_calls.load(Ordering::SeqCst), 0, "never the source");
    let cached: Vec<_> = walk(&cache);
    assert!(cached.is_empty(), "never copied into the cache: {cached:?}");
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(walk(&p));
        } else {
            out.push(p);
        }
    }
    out
}

#[tokio::test]
async fn stub_file_is_refetched_on_file_change() {
    let dir = temp_dir("stub");
    let a = write(&dir, "a.txt", b"aaa");
    let (tx, rx): (UnboundedSender<GatewayEvent>, _) = unbounded_channel();
    let f = Fake {
        stub_files: true,
        realtime: Mutex::new(Some(rx)),
        ..Fake::default()
    };
    let refetches = f.refetches.clone();
    let run = Run::start(f).await;
    run.attach("C1", vec![a]);
    run.until(|v| uploaded_all(&v.pending_files.get("C1").cloned(), 1))
        .await;
    run.send(None, "stub");
    run.until(|v| v.messages.iter().any(|m| m.ts == POSTED))
        .await;
    tx.send(GatewayEvent::Event(Event::FileChange {
        file_id: "F1".into(),
    }))
    .unwrap();
    run.until(|v| {
        v.messages.iter().any(|m| {
            m.ts == POSTED
                && m.files
                    .first()
                    .is_some_and(|f| f.kind_label == "Plain Text")
        })
    })
    .await;
    assert!(refetches.load(Ordering::SeqCst) >= 1);
}

#[tokio::test]
async fn demo_upload_posts_message_with_files() {
    let dir = temp_dir("demo");
    let a = write(&dir, "demo report.pdf", b"%PDF-1.4 demo");
    let n = Arc::new(Notify::new());
    let notify = n.clone();
    let core =
        Core::start_demo_in_runtime(false, DemoWorkspace::Second, chrono_tz::UTC, move || {
            notify.notify_one()
        });
    let run = Run { core, n };
    run.until(|v| v.status == Status::Ready && v.selected.is_some() && !v.messages.is_empty())
        .await;
    let channel = run.core.view().selected.clone().unwrap();
    run.attach(&channel, vec![a]);
    run.until(|v| uploaded_all(&v.pending_files.get(&channel).cloned(), 1))
        .await;
    run.core.send(Command::Send {
        channel: channel.clone(),
        thread_ts: None,
        text: "the report".into(),
        broadcast: false,
    });
    run.until(|v| {
        !v.pending_files.contains_key(&channel)
            && v.messages
                .last()
                .is_some_and(|m| m.files.len() == 1 && m.files[0].name == "demo report.pdf")
    })
    .await;
}

/// Refetching a stub reply pages the thread older until the reply turns up; not found, it
/// stops where `has_more` is false.
#[tokio::test]
async fn find_reply_pages_older_until_found() {
    for found in [true, false] {
        let dir = temp_dir(&format!("find-reply-{found}"));
        let a = write(&dir, "a.txt", b"aaa");
        let (tx, rx): (UnboundedSender<GatewayEvent>, _) = unbounded_channel();
        let f = Fake {
            stub_files: true,
            thread: Some(found),
            realtime: Mutex::new(Some(rx)),
            ..Fake::default()
        };
        let cursors = f.reply_cursors.clone();
        let run = Run::start(f).await;
        run.core.send(Command::OpenThread {
            channel: "C1".into(),
            ts: ROOT.into(),
        });
        run.until(|v| v.thread.as_ref().is_some_and(|t| t.rows.len() >= 2))
            .await;
        let key = composer_key("C1", Some(ROOT));
        run.attach(&key, vec![a]);
        run.until(|v| uploaded_all(&v.pending_files.get(&key).cloned(), 1))
            .await;
        run.send(Some(ROOT), "");
        let posted = |v: &ViewState, label: &str| {
            v.thread.as_ref().is_some_and(|t| {
                t.rows.iter().any(|m| {
                    m.ts == POSTED && m.files.first().is_some_and(|f| f.kind_label == label)
                })
            })
        };
        run.until(|v| {
            v.thread
                .as_ref()
                .is_some_and(|t| t.rows.iter().any(|m| m.ts == POSTED))
        })
        .await;
        assert!(!posted(&run.core.view(), "Plain Text"), "stub first");
        cursors.lock().unwrap().clear();
        tx.send(GatewayEvent::Event(Event::FileChange {
            file_id: "F1".into(),
        }))
        .unwrap();
        if found {
            run.until(|v| posted(v, "Plain Text")).await;
        } else {
            for _ in 0..100 {
                if cursors.lock().unwrap().len() >= 2 {
                    break;
                }
                run.settle().await;
            }
            run.settle().await;
        }
        let got = cursors.lock().unwrap().clone();
        assert_eq!(got, [None, Some("older".to_string())], "found: {found}");
        assert_eq!(posted(&run.core.view(), "Plain Text"), found);
    }
}

/// The text that goes with a file has Slack's names, as a message without one does.
#[tokio::test]
async fn a_file_comment_has_slack_emoji_names() {
    let dir = temp_dir("emoji-comment");
    let a = write(&dir, "a.txt", b"aaa");
    let f = Fake::default();
    let completed = f.completed.clone();
    let run = Run::start(f).await;
    run.attach("C1", vec![a]);
    run.until(|v| uploaded_all(&v.pending_files.get("C1").cloned(), 1))
        .await;
    run.core.send(Command::SendDoc {
        conversation: "C1".into(),
        thread: None,
        doc: Doc::from_mrkdwn("see :sleeping_bed:"),
        broadcast: false,
    });
    run.until(|v| !v.pending_files.contains_key("C1")).await;
    assert_eq!(
        completed.lock().unwrap()[0].3.as_deref(),
        Some("see :sleeping_accommodation:")
    );
}
