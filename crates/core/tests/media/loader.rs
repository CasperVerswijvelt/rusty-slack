//! The media loader against a fake source. No network.

use crate::media_support::*;

#[tokio::test]
async fn cache_hit_skips_source() {
    let (_tmp, dir) = scratch();
    let url = "https://files.slack.com/a.png?t=secret";
    let opts = || MediaOptions {
        cache_dir: Some(dir.clone()),
        ..MediaOptions::default()
    };
    let f = Fake {
        media: [png(url, b"one")].into(),
        ..Fake::default()
    };
    let calls = f.calls.clone();
    let run = Run::start(f, opts()).await;
    let g0 = run.core.media_generation();
    run.core.send(Command::LoadMedia(key(url)));
    let MediaState::Ready(bytes) = run.settled(&key(url)).await else {
        panic!("not ready")
    };
    assert_eq!(&*bytes, b"one");
    assert!(run.core.media_generation() > g0);
    // Asked again: from memory.
    run.core.send(Command::LoadMedia(key(url)));
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(calls.lock().unwrap().len(), 1);
    drop(run);

    // A new core with the same dir reads from disk.
    let f = Fake::default();
    let calls = f.calls.clone();
    let run = Run::start(f, opts()).await;
    run.core.send(Command::LoadMedia(key(url)));
    let MediaState::Ready(bytes) = run.settled(&key(url)).await else {
        panic!("not ready from disk")
    };
    assert_eq!(&*bytes, b"one");
    assert!(calls.lock().unwrap().is_empty());
}

#[tokio::test]
async fn cache_dir_holds_only_hashed_names() {
    let (_tmp, data) = scratch();
    let dir = team_media_dir(&data, "T-1").unwrap();
    assert_eq!(dir, data.join("media").join("T1"), "one folder per team");
    let urls = [
        "https://files.slack.com/files-pri/T1-F1/a.png?t=xoxe-secret",
        "https://avatars.slack-edge.com/2020/b_72.jpg",
        "https://secure.gravatar.com/avatar/c.jpg?s=72&d=x",
    ];
    let f = Fake {
        media: urls.iter().map(|u| png(u, b"img")).collect(),
        ..Fake::default()
    };
    let run = Run::start(
        f,
        MediaOptions {
            cache_dir: Some(dir.clone()),
            ..MediaOptions::default()
        },
    )
    .await;
    for u in urls {
        run.core.send(Command::LoadMedia(key(u)));
    }
    for u in urls {
        assert!(matches!(run.settled(&key(u)).await, MediaState::Ready(_)));
    }
    let names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(names.len(), 3, "{names:?}");
    for n in &names {
        assert_eq!(n.len(), 64, "{n}");
        assert!(n.bytes().all(|b| b.is_ascii_hexdigit()), "{n}");
    }
}

/// A fetch in flight at sign-out finishes after the team's folder is deleted: it is not
/// written back.
#[tokio::test]
async fn media_write_after_sign_out_dropped() {
    let (_tmp, data) = scratch();
    let dir = team_media_dir(&data, "T1").unwrap();
    let url = "https://files.slack.com/a.png";
    let gate = Arc::new(Semaphore::new(0));
    let f = Fake {
        media: [png(url, b"img")].into(),
        gate: Some(gate.clone()),
        ..Fake::default()
    };
    let calls = f.calls.clone();
    let run = Run::start(
        f,
        MediaOptions {
            cache_dir: Some(dir.clone()),
            ..MediaOptions::default()
        },
    )
    .await;
    run.core.send(Command::LoadMedia(key(url)));
    let asked = async {
        while calls.lock().unwrap().is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(20), asked)
        .await
        .expect("the source was never asked");
    run.core.send(Command::SignOut);
    run.until(|_, v| v.status == Status::SignedOut { by_user: true })
        .await;
    // What sign-out's file step does for a launched team.
    let _ = std::fs::remove_dir_all(&dir);
    gate.add_permits(1);
    assert!(matches!(run.settled(&key(url)).await, MediaState::Ready(_)));
    assert!(!dir.exists(), "the folder stays gone");
}

