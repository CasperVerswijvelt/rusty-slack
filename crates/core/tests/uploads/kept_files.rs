//! Files waiting in a box come back after a quit, unless Slack may have them.

use super::kept_text::Cache;
use super::*;
use slack_core::arrange::Side;

const NEW: &str = NEW_MESSAGE_KEY;

pub fn new_cache() -> Cache {
    Cache(tempfile::tempdir().unwrap())
}

fn waits(run: &Run, key: &str) -> Vec<(String, Option<String>)> {
    let files = run.strip(key).map(|s| s.files).unwrap_or_default();
    files.into_iter().map(|f| (f.title, f.alt)).collect()
}

pub fn titles(run: &Run, key: &str) -> Vec<String> {
    waits(run, key).into_iter().map(|f| f.0).collect()
}

/// Shows thread `ROOT` of C1.
pub fn open_thread(run: &Run) {
    run.core.send(Command::OpenThread {
        channel: "C1".into(),
        ts: ROOT.into(),
    });
}

async fn uploaded(run: &Run, key: &str, n: usize) {
    run.until(|v| uploaded_all(&v.pending_files.get(key).cloned(), n))
        .await;
}

pub async fn attached(run: &Run, cache: &Cache, key: &str, names: &[&str]) {
    let at = cache.0.path();
    run.attach(key, names.iter().map(|n| write(at, n, b"abc")).collect());
    uploaded(run, key, names.len()).await;
}

pub fn id_of(run: &Run, key: &str, at: usize) -> u64 {
    run.strip(key).unwrap().files[at].local_id
}

/// The rows of `unsent` and of `outbox` that hold files.
pub fn held(cache: &Cache) -> (Vec<String>, usize) {
    let store = cache.open();
    let mut names: Vec<String> = store.unsent().unwrap().into_iter().map(|r| r.0).collect();
    names.retain(|n| n.starts_with("files:"));
    names.sort();
    let rows = store.outbox().unwrap();
    let sending = rows.iter().filter(|(_, m)| m.files && m.rich.is_some());
    (names, sending.count())
}

fn toast(run: &Run) -> Option<String> {
    run.core.view().toast.as_ref().map(|t| t.text.clone())
}

/// "report" as a draft holds it.
fn report() -> String {
    Doc::from_draft("report").to_draft()
}

fn gated() -> Fake {
    Fake {
        gate: Some(Arc::new(Semaphore::new(0))),
        ..Fake::default()
    }
}

#[tokio::test(start_paused = true)]
async fn name_description_and_order_come_back_and_nothing_is_sent() {
    let cache = new_cache();
    let thread = composer_key("C1", Some(ROOT));
    let run = cache.run(Fake::default()).await;
    attached(&run, &cache, "C1", &["a.png", "b.txt", "c.txt"]).await;
    attached(&run, &cache, &thread, &["d.txt"]).await;
    let (a, c) = (id_of(&run, "C1", 0), id_of(&run, "C1", 2));
    run.core.send(Command::Files(FilesCommand::EditPending {
        local_id: a,
        title: "Beach".into(),
        description: "Two boats".into(),
    }));
    run.core.send(Command::Files(FilesCommand::MovePending {
        local_id: a,
        anchor: c,
        side: Side::After,
    }));
    run.settle().await;
    drop(run);

    let f = Fake::default();
    let (alts, completed) = (f.alts.clone(), f.completed.clone());
    let run = cache.run(f).await;
    open_thread(&run);
    uploaded(&run, "C1", 3).await;
    run.until(|_| alts.lock().unwrap().len() == 4).await;
    uploaded(&run, &thread, 1).await;
    let plain = |name: &str| (name.to_string(), None);
    let beach = ("Beach.png".to_string(), Some("Two boats".to_string()));
    assert_eq!(waits(&run, "C1"), [plain("b.txt"), plain("c.txt"), beach]);
    assert_eq!(titles(&run, &thread), ["d.txt"]);
    // Uploaded anew, with the description.
    let alts = alts.lock().unwrap().clone();
    assert_eq!(alts.len(), 4);
    assert_eq!(alts.iter().flatten().collect::<Vec<_>>(), ["Two boats"]);
    assert!(completed.lock().unwrap().is_empty());
    assert_eq!(toast(&run), None);
}

