//! The downloaded state: opening, a missing file, a restart. Nothing is launched.

use crate::media_support::*;
use slack_core::FilesCommand;

type Log = Arc<Mutex<Vec<(OpenAction, PathBuf)>>>;

/// An opener that records instead of launching.
fn recorder() -> (Opener, Log) {
    let log = Log::default();
    let l = log.clone();
    (
        Opener::new(move |a, p| l.lock().unwrap().push((a, p.to_path_buf()))),
        log,
    )
}

/// The opener runs on the core thread and publishes nothing: poll.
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
        downloads_dir: Some(dir.to_path_buf()),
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

fn done(run: &Run) -> bool {
    run.core.view().downloads.get("F1") == Some(&DownloadState::Done)
}

#[tokio::test]
async fn open_and_reveal_run_on_the_downloaded_file() {
    let dir = temp_dir("open");
    let (opener, log) = recorder();
    let run = Run::start(fake(), opts(&dir, opener)).await;
    open_channel(&run).await;
    download(&run).await;
    run.core.send(open_cmd(false));
    run.core.send(open_cmd(true));
    wait_len(&log, 2).await;
    let want = dir.join("report.pdf");
    assert_eq!(
        *log.lock().unwrap(),
        [(OpenAction::Open, want.clone()), (OpenAction::Reveal, want)]
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn missing_file_falls_back_to_download_and_downloads_again() {
    let dir = temp_dir("open-missing");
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
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn downloaded_state_survives_restart_while_the_file_exists() {
    let dir = temp_dir("restart");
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
        Run::start_on(s, fake(), opts(&dl, Opener::new(|_, _| {}))).await
    };
    let run = start().await;
    open_channel(&run).await;
    download(&run).await;
    drop(run);
    let run = start().await;
    assert!(done(&run), "restored");
    drop(run);
    std::fs::remove_file(dl.join("report.pdf")).unwrap();
    let run = start().await;
    assert!(!done(&run), "the file is gone: Download again");
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn a_stored_path_outside_the_downloads_folder_is_never_opened() {
    let dir = temp_dir("outside");
    let dl = dir.join("dl");
    std::fs::create_dir_all(&dl).unwrap();
    let other = dir.join("secret.txt");
    std::fs::write(&other, b"x").unwrap();
    let s = store();
    s.put_download("F1", other.to_str().unwrap()).unwrap();
    let (opener, log) = recorder();
    let run = Run::start_on(s, Fake::default(), opts(&dl, opener)).await;
    assert!(done(&run));
    run.core.send(open_cmd(false));
    run.until(|_, v| !v.downloads.contains_key("F1")).await;
    assert!(log.lock().unwrap().is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}
