//! Files an earlier run left wait until their message box is open: nothing goes up unseen, and
//! the Drafts list has the ones no box shows.

use super::kept_files::{NoSessions, attached, held, id_of, new_cache, open_thread, titles};
use super::*;
use slack_core::arrange::Side;

const NEW: &str = NEW_MESSAGE_KEY;

type Slots = Arc<Mutex<Vec<(String, u64)>>>;

fn names(slots: &Slots) -> Vec<String> {
    let mut names: Vec<String> = slots.lock().unwrap().iter().map(|s| s.0.clone()).collect();
    // They go up side by side.
    names.sort();
    names
}

/// The key, the files and the time of each row of the Drafts list.
async fn drafts(run: &Run) -> Vec<(String, Option<String>, String)> {
    let kind = ViewKind::Drafts(DraftsTab::Drafts);
    run.core.send(Command::OpenView(kind));
    run.until(|v| v.view.as_ref().is_some_and(|d| d.kind == kind))
        .await;
    run.settle().await;
    let v = run.core.view();
    let rows = v.view.as_ref().unwrap().drafts().iter();
    rows.map(|r| (r.key.clone(), r.files_label(), r.time.clone()))
        .collect()
}

#[tokio::test(start_paused = true)]
async fn a_restored_file_goes_up_once_its_box_is_open() {
    let cache = new_cache();
    let thread = composer_key("C1", Some(ROOT));
    let run = cache.run(Fake::default()).await;
    attached(&run, &cache, &thread, &["a.txt", "b.txt"]).await;
    attached(&run, &cache, NEW, &["c.txt"]).await;
    drop(run);

    let f = Fake::default();
    let slots = f.slots.clone();
    let run = cache.run(f).await;
    run.settle().await;
    assert_eq!(names(&slots), [""; 0], "no box shows them");
    let strip = run.strip(&thread).unwrap();
    assert!(strip.can_send_files && strip.files[0].progress.is_none());
    let rows = drafts(&run).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (&rows[0].0, rows[0].1.as_deref()),
        (&thread, Some("2 files"))
    );
    assert_ne!(rows[0].2, "Jan 1st, 1970");

    open_thread(&run);
    run.until(|_| slots.lock().unwrap().len() == 2).await;
    run.core.send(Command::Files(FilesCommand::NewMessageShown));
    run.until(|_| slots.lock().unwrap().len() == 3).await;
    assert_eq!(names(&slots), ["a.txt", "b.txt", "c.txt"]);
}

/// Started in the background, no box is on screen until the window opens.
#[tokio::test(start_paused = true)]
async fn after_a_background_start_restored_files_wait_for_the_window() {
    let cache = new_cache();
    let run = cache.run(Fake::default()).await;
    attached(&run, &cache, "C1", &["a.txt"]).await;
    attached(&run, &cache, NEW, &["b.txt"]).await;
    drop(run);

    let f = Fake::default();
    let slots = f.slots.clone();
    let background = Prefs {
        no_window: true,
        ..Prefs::default()
    };
    let store = with_workspace(cache.open());
    let run = Run::start_as(store, f, MediaOptions::default(), background).await;
    run.core.send(Command::Files(FilesCommand::NewMessageShown));
    run.settle().await;
    assert_eq!(names(&slots), [""; 0], "no window");

    run.core.send(Command::Files(FilesCommand::WindowOpened));
    run.until(|_| slots.lock().unwrap().len() == 2).await;
    run.core.send(Command::Files(FilesCommand::WindowOpened));
    run.settle().await;
    assert_eq!(names(&slots), ["a.txt", "b.txt"], "once each");
}

#[tokio::test(start_paused = true)]
async fn a_restored_file_of_an_archived_channel_never_goes_up_and_can_be_removed() {
    let cache = new_cache();
    let run = cache.run(Fake::default()).await;
    attached(&run, &cache, "C1", &["a.txt"]).await;
    drop(run);

    let f = Fake {
        archived: true,
        ..Fake::default()
    };
    let slots = f.slots.clone();
    let run = cache.run(f).await;
    run.settle().await;
    let rows = drafts(&run).await;
    assert_eq!(rows[0].1.as_deref(), Some("1 file"));
    assert_eq!(names(&slots), [""; 0]);
    run.core.send(Command::DiscardPending { key: "C1".into() });
    assert!(drafts(&run).await.is_empty());
    assert_eq!(held(&cache), (vec![], 0));
}

