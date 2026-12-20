//! The media loader and downloads against a fake source. No network.

use slack_api::{
    AuthTest, Conversation, ConversationCounts, ConversationKind as ApiKind, Counts, File,
    HistoryPage, Media, MediaError, Message, Team, User, UserBoot,
};
use slack_core::*;
use slack_store::{FileRecord, MessageRecord, Store, WorkspaceRecord};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{Notify, Semaphore};

const ME: &str = "U0";
const TS: &str = "1700000100.000100";

#[derive(Default)]
struct Fake {
    /// Answers by URL; a missing URL fails with status 404.
    media: HashMap<String, (Vec<u8>, Option<String>)>,
    /// `get_media` calls, by URL.
    calls: Arc<Mutex<Vec<String>>>,
    /// When set, `get_media` waits for a permit.
    gate: Option<Arc<Semaphore>>,
    in_flight: Arc<AtomicUsize>,
    max_in_flight: Arc<AtomicUsize>,
    /// URLs whose first fetch fails.
    fail_once: Mutex<Vec<String>>,
    files: Vec<File>,
    /// When set, `download_media` writes some bytes into `dest` and then never finishes.
    stall_download: bool,
}

impl SlackSource for Fake {
    async fn auth_test(&self) -> slack_api::Result<AuthTest> {
        Ok(AuthTest {
            user_id: ME.into(),
            team_id: "T1".into(),
            team: "Acme".into(),
            url: "https://acme.slack.com/".parse().unwrap(),
            user: None,
        })
    }
    async fn user_boot(&self) -> slack_api::Result<UserBoot> {
        Ok(UserBoot {
            self_user: user(ME),
            team: Team {
                id: "T1".into(),
                name: "Acme".into(),
                domain: None,
                url: None,
                icon: None,
            },
            channels: vec![Conversation {
                id: "C1".into(),
                name: "general".into(),
                kind: ApiKind::Channel,
                is_private: false,
                is_archived: false,
                is_member: true,
                is_open: Some(true),
                user: None,
                members: vec![],
                latest: None,
                last_read: None,
            }],
            ims: vec![],
            mpims: vec![],
            is_open: vec![],
            muted: Default::default(),
            channel_sort: None,
            enterprise_id: None,
            notify_prefs: Default::default(),
        })
    }
    async fn counts(&self) -> slack_api::Result<Counts> {
        Ok(Counts {
            channels: vec![ConversationCounts {
                id: "C1".into(),
                has_unreads: false,
                mention_count: 0,
                latest: Some(TS.into()),
                last_read: Some(TS.into()),
            }],
            mpims: vec![],
            ims: vec![],
            threads: Default::default(),
        })
    }
    async fn conversation_history(
        &self,
        _: &str,
        _: u32,
        _: Option<&str>,
    ) -> slack_api::Result<HistoryPage> {
        Ok(HistoryPage {
            messages: vec![Message {
                ts: TS.into(),
                user: Some(ME.into()),
                text: "files".into(),
                edited: false,
                reply_count: 0,
                thread_ts: None,
                latest_reply: None,
                subtype: None,
                bot_id: None,
                username: None,
                reactions: vec![],
                files: Some(self.files.clone()),
                ..Default::default()
            }],
            has_more: false,
            next_cursor: None,
        })
    }
    async fn user_info(&self, id: &str) -> slack_api::Result<User> {
        Ok(user(id))
    }
    async fn history_range(
        &self,
        _: &str,
        _: Option<&str>,
        _: Option<&str>,
        _: bool,
        _: u32,
    ) -> slack_api::Result<HistoryPage> {
        Ok(HistoryPage {
            messages: vec![],
            has_more: false,
            next_cursor: None,
        })
    }
    async fn replies(
        &self,
        _: &str,
        _: &str,
        _: u32,
        _: Option<&str>,
    ) -> slack_api::Result<HistoryPage> {
        self.history_range("", None, None, false, 0).await
    }
    async fn post_message(
        &self,
        _: &str,
        _: &str,
        _: Option<&str>,
        _: bool,
    ) -> slack_api::Result<Message> {
        Err(slack_api::Error::Slack { code: "no".into() })
    }
    async fn update_message(&self, _: &str, _: &str, _: &str) -> slack_api::Result<()> {
        Ok(())
    }
    async fn delete_message(&self, _: &str, _: &str) -> slack_api::Result<()> {
        Ok(())
    }
    async fn search(&self, _: &str, _: u32) -> slack_api::Result<slack_api::SearchPage> {
        Err(slack_api::Error::Slack {
            code: "not_used".into(),
        })
    }
    async fn mark(&self, _: &str, _: &str) -> slack_api::Result<()> {
        Ok(())
    }
    async fn add_reaction(&self, _: &str, _: &str, _: &str) -> slack_api::Result<()> {
        Ok(())
    }
    async fn remove_reaction(&self, _: &str, _: &str, _: &str) -> slack_api::Result<()> {
        Ok(())
    }
    async fn download_media(
        &self,
        url: &str,
        max_bytes: usize,
        allow_html: bool,
        dest: &Path,
    ) -> Result<Option<String>, MediaError> {
        if self.stall_download {
            std::fs::write(dest, b"partial").unwrap();
            return std::future::pending().await;
        }
        let m = self.get_media(url, max_bytes).await?;
        let html = m
            .content_type
            .as_deref()
            .is_some_and(|c| c.starts_with("text/html"));
        if html && !allow_html {
            return Err(MediaError::Html);
        }
        std::fs::write(dest, &m.bytes).unwrap();
        Ok(m.content_type)
    }
    async fn get_media(&self, url: &str, _max_bytes: usize) -> Result<Media, MediaError> {
        self.calls.lock().unwrap().push(url.to_string());
        let now = self.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
        self.max_in_flight.fetch_max(now, Ordering::SeqCst);
        if let Some(g) = &self.gate {
            g.acquire().await.unwrap().forget();
        }
        self.in_flight.fetch_sub(1, Ordering::SeqCst);
        {
            let mut once = self.fail_once.lock().unwrap();
            if let Some(i) = once.iter().position(|u| u == url) {
                once.remove(i);
                return Err(MediaError::Status(500));
            }
        }
        match self.media.get(url) {
            Some((bytes, ct)) => Ok(Media {
                bytes: bytes.clone(),
                content_type: ct.clone(),
            }),
            None => Err(MediaError::Status(404)),
        }
    }
}

