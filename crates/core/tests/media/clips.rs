//! Clips loaded to disk against a fake source. No network.

use crate::media_support::*;
use slack_core::clip::clip_info;

const URL_A: &str = "https://files.slack.com/files-pri/T1-F1/a.mp4";
const URL_B: &str = "https://files.slack.com/files-pri/T1-F2/b.m4a";

fn clip(id: &str, mime: &str, url: &str) -> File {
    File {
        id: id.into(),
        mimetype: Some(mime.into()),
        url_private: Some(url.into()),
        ..File::default()
    }
}

fn clip_key(id: &str) -> ClipKey {
    ClipKey {
        channel: "C1".into(),
        ts: TS.into(),
        file_id: id.into(),
    }
}

/// F1 is a video at [`URL_A`], F2 a sound at [`URL_B`], both 4 bytes.
fn fake() -> Fake {
    Fake {
        media: [
            (URL_A.to_string(), (b"aaaa".to_vec(), None)),
            (URL_B.to_string(), (b"bbbb".to_vec(), None)),
        ]
        .into(),
        files: vec![
            clip("F1", "video/mp4", URL_A),
            clip("F2", "audio/mp4", URL_B),
        ],
        ..Fake::default()
    }
}

async fn start(f: Fake, dir: &Path, cap: u64) -> Run {
    let run = Run::start(
        f,
        MediaOptions {
            cache_dir: Some(dir.to_path_buf()),
            cache_cap_bytes: cap,
            ..MediaOptions::default()
        },
    )
    .await;
    run.core.send(Command::OpenChannel("C1".into()));
    run.until(|_, v| v.messages.len() == 1).await;
    run
}

/// The end of the load of clip `id`.
async fn ended(run: &Run, id: &str) -> ClipLoadState {
    let state = |v: &ViewState| {
        let load = v.clip_load.clone().filter(|l| l.key == clip_key(id));
        load.map(|l| l.state)
            .filter(|s| *s != ClipLoadState::Loading)
    };
    run.until(|_, v| state(v).is_some()).await;
    state(&run.core.view()).unwrap()
}

async fn load(run: &Run, id: &str) -> ClipLoadState {
    run.core.send(Command::LoadClip(clip_key(id)));
    ended(run, id).await
}

/// Every command sent so far was handled.
async fn handled(run: &Run, text: &str) {
    run.core.send(Command::ShowToast { text: text.into() });
    run.until(|_, v| v.toast.as_ref().is_some_and(|t| t.text == text))
        .await;
}

async fn cancel(run: &Run, id: &str) {
    run.core.send(Command::CancelClip(clip_key(id)));
    run.until(|_, v| v.clip_load.is_none()).await;
}

fn path(state: ClipLoadState) -> PathBuf {
    match state {
        ClipLoadState::Ready(path) => path,
        s => panic!("{s:?}"),
    }
}

fn names(dir: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(dir).into_iter().flatten();
    entries
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect()
}

