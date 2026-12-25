use super::*;
use slack_core::FilesCommand;

#[tokio::test(start_paused = true)]
async fn files_view_rows() {
    let r = start(vec![]).await;
    r.send(Command::OpenView(ViewKind::Files));
    let v = r
        .until(|v| {
            files(v).is_some_and(|f| f.len() == 2)
                && v.view.as_ref().unwrap().state == ViewStatus::Ready
        })
        .await;
    let f = files(&v).unwrap();
    assert_eq!(f[0].id, "F1");
    assert_eq!(f[0].name, "report.pdf");
    assert_eq!(f[0].kind_label, "PDF");
    assert_eq!(f[0].size_label, "1.2 MB");
    assert_eq!(f[0].sharer, "u1");
    assert_eq!(f[0].title, "#general");
    assert_eq!(f[0].date_label, "Nov 14th at 22:13");
    assert_eq!(f[1].kind_label, "PNG");
    assert_eq!(f[1].sharer, "u0");
    assert_eq!(f[1].title, "u1");
    assert_eq!(*r.s.files_calls.lock().unwrap(), [(1, 50)]);
}

#[tokio::test(start_paused = true)]
async fn download_view_file_uses_view_record() {
    let dir: PathBuf =
        std::env::temp_dir().join(format!("slack-core-later-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let r = start_with(
        Shared::default(),
        MediaOptions {
            downloads: Some(dir.clone()).into(),
            ..MediaOptions::default()
        },
    )
    .await;
    // Not in any view yet: nothing to download.
    r.send(Command::Files(FilesCommand::DownloadViewFile {
        id: "F1".into(),
    }));
    r.until(|v| v.downloads.get("F1") == Some(&DownloadState::Failed))
        .await;
    r.send(Command::OpenView(ViewKind::Files));
    r.until(|v| files(v).is_some_and(|f| f.len() == 2)).await;
    r.send(Command::Files(FilesCommand::DownloadViewFile {
        id: "F1".into(),
    }));
    r.until(|v| v.downloads.get("F1") == Some(&DownloadState::Done))
        .await;
    assert_eq!(*r.s.downloads.lock().unwrap(), [URL]);
    assert_eq!(std::fs::read(dir.join("report.pdf")).unwrap(), b"%PDF");
    let _ = std::fs::remove_dir_all(&dir);
}
