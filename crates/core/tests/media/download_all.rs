//! "Download all" of one message against a fake source. No network.

use crate::media_support::*;
use slack_core::FilesCommand;

fn url(id: &str) -> String {
    format!("https://files.slack.com/files-pri/T1-{id}/download/{id}")
}

fn file(id: &str, name: &str) -> File {
    File {
        id: id.into(),
        name: Some(name.into()),
        mimetype: Some("application/pdf".into()),
        url_private_download: Some(url(id)),
        ..File::default()
    }
}

/// A source with these files, all served but those named in `missing`.
fn fake(files: &[(&str, &str)], missing: &[&str]) -> Fake {
    Fake {
        media: files
            .iter()
            .filter(|(id, _)| !missing.contains(id))
            .map(|(id, _)| (url(id), (id.as_bytes().to_vec(), None)))
            .collect(),
        files: files.iter().map(|(id, name)| file(id, name)).collect(),
        ..Fake::default()
    }
}

async fn on_channel(f: Fake, dir: &Path) -> Run {
    let media = MediaOptions {
        downloads: Some(dir.to_path_buf()).into(),
        ..MediaOptions::default()
    };
    let run = Run::start(f, media).await;
    run.core.send(Command::OpenChannel("C1".into()));
    run.until(|_, v| v.messages.len() == 1).await;
    run
}

fn download_all(core: &Core) {
    core.send(Command::Files(FilesCommand::DownloadAll {
        channel: "C1".into(),
        ts: TS.into(),
    }));
}

fn download(core: &Core, id: &str) {
    core.send(Command::Files(FilesCommand::Download {
        channel: "C1".into(),
        ts: TS.into(),
        file_id: id.into(),
    }));
}

/// The item of the message as a view draws it: `None` hidden, else whether it can be pressed.
fn offered(v: &ViewState) -> Option<bool> {
    v.download_all("C1", &v.messages[0])
}

async fn toast_of(run: &Run) -> String {
    run.until(|_, v| v.toast.is_some()).await;
    run.core.view().toast.as_ref().unwrap().text.clone()
}

async fn done(run: &Run, id: &str) {
    run.until(|_, v| v.downloads.get(id) == Some(&DownloadState::Done))
        .await;
}

fn names(dir: &Path) -> Vec<String> {
    let mut n: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    n.sort();
    n
}

fn fetched(calls: &Mutex<Vec<String>>, id: &str) -> usize {
    calls
        .lock()
        .unwrap()
        .iter()
        .filter(|u| **u == url(id))
        .count()
}

#[tokio::test]
async fn a_batch_saves_every_file_and_says_so_once() {
    let (_tmp, dir) = scratch();
    let f = fake(&[("F1", "a.pdf"), ("F2", "b.pdf"), ("F3", "c.pdf")], &[]);
    let run = on_channel(f, &dir).await;
    let v = run.core.view();
    assert_eq!(offered(&v), Some(true));
    let mut sending = (*v.messages[0]).clone();
    sending.send_state = SendState::Pending;
    assert_eq!(v.download_all("C1", &sending), None);
    download_all(&run.core);
    assert_eq!(toast_of(&run).await, "3 files saved");
    assert_eq!(names(&dir), ["a.pdf", "b.pdf", "c.pdf"]);
    let v = run.core.view();
    assert!(v.downloads.values().all(|s| *s == DownloadState::Done));
    assert_eq!(v.toast.as_ref().unwrap().seq, 1, "no toast per file");
    assert_eq!(offered(&v), Some(false), "all saved");
}

#[tokio::test]
async fn two_files_of_one_name_do_not_clash() {
    let (_tmp, dir) = scratch();
    let f = fake(&[("F1", "plan.pdf"), ("F2", "plan.pdf")], &[]);
    let run = on_channel(f, &dir).await;
    download_all(&run.core);
    assert_eq!(toast_of(&run).await, "2 files saved");
    assert_eq!(names(&dir), ["plan (1).pdf", "plan.pdf"]);
    assert_eq!(std::fs::read(dir.join("plan.pdf")).unwrap(), b"F1");
    assert_eq!(std::fs::read(dir.join("plan (1).pdf")).unwrap(), b"F2");
}