#[tokio::test]
async fn load_clip_downloads_once_then_plays_from_disk() {
    let (_tmp, dir) = scratch();
    let f = fake();
    let calls = f.calls.clone();
    let run = start(f, &dir, 1000).await;
    let first = path(load(&run, "F1").await);
    assert_eq!(first.parent(), Some(dir.as_path()));
    assert_eq!(std::fs::read(&first).unwrap(), b"aaaa");
    assert_eq!(names(&dir).len(), 1, "no part left");
    cancel(&run, "F1").await;
    assert_eq!(path(load(&run, "F1").await), first);
    assert_eq!(calls.lock().unwrap().len(), 1, "played from disk");
    // Gone from disk, also while it is the ready clip: downloaded again.
    std::fs::remove_file(&first).unwrap();
    run.core.send(Command::LoadClip(clip_key("F1")));
    run.until(|_, _| first.exists()).await;
    assert_eq!(path(ended(&run, "F1").await), first);
    assert_eq!(calls.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn loading_another_clip_cancels_the_first() {
    let (_tmp, dir) = scratch();
    let mut f = fake();
    let stalled = Arc::new(Notify::new());
    f.stall_urls = vec![URL_A.into()];
    f.stalled = stalled.clone();
    let run = start(f, &dir, 1000).await;
    run.core.send(Command::LoadClip(clip_key("F1")));
    stalled.notified().await;
    assert_eq!(names(&dir).len(), 1);
    let load = run.core.view().clip_load.clone().unwrap();
    assert_eq!(load.state, ClipLoadState::Loading);
    // Asked again, it goes on.
    run.core.send(Command::LoadClip(clip_key("F1")));
    handled(&run, "same").await;
    assert_eq!(names(&dir).len(), 1);

    let second = path(self::load(&run, "F2").await);
    assert_eq!(second.extension(), Some("m4a".as_ref()));
    // A late cancel of the first leaves the second alone.
    run.core.send(Command::CancelClip(clip_key("F1")));
    handled(&run, "late").await;
    let shown = run.core.view().clip_load.clone().unwrap();
    assert_eq!(shown.key, clip_key("F2"));
    let only = second.file_name().unwrap().to_str().unwrap();
    assert_eq!(names(&dir), [only], "the first left no part");
}

#[tokio::test]
async fn cancel_removes_the_part_file() {
    let (_tmp, dir) = scratch();
    let mut f = fake();
    let stalled = Arc::new(Notify::new());
    f.stall_urls = vec![URL_A.into()];
    f.stalled = stalled.clone();
    let run = start(f, &dir, 1000).await;
    run.core.send(Command::LoadClip(clip_key("F1")));
    stalled.notified().await;
    let part = names(&dir);
    assert!(part[0].ends_with(".part"));
    cancel(&run, "F1").await;
    handled(&run, "cancelled").await;
    assert!(names(&dir).is_empty(), "{:?}", names(&dir));
    // Played again right after: another part.
    run.core.send(Command::LoadClip(clip_key("F1")));
    stalled.notified().await;
    assert_eq!(names(&dir).len(), 1);
    assert_ne!(names(&dir), part);
}

#[tokio::test]
async fn clip_over_the_cap_is_too_large() {
    let (_tmp, dir) = scratch();
    let mut f = fake();
    // F1 says so, F2 only turns out to be.
    f.files[0].size = Some(11);
    f.media
        .insert(URL_B.into(), (vec![0; 11], Some("audio/mp4".into())));
    // The size is the file's, not its transcode's.
    let mut transcoded = clip("F3", "video/quicktime", "https://files.slack.com/big.mov");
    transcoded.size = Some(11);
    transcoded.mp4 = Some(URL_A.into());
    f.files.push(transcoded);
    let calls = f.calls.clone();
    let run = start(f, &dir, 10).await;
    assert_eq!(load(&run, "F1").await, ClipLoadState::TooLarge);
    assert!(calls.lock().unwrap().is_empty(), "known before");
    assert_eq!(load(&run, "F2").await, ClipLoadState::TooLarge);
    assert!(names(&dir).is_empty());
    path(load(&run, "F3").await);
}

#[tokio::test]
async fn a_sign_in_page_is_no_clip() {
    let (_tmp, dir) = scratch();
    let mut f = fake();
    let page = (b"<html>".to_vec(), Some("text/html".into()));
    f.media.insert(URL_A.into(), page);
    f.files.push(clip("F3", "application/pdf", URL_B));
    let run = start(f, &dir, 1000).await;
    assert_eq!(load(&run, "F1").await, ClipLoadState::Failed);
    // No clip, and no such file.
    assert_eq!(load(&run, "F3").await, ClipLoadState::Failed);
    assert_eq!(load(&run, "F9").await, ClipLoadState::Failed);
    assert!(names(&dir).is_empty());
}

fn delete_message() -> Command {
    Command::Delete {
        channel: "C1".into(),
        ts: TS.into(),
    }
}

async fn gone(run: &Run) {
    let gone = |v: &ViewState| matches!(&v.clip_load, Some(l) if l.state == ClipLoadState::Gone);
    run.until(|_, v| gone(v)).await;
}

#[tokio::test]
async fn your_own_delete_of_a_loaded_clip_releases_its_file() {
    let (_tmp, dir) = scratch();
    let mut f = fake();
    let (url, answer) = png("https://files.slack.com/p.png", b"pppp");
    f.media.insert(url.clone(), answer);
    // Room for one of the two.
    let run = start(f, &dir, 6).await;
    let clip = path(load(&run, "F1").await);
    run.core.send(delete_message());
    gone(&run).await;
    run.core.send(Command::LoadMedia(key(&url)));
    run.settled(&key(&url)).await;
    assert!(!clip.exists(), "no longer pinned");
    cancel(&run, "F1").await;
}

#[tokio::test]
async fn a_file_delete_stops_the_load_under_way() {
    let (_tmp, dir) = scratch();
    let mut f = fake();
    let stalled = Arc::new(Notify::new());
    f.stall_urls = vec![URL_A.into()];
    f.stalled = stalled.clone();
    f.files[0].user = Some(ME.into());
    let run = start(f, &dir, 1000).await;
    run.core.send(Command::LoadClip(clip_key("F1")));
    stalled.notified().await;
    run.core
        .send(Command::Files(FilesCommand::Delete { id: "F1".into() }));
    gone(&run).await;
    handled(&run, "aborted").await;
    assert!(names(&dir).is_empty(), "{:?}", names(&dir));
    // Another clip loads as before.
    path(load(&run, "F2").await);
}

#[tokio::test]
async fn a_player_away_shows_the_rows_sender_and_the_files_title() {
    let (_tmp, dir) = scratch();
    let mut f = fake();
    f.files[0].title = Some("Standup note".into());
    let run = start(f, &dir, 1000).await;
    let view = run.core.view();
    let info = clip_info(&view.messages, TS, "F1").unwrap();
    assert_eq!(info.sender, view.messages[0].author);
    assert_eq!(info.title, "Standup note");
    let file = &view.messages[0].files[0];
    assert_eq!(info.poster, file.clip.as_ref().unwrap().poster);
    assert_eq!(clip_info(&view.messages, "4.0", "F1"), None);
}