#[tokio::test]
async fn html_login_page_is_failed() {
    let url = "https://files.slack.com/a.png";
    let f = Fake {
        media: [(
            url.to_string(),
            (b"<html>".to_vec(), Some("text/html; charset=utf-8".into())),
        )]
        .into(),
        ..Fake::default()
    };
    let run = Run::start(f, MediaOptions::default()).await;
    run.core.send(Command::LoadMedia(key(url)));
    assert_eq!(run.settled(&key(url)).await, MediaState::Failed);
}

#[tokio::test]
async fn concurrent_requests_dedup() {
    let gate = Arc::new(Semaphore::new(0));
    let urls: Vec<String> = (0..10)
        .map(|i| format!("https://files.slack.com/{i}.png"))
        .collect();
    let f = Fake {
        media: urls.iter().map(|u| png(u, b"x")).collect(),
        gate: Some(gate.clone()),
        ..Fake::default()
    };
    let calls = f.calls.clone();
    let max = f.max_in_flight.clone();
    let run = Run::start(f, MediaOptions::default()).await;
    for _ in 0..3 {
        for u in &urls {
            run.core.send(Command::LoadMedia(key(u)));
        }
    }
    let asked = async {
        while calls.lock().unwrap().len() < 6 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(20), asked)
        .await
        .expect("six were never in flight");
    // Room for a seventh, which must not come.
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(calls.lock().unwrap().len(), 6, "at most 6 in flight");
    assert_eq!(run.core.media(&key(&urls[9])), Some(MediaState::Loading));
    gate.add_permits(100);
    for u in &urls {
        assert!(matches!(run.settled(&key(u)).await, MediaState::Ready(_)));
    }
    assert_eq!(calls.lock().unwrap().len(), 10, "each key fetched once");
    assert!(max.load(Ordering::SeqCst) <= 6);
}

