//! The downloaded state: opening, a missing file, a restart. Nothing is launched.

use crate::media_support::*;
use slack_core::FilesCommand;

type Log = Arc<Mutex<Vec<(OpenAction, PathBuf)>>>;

/// An opener that records instead of launching.
fn recorder() -> (Opener, Log) {
    let log = Log::default();
    let l = log.clone();
    (
        Opener::new(move |a, p| {
            l.lock().unwrap().push((a, p.to_path_buf()));
            true
        }),
        log,
    )
}

/// The opener runs on a blocking thread and publishes nothing: poll.
async fn wait_len(log: &Log, n: usize) {
    for _ in 0..500 {
        if log.lock().unwrap().len() == n {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("opener calls: {:?}", log.lock().unwrap());
}

const URL: &str = "https://files.slack.com/f.pdf";

fn fake() -> Fake {
    Fake {
        media: [(URL.to_string(), (b"%PDF".to_vec(), None))].into(),
        files: vec![File {
            id: "F1".into(),
            name: Some("report.pdf".into()),
            mimetype: Some("application/pdf".into()),
            url_private_download: Some(URL.into()),
            ..File::default()
        }],
        ..Fake::default()
    }
}

fn opts(dir: &Path, opener: Opener) -> MediaOptions {
    MediaOptions {
        downloads: Some(dir.to_path_buf()).into(),
        opener,
        ..MediaOptions::default()
    }
}

async fn open_channel(run: &Run) {
    run.core.send(Command::OpenChannel("C1".into()));
    run.until(|_, v| v.messages.len() == 1).await;
}

/// Downloads F1 and waits for `Done`.
async fn download(run: &Run) {
    run.core.send(Command::Files(FilesCommand::Download {
        channel: "C1".into(),
        ts: TS.into(),
        file_id: "F1".into(),
    }));
    run.until(|_, v| v.downloads.get("F1") == Some(&DownloadState::Done))
        .await;
}

fn open_cmd(reveal: bool) -> Command {
    Command::Files(FilesCommand::OpenDownload {
        file_id: "F1".into(),
        reveal,
    })
}

/// The stored downloads are looked at beside the start: waits for `id`.
async fn restored(run: &Run, id: &str) {
    run.until(|_, v| v.downloads.get(id) == Some(&DownloadState::Done))
        .await;
}

fn done(run: &Run) -> bool {
    run.core.view().downloads.get("F1") == Some(&DownloadState::Done)
}

#[tokio::test]
async fn open_and_reveal_run_on_the_downloaded_file() {
    let (_tmp, dir) = scratch();
    let (opener, log) = recorder();
    let run = Run::start(fake(), opts(&dir, opener)).await;
    open_channel(&run).await;
    download(&run).await;
    run.core.send(open_cmd(false));
    // Each runs on a thread of its own: the second must not overtake the first.
    wait_len(&log, 1).await;
    run.core.send(open_cmd(true));
    wait_len(&log, 2).await;
    let want = dir.join("report.pdf");
    assert_eq!(
        *log.lock().unwrap(),
        [(OpenAction::Open, want.clone()), (OpenAction::Reveal, want)]
    );
}

#[tokio::test]
async fn missing_file_falls_back_to_download_and_downloads_again() {
    let (_tmp, dir) = scratch();
    let (opener, log) = recorder();
    let run = Run::start(fake(), opts(&dir, opener)).await;
    open_channel(&run).await;
    download(&run).await;
    std::fs::remove_file(dir.join("report.pdf")).unwrap();
    run.core.send(open_cmd(false));
    run.until(|_, v| !v.downloads.contains_key("F1")).await;
    assert!(log.lock().unwrap().is_empty());
    // Downloaded again: a fresh file, openable.
    download(&run).await;
    assert!(dir.join("report.pdf").exists());
    run.core.send(open_cmd(false));
    wait_len(&log, 1).await;
}

#[tokio::test]
async fn downloaded_state_survives_restart_while_the_file_exists() {
    let (_tmp, dir) = scratch();
    let db = dir.join("cache.db");
    let dl = dir.join("dl");
    std::fs::create_dir_all(&dl).unwrap();
    let start = || async {
        let s = Store::open(&db).unwrap();
        s.put_workspace(&WorkspaceRecord {
            team_id: "T1".into(),
            team_name: "Acme".into(),
            team_url: "https://acme.slack.com/".into(),
            self_user_id: ME.into(),
            icon_url: None,
        })
        .unwrap();
        Run::start_on(s, fake(), opts(&dl, Opener::new(|_, _| true))).await
    };
    let run = start().await;
    open_channel(&run).await;
    download(&run).await;
    drop(run);
    let run = start().await;
    restored(&run, "F1").await;
    drop(run);
    // A second saved file says when the restore is in.
    std::fs::write(dl.join("other"), b"x").unwrap();
    let other = dl.join("other");
    Store::open(&db)
        .unwrap()
        .put_download("F2", other.to_str().unwrap())
        .unwrap();
    std::fs::remove_file(dl.join("report.pdf")).unwrap();
    let run = start().await;
    restored(&run, "F2").await;
    assert!(!done(&run), "the file is gone: Download again");
}

#[tokio::test]
async fn a_file_from_an_earlier_folder_still_opens() {
    let (_tmp, root) = scratch();
    let (old, new) = (root.join("old"), root.join("new"));
    std::fs::create_dir_all(&old).unwrap();
    std::fs::create_dir_all(&new).unwrap();
    let folder = DownloadFolder::new(Some(old.clone()));
    let (opener, log) = recorder();
    let media = MediaOptions {
        downloads: folder.clone(),
        opener,
        ..MediaOptions::default()
    };
    let run = Run::start(fake(), media).await;
    open_channel(&run).await;
    download(&run).await;
    folder.set_chosen(Some(new));
    run.core.send(open_cmd(false));
    wait_len(&log, 1).await;
    assert_eq!(log.lock().unwrap()[0].1, old.join("report.pdf"));
    assert!(done(&run));
}

/// A core whose cache says F1 was saved at `path` (a file then), after `change` to the disk
/// F1 is opened: the card offers Download again and nothing is launched. Returns whether the
/// stored row stayed.
async fn not_opened(dir: &Path, path: &Path, change: impl FnOnce()) -> bool {
    let db = dir.join("cache.db");
    let s = Store::open(&db).unwrap();
    s.put_download("F1", path.to_str().unwrap()).unwrap();
    let (opener, log) = recorder();
    let run = Run::start_on(s, Fake::default(), opts(dir, opener)).await;
    restored(&run, "F1").await;
    change();
    run.core.send(open_cmd(false));
    run.until(|_, v| !v.downloads.contains_key("F1")).await;
    assert!(log.lock().unwrap().is_empty());
    drop(run);
    !Store::open(&db).unwrap().downloads().unwrap().is_empty()
}

#[tokio::test]
async fn a_relative_path_is_refused() {
    let (_tmp, dir) = scratch();
    // A file relative to where the tests run.
    let kept = not_opened(&dir, Path::new("Cargo.toml"), || {}).await;
    assert!(!kept);
}

#[tokio::test]
async fn a_folder_at_the_stored_path_is_refused() {
    let (_tmp, dir) = scratch();
    let file = dir.join("report.pdf");
    std::fs::write(&file, b"x").unwrap();
    let kept = not_opened(&dir, &file, || {
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
    })
    .await;
    assert!(!kept);
}

#[cfg(unix)]
#[tokio::test]
async fn a_link_at_the_stored_path_is_refused() {
    let (_tmp, dir) = scratch();
    let (file, other) = (dir.join("report.pdf"), dir.join("secret.txt"));
    std::fs::write(&file, b"x").unwrap();
    std::fs::write(&other, b"x").unwrap();
    let kept = not_opened(&dir, &file, || {
        std::fs::remove_file(&file).unwrap();
        std::os::unix::fs::symlink(&other, &file).unwrap();
    })
    .await;
    assert!(!kept);
}

#[tokio::test]
async fn a_file_whose_folder_is_gone_keeps_its_row() {
    let (_tmp, dir) = scratch();
    let drive = dir.join("drive");
    std::fs::create_dir(&drive).unwrap();
    let file = drive.join("report.pdf");
    std::fs::write(&file, b"x").unwrap();
    let kept = not_opened(&dir, &file, || std::fs::remove_dir_all(&drive).unwrap()).await;
    assert!(kept, "the drive may come back");
}

const NO_FOLDER: &str = "Couldn't open the downloads folder";

#[tokio::test]
async fn the_downloads_folder_is_the_one_downloads_go_to() {
    let (_tmp, dir) = scratch();
    let (opener, log) = recorder();
    let opts = opts(&dir, opener);
    let folder = opts.downloads.clone();
    let chosen = dir.join("chosen");
    std::fs::create_dir(&chosen).unwrap();
    folder.set_chosen(Some(chosen.clone()));
    let run = Run::start(fake(), opts).await;
    run.core
        .send(Command::Files(FilesCommand::OpenDownloadsFolder));
    wait_len(&log, 1).await;
    // A chosen folder that cannot be used: the files go to the default one.
    folder.set_chosen(Some(dir.join("gone")));
    run.core
        .send(Command::Files(FilesCommand::OpenDownloadsFolder));
    wait_len(&log, 2).await;
    assert_eq!(
        *log.lock().unwrap(),
        [(OpenAction::Open, chosen), (OpenAction::Open, dir.clone())]
    );
}

#[tokio::test]
async fn a_downloads_folder_that_cannot_open_says_so() {
    let (_tmp, dir) = scratch();
    let (opener, log) = recorder();
    let run = Run::start(fake(), opts(&dir.join("never-made"), opener)).await;
    run.core
        .send(Command::Files(FilesCommand::OpenDownloadsFolder));
    run.until(|_, v| v.toast.as_ref().is_some_and(|t| t.text == NO_FOLDER))
        .await;
    assert!(log.lock().unwrap().is_empty());
    // The system's tool did not start.
    let refused = Opener::new(|_, _| false);
    let run = Run::start(fake(), opts(&dir, refused)).await;
    run.core
        .send(Command::Files(FilesCommand::OpenDownloadsFolder));
    run.until(|_, v| v.toast.as_ref().is_some_and(|t| t.text == NO_FOLDER))
        .await;
}