fn user(id: &str) -> User {
    User {
        id: id.into(),
        name: id.to_lowercase(),
        real_name: None,
        display_name: None,
        is_bot: false,
        deleted: false,
        avatar_url: None,
        ..Default::default()
    }
}

fn store() -> Store {
    let store = Store::open_in_memory().unwrap();
    store
        .put_workspace(&WorkspaceRecord {
            team_id: "T1".into(),
            team_name: "Acme".into(),
            team_url: "https://acme.slack.com/".into(),
            self_user_id: ME.into(),
            icon_url: None,
        })
        .unwrap();
    store
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("slack-core-media-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

struct Run {
    core: Core,
    n: Arc<Notify>,
}

impl Run {
    async fn start(f: Fake, media: MediaOptions) -> Run {
        Run::start_on(store(), f, media).await
    }

    async fn start_on(store: Store, f: Fake, media: MediaOptions) -> Run {
        let n = Arc::new(Notify::new());
        let notify = n.clone();
        let core =
            Core::start_in_runtime(store, f, chrono_tz::UTC, media, move || notify.notify_one());
        let run = Run { core, n };
        run.until(|_, v| v.status == Status::Ready).await;
        run
    }

    async fn until(&self, pred: impl Fn(&Core, &ViewState) -> bool) {
        let wait = async {
            loop {
                if pred(&self.core, &self.core.view()) {
                    return;
                }
                self.n.notified().await;
            }
        };
        if tokio::time::timeout(Duration::from_secs(30), wait)
            .await
            .is_err()
        {
            panic!("timed out; last view: {:?}", self.core.view());
        }
    }

    async fn settled(&self, key: &MediaKey) -> MediaState {
        self.until(|c, _| {
            matches!(
                c.media(key),
                Some(MediaState::Ready(_) | MediaState::Failed)
            )
        })
        .await;
        self.core.media(key).unwrap()
    }
}

fn key(url: &str) -> MediaKey {
    MediaKey(url.into())
}

fn png(url: &str, bytes: &[u8]) -> (String, (Vec<u8>, Option<String>)) {
    (url.into(), (bytes.to_vec(), Some("image/png".into())))
}

#[tokio::test]
async fn cache_hit_skips_source() {
    let dir = temp_dir("hit");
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
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn cache_dir_holds_only_hashed_names() {
    let data = temp_dir("names");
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
    let _ = std::fs::remove_dir_all(&data);
}

/// A fetch in flight at sign-out finishes after the team's folder is deleted: it is not
/// written back.
#[tokio::test]
async fn media_write_after_sign_out_dropped() {
    let data = temp_dir("after-sign-out");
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
    while calls.lock().unwrap().is_empty() {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    run.core.send(Command::SignOut);
    run.until(|_, v| v.status == Status::SignedOut { by_user: true })
        .await;
    // What sign-out's file step does for a launched team.
    let _ = std::fs::remove_dir_all(&dir);
    gate.add_permits(1);
    assert!(matches!(run.settled(&key(url)).await, MediaState::Ready(_)));
    assert!(!dir.exists(), "the folder stays gone");
    let _ = std::fs::remove_dir_all(&data);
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
    run.core.send(Command::Download {
        channel: "C1".into(),
        ts: TS.into(),
        file_id: id.into(),
    });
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
            downloads_dir: Some(dir.clone()),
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
            downloads_dir: Some(dir.clone()),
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
            downloads_dir: Some(dir.clone()),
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
            downloads_dir: Some(dir.clone()),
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
    core.send(Command::Download {
        channel: "C1".into(),
        ts: TS.into(),
        file_id: "F1".into(),
    });
    wait(&|| !names(&dir).is_empty());
    assert!(names(&dir)[0].ends_with(".part"), "streaming into a part");
    drop(core);
    wait(&|| names(&dir).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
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