#[tokio::test(start_paused = true)]
async fn removing_or_sending_a_file_clears_it() {
    let cache = new_cache();
    let thread = composer_key("C1", Some(ROOT));
    let run = cache.run(Fake::default()).await;
    attached(&run, &cache, "C1", &["a.txt", "b.txt"]).await;
    attached(&run, &cache, &thread, &["c.txt"]).await;
    run.core.send(Command::RemovePending {
        key: "C1".into(),
        local_id: id_of(&run, "C1", 0),
    });
    run.core.send(Command::DiscardPending { key: thread });
    run.settle().await;
    drop(run);

    let run = cache.run(Fake::default()).await;
    uploaded(&run, "C1", 1).await;
    assert_eq!(titles(&run, "C1"), ["b.txt"]);
    assert_eq!(held(&cache), (vec!["files:C1".into()], 0));
    run.send(None, "");
    run.until(|v| v.pending_files.is_empty()).await;
    run.settle().await;
    assert_eq!(held(&cache), (vec![], 0));
}

#[tokio::test(start_paused = true)]
async fn files_gone_or_changed_are_named_once_and_the_rest_come_back() {
    let cache = new_cache();
    let run = cache.run(Fake::default()).await;
    let names = ["gone.txt", "longer.txt", "touched.txt", "same.txt"];
    attached(&run, &cache, "C1", &names).await;
    run.core.send(Command::AttachBytes {
        key: "C1".into(),
        name: Some("pasted.png".into()),
        bytes: b"abc".to_vec(),
        mime: "image/png".into(),
    });
    uploaded(&run, "C1", 5).await;
    drop(run);
    let at = cache.0.path();
    std::fs::remove_file(at.join("gone.txt")).unwrap();
    let touched = std::fs::File::options()
        .write(true)
        .open(at.join("touched.txt"))
        .unwrap();
    let time = std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
    touched.set_modified(time).unwrap();
    let longer = std::fs::File::options()
        .append(true)
        .open(at.join("longer.txt"))
        .unwrap();
    let was = longer.metadata().unwrap().modified().unwrap();
    std::io::Write::write_all(&mut &longer, b"d").unwrap();
    longer.set_modified(was).unwrap();
    drop((touched, longer));

    let run = cache.run(Fake::default()).await;
    run.until(|v| v.toast.is_some()).await;
    uploaded(&run, "C1", 1).await;
    assert_eq!(titles(&run, "C1"), ["same.txt"]);
    let v = run.core.view();
    let said = v.toast.as_ref().unwrap();
    assert_eq!(
        (said.text.as_str(), said.seq),
        ("Could not bring back pasted.png, gone.txt and 2 more", 1)
    );
    drop(run);

    let run = cache.run(Fake::default()).await;
    uploaded(&run, "C1", 1).await;
    assert_eq!(toast(&run), None, "said once");
}

#[tokio::test(start_paused = true)]
async fn a_quit_while_a_file_goes_up_uploads_it_again() {
    let cache = new_cache();
    let run = cache.run(gated()).await;
    run.attach("C1", vec![write(cache.0.path(), "a.txt", b"abc")]);
    run.until(|v| v.pending_files.contains_key("C1")).await;
    run.settle().await;
    drop(run);
    let f = Fake::default();
    let slots = f.slots.clone();
    let run = cache.run(f).await;
    uploaded(&run, "C1", 1).await;
    assert_eq!(*slots.lock().unwrap(), [("a.txt".to_string(), 3)]);
}

