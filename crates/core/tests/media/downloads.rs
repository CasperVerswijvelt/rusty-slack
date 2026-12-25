//! Downloads to disk against a fake source. No network.

use crate::media_support::*;
use slack_core::FilesCommand;
use slack_store::{FileRecord, MessageRecord};

fn file(id: &str, name: &str, url: &str) -> File {
    File {
        id: id.into(),
        name: Some(name.into()),
        mimetype: Some("application/pdf".into()),
        url_private_download: Some(url.into()),
        ..File::default()
    }
}

async fn download(run: &Run, id: &str) -> DownloadState {
    run.core.send(Command::Files(FilesCommand::Download {
        channel: "C1".into(),
        ts: TS.into(),
        file_id: id.into(),
    }));
    run.until(|_, v| {
        matches!(
            v.downloads.get(id),
            Some(DownloadState::Done | DownloadState::Failed)
        )
    })
    .await;
    run.core.view().downloads[id].clone()
}

fn names(dir: &Path) -> Vec<String> {
    let mut n: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    n.sort();
    n
}

#[tokio::test]
async fn download_writes_to_given_dir() {
    let dir = temp_dir("downloads");
    std::fs::write(dir.join("report.pdf"), b"older").unwrap();
    let url = "https://files.slack.com/files-pri/T1-F1/download/report.pdf";
    let f = Fake {
        media: [(url.to_string(), (b"%PDF".to_vec(), None))].into(),
        files: vec![
            file("F1", "report.pdf", url),
            file("F2", "../../evil.pdf", "https://files.slack.com/login"),
        ],
        ..Fake::default()
    };
    let run = Run::start(
        f,
        MediaOptions {
            downloads: Some(dir.clone()).into(),
            ..MediaOptions::default()
        },
    )
    .await;
    run.core.send(Command::OpenChannel("C1".into()));
    run.until(|_, v| v.messages.len() == 1).await;

    assert_eq!(download(&run, "F1").await, DownloadState::Done);
    assert_eq!(std::fs::read(dir.join("report (1).pdf")).unwrap(), b"%PDF");
    assert_eq!(std::fs::read(dir.join("report.pdf")).unwrap(), b"older");
    // Unknown fetch: failed, nothing left behind.
    assert_eq!(download(&run, "F2").await, DownloadState::Failed);
    // Not on a loaded message.
    assert_eq!(download(&run, "F9").await, DownloadState::Failed);
    assert_eq!(names(&dir), ["report (1).pdf", "report.pdf"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn download_finds_stored_message() {
    let dir = temp_dir("stored");
    let url = "https://files.slack.com/files-pri/T1-F1/download/notes.txt";
    let s = store();
    s.put_messages(
        "C1",
        &[MessageRecord {
            channel: "C1".into(),
            ts: TS.into(),
            user: Some(ME.into()),
            text: "cached".into(),
            edited: false,
            reply_count: 0,
            subtype: None,
            author_name: None,
            bot_id: None,
            app_id: None,
            bot: None,
            thread_ts: None,
            latest_reply: None,
            reactions: vec![],
            attachments: vec![],
            blocks: vec![],
            pinned_to: vec![],
            rich_text: Vec::new(),
            files: vec![FileRecord {
                id: "F1".into(),
                name: Some("notes.txt".into()),
                mimetype: Some("text/plain".into()),
                url_private_download: Some(url.into()),
                ..FileRecord::default()
            }],
        }],
    )
    .unwrap();
    let f = Fake {
        media: [(url.to_string(), (b"notes".to_vec(), None))].into(),
        ..Fake::default()
    };
    let run = Run::start_on(
        s,
        f,
        MediaOptions {
            downloads: Some(dir.clone()).into(),
            ..MediaOptions::default()
        },
    )
    .await;
    // The conversation is not open: the file is found in the cache.
    assert_eq!(download(&run, "F1").await, DownloadState::Done);
    assert_eq!(std::fs::read(dir.join("notes.txt")).unwrap(), b"notes");
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn media_arrival_keeps_message_rows() {
    let url = "https://files.slack.com/a.png";
    let f = Fake {
        media: [png(url, b"img")].into(),
        files: vec![file("F1", "f.pdf", url)],
        ..Fake::default()
    };
    let run = Run::start(f, MediaOptions::default()).await;
    run.core.send(Command::OpenChannel("C1".into()));
    run.until(|_, v| v.messages.len() == 1).await;
    let before = run.core.view().messages[0].clone();
    let g0 = run.core.media_generation();
    run.core.send(Command::LoadMedia(key(url)));
    assert!(matches!(run.settled(&key(url)).await, MediaState::Ready(_)));
    assert!(run.core.media_generation() > g0);
    assert!(Arc::ptr_eq(&before, &run.core.view().messages[0]));
}

#[tokio::test]
async fn download_without_dir_fails() {
    let url = "https://files.slack.com/f.pdf";
    let f = Fake {
        media: [(url.to_string(), (b"%PDF".to_vec(), None))].into(),
        files: vec![file("F1", "f.pdf", url)],
        ..Fake::default()
    };
    let run = Run::start(f, MediaOptions::default()).await;
    run.core.send(Command::OpenChannel("C1".into()));
    run.until(|_, v| v.messages.len() == 1).await;
    assert_eq!(download(&run, "F1").await, DownloadState::Failed);
}

#[tokio::test]
async fn download_rejects_login_page() {
    let dir = temp_dir("login-page");
    let url = "https://files.slack.com/f.pdf";
    let f = Fake {
        media: [(
            url.to_string(),
            (b"<html>".to_vec(), Some("text/html".into())),
        )]
        .into(),
        files: vec![file("F1", "f.pdf", url)],
        ..Fake::default()
    };
    let run = Run::start(
        f,
        MediaOptions {
            downloads: Some(dir.clone()).into(),
            ..MediaOptions::default()
        },
    )
    .await;
    run.core.send(Command::OpenChannel("C1".into()));
    run.until(|_, v| v.messages.len() == 1).await;
    assert_eq!(download(&run, "F1").await, DownloadState::Failed);
    assert!(names(&dir).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn demo_media_is_served_in_memory() {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let n = Arc::new(Notify::new());
        let notify = n.clone();
        let core =
            Core::start_demo_in_runtime(false, DemoWorkspace::Main, chrono_tz::UTC, move || {
                notify.notify_one()
            });
        let run = Run { core, n };
        for k in ["demo:avatar-1", "demo:image-wide", "demo:emoji-demo-dance"] {
            run.core.send(Command::LoadMedia(key(k)));
            assert!(
                matches!(run.settled(&key(k)).await, MediaState::Ready(_)),
                "{k}"
            );
        }
    });
}

#[test]
fn dropping_core_mid_download_removes_part_file() {
    let dir = temp_dir("drop-part");
    let url = "https://files.slack.com/f.pdf";
    let f = Fake {
        files: vec![file("F1", "f.pdf", url)],
        stall_download: true,
        ..Fake::default()
    };
    let core = Core::start_with(
        store(),
        f,
        chrono_tz::UTC,
        MediaOptions {
            downloads: Some(dir.clone()).into(),
            ..MediaOptions::default()
        },
        || {},
    );
    let wait = |ok: &dyn Fn() -> bool| {
        for _ in 0..1000 {
            if ok() {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("timed out; dir: {:?}", names(&dir));
    };
    wait(&|| matches!(core.view().status, Status::Ready));
    core.send(Command::OpenChannel("C1".into()));
    wait(&|| core.view().messages.len() == 1);
    core.send(Command::Files(FilesCommand::Download {
        channel: "C1".into(),
        ts: TS.into(),
        file_id: "F1".into(),
    }));
    wait(&|| !names(&dir).is_empty());
    assert!(names(&dir)[0].ends_with(".part"), "streaming into a part");
    drop(core);
    wait(&|| names(&dir).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// F1 and F2, both `report.pdf` on Slack.
fn two_files() -> Fake {
    let url = "https://files.slack.com/f.pdf";
    Fake {
        media: [(url.to_string(), (b"%PDF".to_vec(), None))].into(),
        files: vec![file("F1", "one.pdf", url), file("F2", "two.pdf", url)],
        ..Fake::default()
    }
}

/// A core saving to `folder`, on the channel with both files.
async fn saving_to(folder: &DownloadFolder) -> Run {
    let media = MediaOptions {
        downloads: folder.clone(),
        ..MediaOptions::default()
    };
    let run = Run::start(two_files(), media).await;
    run.core.send(Command::OpenChannel("C1".into()));
    run.until(|_, v| v.messages.len() == 1).await;
    run
}

/// A default and a chosen folder under a fresh temp dir; only the default exists.
fn folders(name: &str) -> (PathBuf, PathBuf, PathBuf) {
    let root = temp_dir(name);
    let (default, chosen) = (root.join("Downloads"), root.join("Chosen"));
    std::fs::create_dir_all(&default).unwrap();
    (root, default, chosen)
}

fn toast(run: &Run) -> Option<String> {
    run.core.view().toast.as_ref().map(|t| t.text.clone())
}

#[tokio::test]
async fn a_download_goes_to_the_chosen_folder() {
    let (root, default, chosen) = folders("chosen");
    std::fs::create_dir_all(&chosen).unwrap();
    let folder = DownloadFolder::new(Some(default.clone()));
    folder.set_chosen(Some(chosen.clone()));
    let run = saving_to(&folder).await;
    assert_eq!(download(&run, "F1").await, DownloadState::Done);
    // The writability probe leaves nothing behind.
    assert_eq!(names(&chosen), ["one.pdf"]);
    assert!(names(&default).is_empty());
    assert_eq!(toast(&run), None);
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn a_change_applies_to_the_next_download() {
    let (root, default, chosen) = folders("change");
    std::fs::create_dir_all(&chosen).unwrap();
    let folder = DownloadFolder::new(Some(default.clone()));
    let run = saving_to(&folder).await;
    assert_eq!(download(&run, "F1").await, DownloadState::Done);
    folder.set_chosen(Some(chosen.clone()));
    assert_eq!(download(&run, "F2").await, DownloadState::Done);
    assert_eq!(names(&default), ["one.pdf"]);
    assert_eq!(names(&chosen), ["two.pdf"]);
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn a_missing_chosen_folder_falls_back_and_says_so() {
    let (root, default, chosen) = folders("missing");
    let folder = DownloadFolder::new(Some(default.clone()));
    folder.set_chosen(Some(chosen.clone()));
    let run = saving_to(&folder).await;
    assert_eq!(download(&run, "F1").await, DownloadState::Done);
    assert_eq!(names(&default), ["one.pdf"]);
    assert!(!chosen.exists(), "never created");
    run.until(|_, v| v.toast.is_some()).await;
    let said = toast(&run).unwrap();
    assert!(
        said.contains("Chosen") && said.contains("Downloads"),
        "{said}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[cfg(unix)]
#[tokio::test]
async fn a_read_only_chosen_folder_falls_back() {
    use std::os::unix::fs::PermissionsExt;
    let (root, default, chosen) = folders("read-only");
    std::fs::create_dir_all(&chosen).unwrap();
    let mode = |m| std::fs::set_permissions(&chosen, std::fs::Permissions::from_mode(m)).unwrap();
    mode(0o500);
    // Root writes anywhere: nothing to check then.
    if std::fs::write(chosen.join("x"), b"").is_err() {
        let folder = DownloadFolder::new(Some(default.clone()));
        folder.set_chosen(Some(chosen.clone()));
        let run = saving_to(&folder).await;
        assert_eq!(download(&run, "F1").await, DownloadState::Done);
        assert_eq!(names(&default), ["one.pdf"]);
    }
    mode(0o700);
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn the_folder_is_used_again_when_it_is_back() {
    let (root, default, chosen) = folders("back");
    let folder = DownloadFolder::new(Some(default.clone()));
    folder.set_chosen(Some(chosen.clone()));
    let run = saving_to(&folder).await;
    assert_eq!(download(&run, "F1").await, DownloadState::Done);
    std::fs::create_dir_all(&chosen).unwrap();
    assert_eq!(download(&run, "F2").await, DownloadState::Done);
    assert_eq!(names(&default), ["one.pdf"]);
    assert_eq!(names(&chosen), ["two.pdf"]);
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn two_bad_folders_fail() {
    let root = temp_dir("both-bad");
    let folder = DownloadFolder::new(Some(root.join("Downloads")));
    folder.set_chosen(Some(root.join("Chosen")));
    let run = saving_to(&folder).await;
    assert_eq!(download(&run, "F1").await, DownloadState::Failed);
    assert_eq!(toast(&run), None);
    let _ = std::fs::remove_dir_all(&root);
}

/// With no folder at start, a pick makes Download work at once.
#[tokio::test]
async fn picking_a_folder_offers_downloads_at_once() {
    let folder = DownloadFolder::new(None);
    let run = saving_to(&folder).await;
    assert!(!run.core.view().can_download);
    folder.set_chosen(Some("/d/Work".into()));
    run.core.downloads_folder_changed();
    assert!(run.core.view().can_download);
}