#[tokio::test(start_paused = true)]
async fn a_send_starts_the_files_of_a_box_not_open() {
    let cache = new_cache();
    let thread = composer_key("C1", Some(ROOT));
    let run = cache.run(Fake::default()).await;
    attached(&run, &cache, &thread, &["a.txt"]).await;
    drop(run);
    let f = Fake::default();
    let completed = f.completed.clone();
    let run = cache.run(f).await;
    run.send(Some(ROOT), "report");
    run.until(|v| v.pending_files.is_empty()).await;
    assert_eq!(completed.lock().unwrap().len(), 1);
}

/// A new description uploads a file again, but not one that waits for its box.
#[tokio::test(start_paused = true)]
async fn an_edit_does_not_start_a_restored_file() {
    let cache = new_cache();
    let thread = composer_key("C1", Some(ROOT));
    let run = cache.run(Fake::default()).await;
    attached(&run, &cache, &thread, &["a.png"]).await;
    drop(run);
    let f = Fake::default();
    let (slots, alts) = (f.slots.clone(), f.alts.clone());
    let run = cache.run(f).await;
    run.core.send(Command::Files(FilesCommand::EditPending {
        local_id: id_of(&run, &thread, 0),
        title: "Beach".into(),
        description: "Two boats".into(),
    }));
    run.settle().await;
    assert_eq!(titles(&run, &thread), ["Beach.png"]);
    assert_eq!(names(&slots), [""; 0]);
    open_thread(&run);
    run.until(|_| slots.lock().unwrap().len() == 1).await;
    assert_eq!(*alts.lock().unwrap(), [Some("Two boats".to_string())]);
}

/// Without a session the tiles of restored files work, on screen and for the next start.
#[tokio::test]
async fn without_a_session_restored_files_are_edited_moved_and_removed() {
    let (_tmp, dir) = scratch();
    let open = || Store::open(&dir.join("cache-T1.sqlite")).unwrap();
    let run = Run::start_on(
        with_workspace(open()),
        Fake::default(),
        MediaOptions::default(),
    )
    .await;
    for (key, name) in [
        ("C1", "a.png"),
        ("C1", "b.txt"),
        ("C1", "c.txt"),
        (NEW, "d.txt"),
    ] {
        run.attach(key, vec![write(&dir, name, b"abc")]);
    }
    run.until(|v| v.pending_files.contains_key(NEW)).await;
    run.settle().await;
    drop(run);
    let n = Arc::new(Notify::new());
    let wake = n.clone();
    let core = Core::launch_team(
        dir.clone(),
        "T1".into(),
        NoSessions,
        chrono_tz::UTC,
        None::<PathBuf>,
        Default::default(),
        move || wake.notify_one(),
    );
    let run = Run::of(core, n);
    run.until(|v| v.status == Status::NoSession).await;
    let (a, b) = (id_of(&run, "C1", 0), id_of(&run, "C1", 1));
    let c = id_of(&run, "C1", 2);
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
    run.core.send(Command::RemovePending {
        key: "C1".into(),
        local_id: b,
    });
    run.until(|v| v.pending_files["C1"].files.len() == 2).await;
    assert_eq!(titles(&run, "C1"), ["c.txt", "Beach.png"]);
    let saved = open().unsent().unwrap();
    let row = &saved.iter().find(|r| r.0 == "files:C1").unwrap().1;
    assert!(row.contains("Two boats") && !row.contains("b.txt"), "{row}");

    run.core.send(Command::DiscardPending { key: NEW.into() });
    run.until(|v| !v.pending_files.contains_key(NEW)).await;
    let files = |r: &(String, String)| r.0.starts_with("files:");
    let left: Vec<_> = open().unsent().unwrap().into_iter().filter(files).collect();
    assert_eq!(left.len(), 1, "only the channel's");
    drop(run);
}