#[tokio::test(start_paused = true)]
async fn failed_fetch_retries_after_backoff() {
    let url = "https://files.slack.com/flaky.png";
    let f = Fake {
        media: [png(url, b"ok")].into(),
        fail_once: Mutex::new(vec![url.to_string()]),
        ..Fake::default()
    };
    let calls = f.calls.clone();
    let run = Run::start(f, MediaOptions::default()).await;
    run.core.send(Command::LoadMedia(key(url)));
    assert_eq!(run.settled(&key(url)).await, MediaState::Failed);
    // Too soon: not asked again.
    tokio::time::sleep(Duration::from_secs(30)).await;
    run.core.send(Command::LoadMedia(key(url)));
    tokio::time::sleep(Duration::from_millis(10)).await;
    assert_eq!(calls.lock().unwrap().len(), 1);
    assert_eq!(run.core.media(&key(url)), Some(MediaState::Failed));
    tokio::time::sleep(Duration::from_secs(31)).await;
    run.core.send(Command::LoadMedia(key(url)));
    run.until(|c, _| matches!(c.media(&key(url)), Some(MediaState::Ready(_))))
        .await;
    assert_eq!(calls.lock().unwrap().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn failed_media_retried_after_backoff() {
    let url = "https://files.slack.com/flaky.png";
    let f = Fake {
        media: [png(url, b"ok")].into(),
        fail_once: Mutex::new(vec![url.to_string()]),
        ..Fake::default()
    };
    let run = Run::start(f, MediaOptions::default()).await;
    run.core.send(Command::LoadMedia(key(url)));
    assert_eq!(run.settled(&key(url)).await, MediaState::Failed);
    // Core says failed while the backoff runs, then forgets it: the UI may ask again.
    tokio::time::sleep(Duration::from_secs(59)).await;
    assert_eq!(run.core.media(&key(url)), Some(MediaState::Failed));
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(run.core.media(&key(url)), None);
    run.core.send(Command::LoadMedia(key(url)));
    run.until(|c, _| matches!(c.media(&key(url)), Some(MediaState::Ready(_))))
        .await;
}

#[tokio::test(start_paused = true)]
async fn decode_failure_reported_counts_as_failed() {
    let url = "https://files.slack.com/bad.png";
    let f = Fake {
        media: [png(url, b"not an image")].into(),
        ..Fake::default()
    };
    let calls = f.calls.clone();
    let run = Run::start(f, MediaOptions::default()).await;
    run.core.send(Command::LoadMedia(key(url)));
    assert!(matches!(run.settled(&key(url)).await, MediaState::Ready(_)));
    let generation = run.core.media_generation();
    run.core.media_decode_failed(&key(url));
    assert_eq!(run.core.media(&key(url)), Some(MediaState::Failed));
    assert!(run.core.media_generation() > generation);
    // Not fetched again during the backoff, fetched once after it.
    tokio::time::sleep(Duration::from_secs(30)).await;
    run.core.send(Command::LoadMedia(key(url)));
    tokio::time::sleep(Duration::from_millis(10)).await;
    assert_eq!(calls.lock().unwrap().len(), 1);
    tokio::time::sleep(Duration::from_secs(31)).await;
    assert_eq!(run.core.media(&key(url)), None);
    run.core.send(Command::LoadMedia(key(url)));
    run.until(|_, _| calls.lock().unwrap().len() == 2).await;
}

/// Core with a counter of the UI wake-ups, for the retry timer tests.
async fn counted(f: Fake) -> (Core, Arc<AtomicUsize>) {
    let wakes = Arc::new(AtomicUsize::new(0));
    let w = wakes.clone();
    let core = Core::start_in_runtime(
        store(),
        f,
        chrono_tz::UTC,
        MediaOptions::default(),
        move || {
            w.fetch_add(1, Ordering::SeqCst);
        },
    );
    tokio::time::sleep(Duration::from_secs(1)).await;
    (core, wakes)
}

/// A failed image becomes due again after a minute; nothing else redraws the app then, so the
/// timer must wake the UI itself.
#[tokio::test(start_paused = true)]
async fn the_ui_is_woken_when_a_failed_image_is_due() {
    let url = "https://avatars.slack-edge.com/a_72.png";
    let (core, wakes) = counted(Fake::default()).await;
    core.send(Command::LoadMedia(key(url)));
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(core.media(&key(url)), Some(MediaState::Failed));
    let before = wakes.load(Ordering::SeqCst);
    tokio::time::sleep(Duration::from_secs(130)).await;
    assert!(wakes.load(Ordering::SeqCst) > before);
}

#[tokio::test(start_paused = true)]
async fn the_ui_is_not_woken_when_nothing_failed() {
    let url = "https://avatars.slack-edge.com/a_72.png";
    let f = Fake {
        media: [png(url, b"one")].into(),
        ..Fake::default()
    };
    let (core, wakes) = counted(f).await;
    core.send(Command::LoadMedia(key(url)));
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert!(matches!(core.media(&key(url)), Some(MediaState::Ready(_))));
    let before = wakes.load(Ordering::SeqCst);
    tokio::time::sleep(Duration::from_secs(600)).await;
    assert_eq!(wakes.load(Ordering::SeqCst), before);
}

/// The ask is recorded when it is sent, not when the core thread reaches it: the UI must never
/// see "not asked" for a key it just asked for, whatever else finishes meanwhile.
#[tokio::test]
async fn ask_survives_unrelated_generation_move() {
    let (a, b) = (
        "https://files.slack.com/a.png",
        "https://files.slack.com/b.png",
    );
    let f = Fake {
        media: [png(a, b"one"), png(b, b"two")].into(),
        ..Fake::default()
    };
    let calls = f.calls.clone();
    let run = Run::start(f, MediaOptions::default()).await;
    run.core.send(Command::LoadMedia(key(a)));
    run.settled(&key(a)).await;
    // The generation moved for `a`. On this single-threaded runtime the core task cannot run
    // before the next await, so it has not seen the ask for `b` yet.
    run.core.send(Command::LoadMedia(key(b)));
    assert_eq!(run.core.media(&key(b)), Some(MediaState::Loading));
    run.settled(&key(b)).await;
    assert_eq!(calls.lock().unwrap().len(), 2);
}

/// Bytes the UI could not decode must not come back from the disk cache on the retry: the
/// key would stay a placeholder for good, restarts included.
#[tokio::test(start_paused = true)]
async fn undecodable_bytes_are_not_served_from_disk_again() {
    let (_tmp, dir) = scratch();
    let url = "https://avatars.slack-edge.com/a_72.png";
    let f = Fake {
        media: [png(url, b"not an image")].into(),
        ..Fake::default()
    };
    let calls = f.calls.clone();
    let opts = MediaOptions {
        cache_dir: Some(dir.clone()),
        ..MediaOptions::default()
    };
    let run = Run::start(f, opts).await;
    run.core.send(Command::LoadMedia(key(url)));
    assert!(matches!(run.settled(&key(url)).await, MediaState::Ready(_)));
    run.core.media_decode_failed(&key(url));
    tokio::time::sleep(Duration::from_secs(61)).await;
    run.core.send(Command::LoadMedia(key(url)));
    run.until(|_, _| calls.lock().unwrap().len() == 2).await;
}

/// Bytes that never decode are fetched once more, then the key stays failed: no download of
/// up to 16 MB after every retry while the image is drawn.
#[tokio::test(start_paused = true)]
async fn undecodable_bytes_are_fetched_once_more_then_stay_failed() {
    let url = "https://avatars.slack-edge.com/a_72.png";
    let f = Fake {
        media: [png(url, b"not an image")].into(),
        ..Fake::default()
    };
    let calls = f.calls.clone();
    let run = Run::start(f, MediaOptions::default()).await;
    run.core.send(Command::LoadMedia(key(url)));
    run.settled(&key(url)).await;
    run.core.media_decode_failed(&key(url));
    tokio::time::sleep(Duration::from_secs(61)).await;
    run.core.send(Command::LoadMedia(key(url)));
    run.until(|_, _| calls.lock().unwrap().len() == 2).await;
    run.settled(&key(url)).await;
    run.core.media_decode_failed(&key(url));
    // Past the backoff the key is still failed, and asking does not fetch.
    tokio::time::sleep(Duration::from_secs(120)).await;
    assert_eq!(run.core.media(&key(url)), Some(MediaState::Failed));
    run.core.send(Command::LoadMedia(key(url)));
    tokio::time::sleep(Duration::from_millis(10)).await;
    assert_eq!(calls.lock().unwrap().len(), 2);
}

/// The rail tile shows an initial until the photo is there (or when there is none).
#[tokio::test]
async fn own_initial_is_in_the_view_without_a_picture() {
    let run = Run::start(Fake::default(), MediaOptions::default()).await;
    let v = run.core.view();
    assert_eq!(v.self_avatar, None);
    // The fake's own name is `u0`.
    assert_eq!(v.self_initial, "U");
}

/// Six fetches run at once; a free slot goes to the newest ask waiting, and every one is
/// fetched in the end.
#[tokio::test]
async fn the_newest_ask_is_fetched_next() {
    let url = |n: usize| format!("https://files.slack.com/{n}.png");
    let gate = Arc::new(Semaphore::new(0));
    let f = Fake {
        media: (0..9).map(|n| png(&url(n), b"img")).collect(),
        gate: Some(gate.clone()),
        ..Fake::default()
    };
    let calls = f.calls.clone();
    let run = Run::start(f, MediaOptions::default()).await;
    let fetched = |n: usize| {
        let calls = calls.clone();
        async move {
            let wait = async {
                while calls.lock().unwrap().len() < n {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            };
            let wait = tokio::time::timeout(Duration::from_secs(30), wait).await;
            assert!(wait.is_ok(), "{n} fetches");
        }
    };
    for n in 0..6 {
        run.core.send(Command::LoadMedia(key(&url(n))));
    }
    fetched(6).await;
    for n in 6..9 {
        run.core.send(Command::LoadMedia(key(&url(n))));
    }
    let waiting = async {
        while run.core.media_waiting() < 3 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    let waiting = tokio::time::timeout(Duration::from_secs(30), waiting).await;
    assert!(waiting.is_ok(), "three waiting");
    gate.add_permits(1);
    fetched(7).await;
    assert_eq!(calls.lock().unwrap()[6], url(8));
    gate.add_permits(8);
    for n in 0..9 {
        let state = run.settled(&key(&url(n))).await;
        assert!(matches!(state, MediaState::Ready(_)), "{n}");
    }
}