/// Files and text are in one place at every step, and never come back once Slack may have them.
#[tokio::test(start_paused = true)]
async fn a_quit_during_a_send_brings_the_files_back_only_before_it_is_posted() {
    for text in ["report", ""] {
        let cache = new_cache();
        let run = cache.run(gated()).await;
        run.attach("C1", vec![write(cache.0.path(), "a.txt", b"abc")]);
        run.until(|v| v.pending_files.contains_key("C1")).await;
        run.send(None, text);
        run.until(|v| v.pending_files["C1"].sending).await;
        run.settle().await;
        let with_text = match text {
            "" => (vec!["files:C1".to_string()], 0),
            _ => (vec![], 1),
        };
        assert_eq!(held(&cache), with_text, "{text:?}");
        drop(run);

        let f = Fake {
            complete_gate: Some(Arc::new(Semaphore::new(0))),
            ..Fake::default()
        };
        let completed = f.completed.clone();
        let run = cache.run(f).await;
        uploaded(&run, "C1", 1).await;
        run.settle().await;
        assert!(!run.strip("C1").unwrap().sending, "{text:?}");
        assert!(completed.lock().unwrap().is_empty(), "{text:?}");
        let draft = (!text.is_empty()).then(report);
        assert_eq!(cache.draft(), draft);
        assert!(cache.outbox().is_empty());

        run.send(None, text);
        run.until(|_| !completed.lock().unwrap().is_empty()).await;
        // One more attached now is not part of that message.
        run.attach("C1", vec![write(cache.0.path(), "next.txt", b"abc")]);
        run.settle().await;
        drop(run);
        let run = cache.run(Fake::default()).await;
        uploaded(&run, "C1", 1).await;
        assert_eq!(titles(&run, "C1"), ["next.txt"], "{text:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn the_files_of_a_refused_send_come_back() {
    for fail_upload in [false, true] {
        let cache = new_cache();
        let mut f = Fake {
            fail_complete: true,
            ..Fake::default()
        };
        if fail_upload {
            f.fail_always.insert("a.txt".into());
        }
        let run = cache.run(f).await;
        run.attach("C1", vec![write(cache.0.path(), "a.txt", b"abc")]);
        run.send(None, "report");
        run.until(|v| v.composer_restores.len() == 1).await;
        run.settle().await;
        assert_eq!(held(&cache), (vec!["files:C1".into()], 0));
        drop(run);
        let run = cache.run(Fake::default()).await;
        uploaded(&run, "C1", 1).await;
        assert_eq!(cache.draft(), Some(report()));
    }
}

/// A Send pressed before the disk was looked at.
#[tokio::test(start_paused = true)]
async fn a_send_with_a_file_that_is_gone_gives_its_text_back() {
    let cache = new_cache();
    let run = cache.run(Fake::default()).await;
    attached(&run, &cache, "C1", &["a.txt", "gone.txt"]).await;
    drop(run);
    std::fs::remove_file(cache.0.path().join("gone.txt")).unwrap();
    let f = Fake::default();
    let completed = f.completed.clone();
    let n = Arc::new(Notify::new());
    let wake = n.clone();
    let media = MediaOptions::default();
    let core = Core::start_in_runtime(cache.open(), f, chrono_tz::UTC, media, move || {
        wake.notify_one()
    });
    let run = Run { core, n };
    run.send(None, "report");
    run.until(|v| v.composer_restores.len() == 1 && v.toast.is_some())
        .await;
    run.settle().await;
    assert_eq!(
        toast(&run).as_deref(),
        Some("Could not bring back gone.txt")
    );
    assert!(completed.lock().unwrap().is_empty());
    assert_eq!(cache.draft(), Some(report()));
}

fn send_new(run: &Run, text: &str) {
    run.core.send(Command::OpenDmAndSendDoc {
        users: vec!["U1".into()],
        doc: Doc::from_mrkdwn(text),
    });
}

#[tokio::test(start_paused = true)]
async fn the_new_message_panes_files_come_back_in_the_pane() {
    let cache = new_cache();
    let run = cache.run(Fake::default()).await;
    attached(&run, &cache, NEW, &["a.txt"]).await;
    drop(run);

    // The pane opens for them, and a quit while its Send opens the conversation keeps all.
    let f = Fake {
        open_gate: Some(Arc::new(Semaphore::new(0))),
        ..Fake::default()
    };
    let run = cache.run(f).await;
    uploaded(&run, NEW, 1).await;
    assert!(run.core.view().new_message_kept.is_some());
    send_new(&run, "hello");
    run.settle().await;
    drop(run);

    let run = cache.run(Fake::default()).await;
    uploaded(&run, NEW, 1).await;
    let v = run.core.view();
    let kept = v.new_message_kept.as_ref().unwrap();
    assert_eq!(kept.doc, Doc::from_mrkdwn("hello"));
    run.core.send(Command::DiscardPending { key: NEW.into() });
    run.settle().await;
    assert_eq!(held(&cache), (vec![], 0));
}

/// The pane's files go along to the conversation: with the text into the outbox, else to the
/// files waiting there.
#[tokio::test(start_paused = true)]
async fn the_panes_files_move_with_its_send() {
    for (text, there) in [("hello", false), ("", false), ("hello", true)] {
        let cache = new_cache();
        let run = cache.run(gated()).await;
        if there {
            run.attach("D9", vec![write(cache.0.path(), "old.txt", b"abc")]);
        }
        run.attach(NEW, vec![write(cache.0.path(), "a.txt", b"abc")]);
        run.settle().await;
        send_new(&run, text);
        run.until(|v| v.new_message.is_some()).await;
        run.settle().await;
        let want = match (text, there) {
            ("hello", false) => (vec![], 1),
            _ => (vec!["files:D9".to_string()], 0),
        };
        assert_eq!(held(&cache), want, "{text:?} {there}");
        drop(run);
        let run = cache.run(Fake::default()).await;
        uploaded(&run, "D9", 1 + usize::from(there)).await;
        assert!(run.strip(NEW).is_none());
    }
}

/// Files beside a recording whose upload fails stay kept, and go once it is sent.
#[tokio::test(start_paused = true)]
async fn files_sent_with_a_recording_are_kept_until_it_is_posted() {
    use super::recording::{ID, NAME, recording};
    for fail in [true, false] {
        let cache = new_cache();
        let mut f = Fake::default();
        if fail {
            f.fail_always.insert(NAME.into());
        }
        let run = cache.run(f).await;
        attached(&run, &cache, "C1", &["a.txt"]).await;
        run.record(ID, "C1", &recording(cache.0.path()), "report", false);
        assert_eq!(run.outcome(0).await.result.is_err(), fail);
        run.settle().await;
        let want = if fail {
            vec!["files:C1".into()]
        } else {
            vec![]
        };
        assert_eq!(held(&cache), (want, 0), "{fail}");
    }
}

pub struct NoSessions;

impl slack_auth::SessionStore for NoSessions {
    fn save(&self, _: &slack_auth::StoredSession) -> slack_auth::Result<()> {
        Ok(())
    }
    fn load_all(&self) -> slack_auth::Result<Vec<slack_auth::StoredSession>> {
        Ok(Vec::new())
    }
    fn delete(&self, _: &str) -> slack_auth::Result<()> {
        Ok(())
    }
    fn team_ids(&self) -> slack_auth::Result<Vec<String>> {
        Ok(vec!["T1".into(), "T2".into()])
    }
}

/// Each workspace has its own file; a sign-out deletes that one with the files' paths.
#[tokio::test]
async fn workspaces_keep_their_files_apart_and_a_sign_out_forgets_them() {
    let (_tmp, dir) = scratch();
    let cache = |team: &str| dir.join(format!("cache-{team}.sqlite"));
    // On a runtime of their own: its end drops these runs' tasks, which hold the cache files
    // open. Windows cannot delete an open file.
    let setup = async {
        for (team, name) in [("T1", "one.txt"), ("T2", "two.txt")] {
            let store = with_workspace(Store::open(&cache(team)).unwrap());
            let run = Run::start_on(store, Fake::default(), MediaOptions::default()).await;
            run.attach("C1", vec![write(&dir, name, b"abc")]);
            uploaded(&run, "C1", 1).await;
            run.settle().await;
        }
    };
    std::thread::scope(|s| {
        let own = || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build();
            rt.unwrap().block_on(setup);
        };
        s.spawn(own).join().unwrap();
    });
    let start = |team: &str| {
        let n = Arc::new(Notify::new());
        let wake = n.clone();
        let core = Core::launch_team(
            dir.clone(),
            team.into(),
            NoSessions,
            chrono_tz::UTC,
            None::<PathBuf>,
            Default::default(),
            move || wake.notify_one(),
        );
        Run { core, n }
    };
    let (one, two) = (start("T1"), start("T2"));
    for (run, name) in [(&one, "one.txt"), (&two, "two.txt")] {
        run.until(|v| v.status == Status::NoSession).await;
        assert_eq!(titles(run, "C1"), [name]);
    }
    one.core.send(Command::SignOut);
    one.until(|v| v.status == Status::SignedOut { by_user: true })
        .await;
    assert!(!cache("T1").exists() && cache("T2").exists());
    assert_eq!(titles(&two, "C1"), ["two.txt"]);
}

#[tokio::test]
async fn the_demo_writes_no_file_for_them() {
    let (_tmp, dir) = scratch();
    let (_files, at) = scratch();
    let n = Arc::new(Notify::new());
    let wake = n.clone();
    let source = Source::Demo {
        live: false,
        workspace: DemoWorkspace::Main,
    };
    let data = dir.clone();
    let core = Core::start(
        data,
        source,
        chrono_tz::UTC,
        None::<PathBuf>,
        Default::default(),
        move || wake.notify_one(),
    );
    let run = Run { core, n };
    let open = run.core.view().selected.clone().unwrap();
    run.attach(&open, vec![write(&at, "a.txt", b"abc")]);
    run.until(|v| v.pending_files.contains_key(&open)).await;
    run.core.flush_drafts();
    let left = |d: &Path| std::fs::read_dir(d).unwrap().count();
    assert_eq!((left(&dir), left(&at)), (0, 1));
}