#[tokio::test]
async fn a_failed_file_is_named_and_the_rest_are_saved() {
    let (_tmp, dir) = scratch();
    let f = fake(
        &[("F1", "a.pdf"), ("F2", "plan.pdf"), ("F3", "c.pdf")],
        &["F2"],
    );
    let run = on_channel(f, &dir).await;
    download_all(&run.core);
    assert_eq!(
        toast_of(&run).await,
        "2 files saved. Could not save plan.pdf"
    );
    assert_eq!(names(&dir), ["a.pdf", "c.pdf"]);
    let v = run.core.view();
    assert_eq!(v.downloads["F2"], DownloadState::Failed);
    assert_eq!(offered(&v), Some(true), "the failed one can be tried again");
}

#[tokio::test]
async fn a_saved_file_is_not_saved_twice() {
    let (_tmp, dir) = scratch();
    let f = fake(&[("F1", "a.pdf"), ("F2", "b.pdf")], &[]);
    let calls = f.calls.clone();
    let run = on_channel(f, &dir).await;
    download(&run.core, "F1");
    done(&run, "F1").await;
    download_all(&run.core);
    assert_eq!(toast_of(&run).await, "1 file saved");
    assert_eq!(names(&dir), ["a.pdf", "b.pdf"]);
    assert_eq!(fetched(&calls, "F1"), 1);
}

#[tokio::test]
async fn a_saved_file_gone_from_disk_is_saved_again() {
    let (_tmp, dir) = scratch();
    let f = fake(&[("F1", "a.pdf"), ("F2", "b.pdf")], &[]);
    let run = on_channel(f, &dir).await;
    download(&run.core, "F1");
    done(&run, "F1").await;
    std::fs::remove_file(dir.join("a.pdf")).unwrap();
    download_all(&run.core);
    assert_eq!(toast_of(&run).await, "2 files saved");
    assert_eq!(names(&dir), ["a.pdf", "b.pdf"]);
}

#[tokio::test]
async fn a_running_download_is_waited_for() {
    let (_tmp, dir) = scratch();
    let gate = Arc::new(Semaphore::new(0));
    let mut f = fake(&[("F1", "a.pdf"), ("F2", "b.pdf")], &[]);
    f.gate = Some(gate.clone());
    let calls = f.calls.clone();
    let run = on_channel(f, &dir).await;
    download(&run.core, "F1");
    run.until(|_, v| v.downloads.get("F1") == Some(&DownloadState::Running))
        .await;
    download_all(&run.core);
    run.until(|_, v| offered(v) == Some(false)).await;
    // A second press while it runs starts nothing.
    download_all(&run.core);
    gate.add_permits(10);
    assert_eq!(toast_of(&run).await, "2 files saved");
    assert_eq!(names(&dir), ["a.pdf", "b.pdf"]);
    assert_eq!(fetched(&calls, "F1"), 1);
    assert_eq!(fetched(&calls, "F2"), 1);
}

#[tokio::test]
async fn a_batch_runs_on_in_no_other_workspace_and_stops_on_sign_out() {
    let (_tmp, dir) = scratch();
    let gate = Arc::new(Semaphore::new(0));
    let mut f = fake(&[("F1", "a.pdf"), ("F2", "b.pdf")], &[]);
    f.gate = Some(gate.clone());
    let calls = f.calls.clone();
    let run = on_channel(f, &dir).await;
    let (_tmp2, other_dir) = scratch();
    let other = on_channel(fake(&[("F9", "z.pdf")], &[]), &other_dir).await;
    download_all(&run.core);
    run.until(|_, v| v.downloads.get("F1") == Some(&DownloadState::Running))
        .await;
    run.core.send(Command::SignOut);
    run.until(|_, v| matches!(v.status, Status::SignedOut { .. }))
        .await;
    gate.add_permits(10);
    // The running file lands; the batch then ends without going on.
    while !dir.join("a.pdf").exists() {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(fetched(&calls, "F2"), 0);
    assert!(run.core.view().toast.is_none());
    assert!(other.core.view().toast.is_none());
    assert!(names(&other_dir).is_empty());
}
