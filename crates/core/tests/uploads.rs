//! Pending files and the upload pipeline (phase 7 T5) against a fake source. No network: file
//! inputs live in a temp dir, the fake answers every upload call.

use slack_api::{
    AuthTest, CompletedUpload, Conversation, ConversationCounts, ConversationKind as ApiKind,
    Counts, Event, File, GatewayEvent, HistoryPage, Media, MediaError, Message, Team, UploadSlot,
    User, UserBoot,
};
use slack_core::*;
use slack_store::{Store, WorkspaceRecord};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::sync::{Notify, Semaphore};

const ME: &str = "U0";
const TS: &str = "1700000100.000100";
const ROOT: &str = "1700000050.000100";
const POSTED: &str = "1700000200.000100";

/// Bytes each upload read: (file id, bytes).
type Uploaded = Arc<Mutex<Vec<(String, Vec<u8>)>>>;
type Completed = (
    Vec<(String, String)>,
    String,
    Option<String>,
    Option<String>,
);

#[derive(Default)]
struct Fake {
    /// `get_upload_url` calls: (filename, length).
    slots: Arc<Mutex<Vec<(String, u64)>>>,
    /// Bytes each upload read, by file id.
    uploaded: Uploaded,
    /// When set, `upload_bytes` waits for a permit after reporting half the bytes.
    gate: Option<Arc<Semaphore>>,
    /// File names whose next upload fails; `fail_always` fail every time.
    fail_once: Mutex<HashSet<String>>,
    fail_always: HashSet<String>,
    /// File ids by slot, to name the file in `upload_bytes`.
    names: Mutex<Vec<(String, String)>>,
    /// An upload future was dropped before it ended.
    dropped: Arc<AtomicBool>,
    /// `complete_upload` calls.
    completed: Arc<Mutex<Vec<Completed>>>,
    fail_complete: bool,
    /// When set, `complete_upload` waits for a permit.
    complete_gate: Option<Arc<Semaphore>>,
    /// The posted message's files come back as stubs (size 0, no mimetype).
    stub_files: bool,
    /// `history_range` calls (refetches).
    refetches: Arc<AtomicUsize>,
    /// `get_media` calls.
    media_calls: Arc<AtomicUsize>,
    realtime: Mutex<Option<UnboundedReceiver<GatewayEvent>>>,
}

/// Sets the flag when dropped unarmed: the upload future ended early.
struct DropFlag(Arc<AtomicBool>, bool);
impl Drop for DropFlag {
    fn drop(&mut self) {
        if self.1 {
            self.0.store(true, Ordering::SeqCst);
        }
    }
}

fn api_file(id: &str, name: &str, stub: bool) -> File {
    File {
        id: id.into(),
        name: Some(name.into()),
        title: Some(name.into()),
        mimetype: (!stub).then(|| "text/plain".into()),
        filetype: (!stub).then(|| "text".into()),
        size: Some(if stub { 0 } else { 3 }),
        ..File::default()
    }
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
                text: "first".into(),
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
        oldest: Option<&str>,
        _: Option<&str>,
        _: bool,
        _: u32,
    ) -> slack_api::Result<HistoryPage> {
        let messages = if oldest == Some(POSTED) {
            self.refetches.fetch_add(1, Ordering::SeqCst);
            vec![Message {
                ts: POSTED.into(),
                user: Some(ME.into()),
                text: "stub".into(),
                files: Some(vec![api_file("F1", "a.txt", false)]),
                ..Default::default()
            }]
        } else {
            vec![]
        };
        Ok(HistoryPage {
            messages,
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
        Ok(HistoryPage {
            messages: vec![],
            has_more: false,
            next_cursor: None,
        })
    }
    async fn post_message(
        &self,
        _: &str,
        text: &str,
        _: Option<&str>,
        _: bool,
    ) -> slack_api::Result<Message> {
        Ok(Message {
            ts: "1700000300.000100".into(),
            user: Some(ME.into()),
            text: text.into(),
            ..Default::default()
        })
    }
    async fn update_message(&self, _: &str, _: &str, _: &str) -> slack_api::Result<()> {
        Ok(())
    }
    async fn delete_message(&self, _: &str, _: &str) -> slack_api::Result<()> {
        Ok(())
    }
    async fn search(&self, _: &str, _: u32) -> slack_api::Result<slack_api::SearchPage> {
        Err(slack_api::Error::Unsupported)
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
    async fn get_media(&self, _: &str, _: usize) -> Result<Media, MediaError> {
        self.media_calls.fetch_add(1, Ordering::SeqCst);
        Err(MediaError::Status(404))
    }
    async fn get_upload_url(&self, filename: &str, length: u64) -> slack_api::Result<UploadSlot> {
        let mut slots = self.slots.lock().unwrap();
        slots.push((filename.into(), length));
        let file_id = format!("F{}", slots.len());
        self.names
            .lock()
            .unwrap()
            .push((file_id.clone(), filename.into()));
        Ok(UploadSlot {
            upload_url: "https://files.slack.com/upload/v1/SIGNED-SECRET".into(),
            file_id,
        })
    }
    fn upload_bytes<R: tokio::io::AsyncRead + Send + 'static>(
        &self,
        slot: &UploadSlot,
        reader: R,
        length: u64,
        progress: impl Fn(u64) + Send + Sync + 'static,
    ) -> impl std::future::Future<Output = slack_api::Result<()>> + Send {
        let id = slot.file_id.clone();
        let name = self
            .names
            .lock()
            .unwrap()
            .iter()
            .find(|(i, _)| *i == id)
            .map(|(_, n)| n.clone())
            .unwrap_or_default();
        let fail = self.fail_always.contains(&name) || self.fail_once.lock().unwrap().remove(&name);
        let gate = self.gate.clone();
        let uploaded = self.uploaded.clone();
        let dropped = self.dropped.clone();
        async move {
            let mut flag = DropFlag(dropped, true);
            let mut bytes = Vec::new();
            Box::pin(reader).read_to_end(&mut bytes).await.unwrap();
            progress(length / 2);
            if let Some(g) = gate {
                g.acquire().await.unwrap().forget();
            }
            flag.1 = false;
            if fail {
                return Err(slack_api::Error::Status(500));
            }
            progress(length);
            uploaded.lock().unwrap().push((id, bytes));
            Ok(())
        }
    }
    async fn complete_upload(
        &self,
        files: &[(String, String)],
        channel: &str,
        thread_ts: Option<&str>,
        initial_comment: Option<&str>,
    ) -> slack_api::Result<CompletedUpload> {
        self.completed.lock().unwrap().push((
            files.to_vec(),
            channel.into(),
            thread_ts.map(Into::into),
            initial_comment.map(Into::into),
        ));
        if let Some(g) = &self.complete_gate {
            g.acquire().await.unwrap().forget();
        }
        if self.fail_complete {
            return Err(slack_api::Error::Slack {
                code: "file_not_found".into(),
            });
        }
        Ok(CompletedUpload {
            files: files
                .iter()
                .map(|(id, title)| api_file(id, title, self.stub_files))
                .collect(),
            message_ts: Some(POSTED.into()),
        })
    }
    fn realtime(&self, _: &str) -> Option<Realtime> {
        Some(Realtime::from_channel(
            self.realtime.lock().unwrap().take()?,
        ))
    }
}

fn user(id: &str) -> User {
    User {
        id: id.into(),
        name: id.to_lowercase(),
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
    let dir =
        std::env::temp_dir().join(format!("slack-core-uploads-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, bytes).unwrap();
    p
}

struct Run {
    core: Core,
    n: Arc<Notify>,
}

impl Run {
    async fn start(f: Fake) -> Run {
        Run::start_with(f, MediaOptions::default()).await
    }

    async fn start_with(f: Fake, media: MediaOptions) -> Run {
        let n = Arc::new(Notify::new());
        let notify = n.clone();
        let core = Core::start_in_runtime(store(), f, chrono_tz::UTC, media, move || {
            notify.notify_one()
        });
        let run = Run { core, n };
        run.until(|v| v.status == Status::Ready).await;
        run.core.send(Command::OpenChannel("C1".into()));
        run.until(|v| !v.messages.is_empty()).await;
        run
    }

    async fn until(&self, pred: impl Fn(&ViewState) -> bool) {
        let wait = async {
            loop {
                if pred(&self.core.view()) {
                    return;
                }
                self.n.notified().await;
            }
        };
        if tokio::time::timeout(Duration::from_secs(10), wait)
            .await
            .is_err()
        {
            panic!("timed out; last view: {:?}", self.core.view());
        }
    }

    fn strip(&self, key: &str) -> Option<PendingStrip> {
        self.core.view().pending_files.get(key).cloned()
    }

    fn attach(&self, key: &str, paths: Vec<PathBuf>) {
        self.core.send(Command::AttachFiles {
            key: key.into(),
            paths,
        });
    }

    fn send(&self, thread_ts: Option<&str>, text: &str) {
        self.core.send(Command::Send {
            channel: "C1".into(),
            thread_ts: thread_ts.map(Into::into),
            text: text.into(),
            broadcast: true,
        });
    }

    /// Lets queued commands run.
    async fn settle(&self) {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

fn uploaded_all(s: &Option<PendingStrip>, n: usize) -> bool {
    s.as_ref().is_some_and(|s| {
        s.files.len() == n
            && s.files
                .iter()
                .all(|f| f.progress.is_none() && f.failed.is_none())
    })
}

#[tokio::test]
async fn attach_starts_upload_and_reports_progress() {
    let dir = temp_dir("progress");
    let path = write(&dir, "notes.txt", &[7u8; 1000]);
    let gate = Arc::new(Semaphore::new(0));
    let f = Fake {
        gate: Some(gate.clone()),
        ..Fake::default()
    };
    let (slots, uploaded) = (f.slots.clone(), f.uploaded.clone());
    let run = Run::start(f).await;
    run.attach("C1", vec![path]);
    run.until(|v| {
        v.pending_files
            .get("C1")
            .is_some_and(|s| s.files.len() == 1 && s.files[0].progress == Some(0.5))
    })
    .await;
    let s = run.strip("C1").unwrap();
    let row = &s.files[0];
    assert_eq!(row.name, "notes.txt");
    assert_eq!(row.size_label, "1000 B");
    assert_eq!(row.kind_label, "Plain Text");
    assert_eq!(row.preview, None, "not an image");
    assert!(s.can_send_files, "Send may be pressed while uploading");
    assert_eq!(*slots.lock().unwrap(), [("notes.txt".to_string(), 1000)]);
    gate.add_permits(1);
    run.until(|v| uploaded_all(&v.pending_files.get("C1").cloned(), 1))
        .await;
    assert_eq!(
        *uploaded.lock().unwrap(),
        [("F1".to_string(), vec![7u8; 1000])]
    );
    // No signed URL anywhere in the view.
    assert!(!format!("{:?}", run.core.view()).contains("SIGNED-SECRET"));
}

#[tokio::test]
async fn send_waits_for_uploads_then_completes_once_with_all_ids_and_text() {
    let dir = temp_dir("send");
    let a = write(&dir, "a.txt", b"aaa");
    let b = write(&dir, "b.pdf", b"bbb");
    let gate = Arc::new(Semaphore::new(0));
    let f = Fake {
        gate: Some(gate.clone()),
        ..Fake::default()
    };
    let completed = f.completed.clone();
    let run = Run::start(f).await;
    run.attach("C1", vec![a, b]);
    run.until(|v| {
        v.pending_files
            .get("C1")
            .is_some_and(|s| s.files.len() == 2)
    })
    .await;
    run.send(None, "hello <there>");
    run.until(|v| v.pending_files.get("C1").is_some_and(|s| s.sending))
        .await;
    run.settle().await;
    let v = run.core.view();
    assert!(
        !v.messages.iter().any(|m| m.local_id.is_some()),
        "no local row while uploads run"
    );
    assert!(!v.pending_files["C1"].can_send_files, "sending");
    assert!(
        completed.lock().unwrap().is_empty(),
        "waits for the uploads"
    );
    gate.add_permits(2);
    run.until(|v| !v.pending_files.contains_key("C1")).await;
    let calls = completed.lock().unwrap().clone();
    assert_eq!(calls.len(), 1, "one complete call");
    let (files, channel, thread, comment) = &calls[0];
    assert_eq!(
        *files,
        [
            ("F1".to_string(), "a.txt".to_string()),
            ("F2".to_string(), "b.pdf".to_string())
        ]
    );
    assert_eq!(channel, "C1");
    assert_eq!(*thread, None);
    assert_eq!(comment.as_deref(), Some("hello &lt;there&gt;"));
    // The posted message shows with its files.
    run.until(|v| {
        v.messages
            .iter()
            .any(|m| m.ts == POSTED && m.files.len() == 2)
    })
    .await;
}

#[tokio::test]
async fn send_in_thread_passes_thread_ts() {
    let dir = temp_dir("thread");
    let a = write(&dir, "a.txt", b"aaa");
    let f = Fake::default();
    let completed = f.completed.clone();
    let run = Run::start(f).await;
    let key = composer_key("C1", Some(ROOT));
    run.attach(&key, vec![a]);
    run.until(|v| uploaded_all(&v.pending_files.get(&key).cloned(), 1))
        .await;
    // "Also send to" is ignored with files (D3).
    run.send(Some(ROOT), "");
    run.until(|v| !v.pending_files.contains_key(&key)).await;
    let calls = completed.lock().unwrap().clone();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].2.as_deref(), Some(ROOT));
    assert_eq!(calls[0].3, None, "blank text: no comment");
}

#[tokio::test]
async fn remove_pending_cancels_upload_and_drops_file() {
    let dir = temp_dir("remove");
    let a = write(&dir, "a.txt", b"aaaa");
    let gate = Arc::new(Semaphore::new(0));
    let f = Fake {
        gate: Some(gate.clone()),
        ..Fake::default()
    };
    let (dropped, uploaded) = (f.dropped.clone(), f.uploaded.clone());
    let run = Run::start(f).await;
    run.attach("C1", vec![a.clone()]);
    run.until(|v| {
        v.pending_files
            .get("C1")
            .is_some_and(|s| s.files[0].progress == Some(0.5))
    })
    .await;
    let id = run.strip("C1").unwrap().files[0].local_id;
    run.core.send(Command::RemovePending {
        key: "C1".into(),
        local_id: id,
    });
    run.until(|v| !v.pending_files.contains_key("C1")).await;
    run.settle().await;
    assert!(dropped.load(Ordering::SeqCst), "the upload was cancelled");
    gate.add_permits(1);
    run.settle().await;
    assert!(uploaded.lock().unwrap().is_empty());
    assert!(a.exists(), "the user's file is untouched");
}

#[tokio::test]
async fn remove_disabled_while_completing() {
    let dir = temp_dir("completing");
    let a = write(&dir, "a.txt", b"aaa");
    let gate = Arc::new(Semaphore::new(0));
    let f = Fake {
        complete_gate: Some(gate.clone()),
        ..Fake::default()
    };
    let run = Run::start(f).await;
    run.attach("C1", vec![a]);
    run.until(|v| uploaded_all(&v.pending_files.get("C1").cloned(), 1))
        .await;
    assert!(!run.strip("C1").unwrap().files[0].completing);
    run.send(None, "hi");
    run.until(|v| {
        v.pending_files
            .get("C1")
            .is_some_and(|s| s.files[0].completing)
    })
    .await;
    let id = run.strip("C1").unwrap().files[0].local_id;
    run.core.send(Command::RemovePending {
        key: "C1".into(),
        local_id: id,
    });
    run.settle().await;
    assert_eq!(run.strip("C1").unwrap().files.len(), 1, "remove refused");
    gate.add_permits(1);
    run.until(|v| !v.pending_files.contains_key("C1")).await;
}

#[tokio::test]
async fn failed_upload_blocks_send_until_removed_or_retried() {
    let dir = temp_dir("failed");
    let good = write(&dir, "good.txt", b"ggg");
    let once = write(&dir, "once.txt", b"ooo");
    let bad = write(&dir, "bad.txt", b"bbb");
    let f = Fake {
        fail_once: Mutex::new(["once.txt".to_string()].into()),
        fail_always: ["bad.txt".to_string()].into(),
        ..Fake::default()
    };
    let completed = f.completed.clone();
    let run = Run::start(f).await;
    run.attach("C1", vec![good, once, bad]);
    let failed = |v: &ViewState, n: usize| {
        v.pending_files
            .get("C1")
            .is_some_and(|s| s.files.iter().filter(|f| f.failed.is_some()).count() == n)
    };
    run.until(|v| failed(v, 2)).await;
    let v = run.core.view();
    let s = &v.pending_files["C1"];
    assert!(!s.can_send_files);
    let msg = s.files[2].failed.clone().unwrap();
    assert!(!msg.contains("SIGNED") && !msg.contains("http"), "{msg}");
    assert!(
        v.toast
            .as_ref()
            .unwrap()
            .text
            .starts_with("Couldn't upload ")
    );
    // Send is refused: nothing completes, the text goes back to the composer.
    run.send(None, "blocked");
    run.until(|v| {
        v.composer_restore
            .as_ref()
            .is_some_and(|r| r.key == "C1" && r.text == "blocked")
    })
    .await;
    assert_eq!(
        run.core.view().toast.as_ref().unwrap().text,
        "Couldn't upload once.txt"
    );
    assert!(completed.lock().unwrap().is_empty());
    // Retry fixes one, removing the other unblocks.
    let ids: Vec<u64> = run
        .strip("C1")
        .unwrap()
        .files
        .iter()
        .map(|f| f.local_id)
        .collect();
    run.core.send(Command::RetryPending {
        key: "C1".into(),
        local_id: ids[1],
    });
    run.until(|v| failed(v, 1)).await;
    assert!(!run.strip("C1").unwrap().can_send_files);
    run.core.send(Command::RemovePending {
        key: "C1".into(),
        local_id: ids[2],
    });
    run.until(|v| uploaded_all(&v.pending_files.get("C1").cloned(), 2))
        .await;
    assert!(run.strip("C1").unwrap().can_send_files);
    run.send(None, "now");
    run.until(|v| !v.pending_files.contains_key("C1")).await;
    let calls = completed.lock().unwrap().clone();
    assert_eq!(calls.len(), 1);
    let names: Vec<&str> = calls[0].0.iter().map(|(_, t)| t.as_str()).collect();
    assert_eq!(names, ["good.txt", "once.txt"]);
}

#[tokio::test]
async fn failed_complete_restores_text_and_keeps_files() {
    let dir = temp_dir("complete");
    let a = write(&dir, "a.txt", b"aaa");
    let f = Fake {
        fail_complete: true,
        ..Fake::default()
    };
    let completed = f.completed.clone();
    let run = Run::start(f).await;
    run.attach("C1", vec![a]);
    run.until(|v| uploaded_all(&v.pending_files.get("C1").cloned(), 1))
        .await;
    run.send(None, "keep me");
    run.until(|v| v.composer_restore.is_some()).await;
    let v = run.core.view();
    let r = v.composer_restore.clone().unwrap();
    assert_eq!((r.key.as_str(), r.text.as_str()), ("C1", "keep me"));
    let s = &v.pending_files["C1"];
    assert_eq!(s.files.len(), 1, "the files stay");
    assert!(!s.sending && s.can_send_files, "Send works again");
    assert!(v.toast.is_some());
    assert_eq!(completed.lock().unwrap().len(), 1);
    // A second failure is a new signal.
    run.send(None, "again");
    run.until(|v| {
        v.composer_restore
            .as_ref()
            .is_some_and(|x| x.seq > r.seq && x.text == "again")
    })
    .await;
}

#[tokio::test]
async fn pasted_bytes_upload_with_pasted_name() {
    let f = Fake::default();
    let (slots, uploaded) = (f.slots.clone(), f.uploaded.clone());
    let run = Run::start(f).await;
    let png = b"\x89PNG\r\n\x1a\nfake".to_vec();
    run.core.send(Command::AttachBytes {
        key: "C1".into(),
        name: None,
        bytes: png.clone(),
        mime: "image/png".into(),
    });
    run.until(|v| uploaded_all(&v.pending_files.get("C1").cloned(), 1))
        .await;
    let (name, len) = slots.lock().unwrap()[0].clone();
    assert!(
        name.starts_with("Pasted image ") && name.ends_with(".png"),
        "{name}"
    );
    assert_eq!(len, png.len() as u64);
    assert_eq!(uploaded.lock().unwrap()[0].1, png);
    let row = run.strip("C1").unwrap().files[0].clone();
    assert_eq!(row.name, name);
    assert_eq!(row.kind_label, "PNG");
    assert!(row.preview.is_some(), "a pasted image previews");
}

#[tokio::test]
async fn too_many_or_too_big_files_are_refused() {
    let dir = temp_dir("limits");
    let f = Fake::default();
    let slots = f.slots.clone();
    let run = Run::start(f).await;
    let eleven: Vec<PathBuf> = (0..11)
        .map(|i| write(&dir, &format!("f{i}.txt"), b"x"))
        .collect();
    run.attach("C1", eleven.clone());
    run.until(|v| v.toast.is_some()).await;
    assert!(!run.core.view().pending_files.contains_key("C1"));
    // Nine attached, then two more: eleven in one message, refused.
    run.attach("C1", eleven[..9].to_vec());
    run.until(|v| {
        v.pending_files
            .get("C1")
            .is_some_and(|s| s.files.len() == 9)
    })
    .await;
    let seq = run.core.view().toast.as_ref().map(|t| t.seq);
    run.attach("C1", eleven[9..].to_vec());
    run.until(|v| v.toast.as_ref().map(|t| t.seq) != seq).await;
    assert_eq!(run.strip("C1").unwrap().files.len(), 9);
    // Over 1 GB (a sparse file: nothing is written).
    let big = dir.join("big.bin");
    std::fs::File::create(&big)
        .unwrap()
        .set_len(1024 * 1024 * 1024 + 1)
        .unwrap();
    let seq = run.core.view().toast.as_ref().map(|t| t.seq);
    run.attach("C2", vec![big.clone()]);
    run.until(|v| v.toast.as_ref().map(|t| t.seq) != seq).await;
    assert!(
        run.core
            .view()
            .toast
            .as_ref()
            .unwrap()
            .text
            .contains("big.bin")
    );
    assert!(!run.core.view().pending_files.contains_key("C2"));
    run.settle().await;
    assert_eq!(slots.lock().unwrap().len(), 9, "refused files never upload");
    std::fs::remove_file(big).unwrap();
}

#[tokio::test]
async fn pending_files_are_per_composer_key() {
    let dir = temp_dir("keys");
    let a = write(&dir, "a.txt", b"aaa");
    let b = write(&dir, "b.txt", b"bbb");
    let f = Fake::default();
    let completed = f.completed.clone();
    let run = Run::start(f).await;
    let thread = composer_key("C1", Some(ROOT));
    run.attach("C1", vec![a]);
    run.attach(&thread, vec![b]);
    run.until(|v| {
        uploaded_all(&v.pending_files.get("C1").cloned(), 1)
            && uploaded_all(&v.pending_files.get(&thread).cloned(), 1)
    })
    .await;
    assert_eq!(run.strip("C1").unwrap().files[0].name, "a.txt");
    assert_eq!(run.strip(&thread).unwrap().files[0].name, "b.txt");
    run.send(None, "channel only");
    run.until(|v| !v.pending_files.contains_key("C1")).await;
    assert_eq!(completed.lock().unwrap()[0].0[0].1, "a.txt");
    assert_eq!(
        run.strip(&thread).unwrap().files.len(),
        1,
        "the thread keeps its file"
    );
}

#[tokio::test]
async fn local_preview_key_never_hits_network() {
    let dir = temp_dir("preview");
    let cache = temp_dir("preview-cache");
    let png = b"\x89PNG\r\n\x1a\nlocal image".to_vec();
    let path = write(&dir, "photo.png", &png);
    let f = Fake::default();
    let media_calls = f.media_calls.clone();
    let run = Run::start_with(
        f,
        MediaOptions {
            cache_dir: Some(cache.clone()),
            ..MediaOptions::default()
        },
    )
    .await;
    run.attach("C1", vec![path]);
    run.until(|v| v.pending_files.contains_key("C1")).await;
    let key = run.strip("C1").unwrap().files[0].preview.clone().unwrap();
    assert!(key.0.starts_with("local:"), "{key:?}");
    run.core.send(Command::LoadMedia(key.clone()));
    run.until(|_| matches!(run.core.media(&key), Some(MediaState::Ready(_))))
        .await;
    let Some(MediaState::Ready(bytes)) = run.core.media(&key) else {
        unreachable!()
    };
    assert_eq!(&*bytes, png.as_slice());
    assert_eq!(media_calls.load(Ordering::SeqCst), 0, "never the source");
    let cached: Vec<_> = walk(&cache);
    assert!(cached.is_empty(), "never copied into the cache: {cached:?}");
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(walk(&p));
        } else {
            out.push(p);
        }
    }
    out
}

#[tokio::test]
async fn stub_file_is_refetched_on_file_change() {
    let dir = temp_dir("stub");
    let a = write(&dir, "a.txt", b"aaa");
    let (tx, rx): (UnboundedSender<GatewayEvent>, _) = unbounded_channel();
    let f = Fake {
        stub_files: true,
        realtime: Mutex::new(Some(rx)),
        ..Fake::default()
    };
    let refetches = f.refetches.clone();
    let run = Run::start(f).await;
    run.attach("C1", vec![a]);
    run.until(|v| uploaded_all(&v.pending_files.get("C1").cloned(), 1))
        .await;
    run.send(None, "stub");
    run.until(|v| v.messages.iter().any(|m| m.ts == POSTED))
        .await;
    tx.send(GatewayEvent::Event(Event::FileChange {
        file_id: "F1".into(),
    }))
    .unwrap();
    run.until(|v| {
        v.messages.iter().any(|m| {
            m.ts == POSTED
                && m.files
                    .first()
                    .is_some_and(|f| f.kind_label == "Plain Text")
        })
    })
    .await;
    assert!(refetches.load(Ordering::SeqCst) >= 1);
}

#[tokio::test]
async fn demo_upload_posts_message_with_files() {
    let dir = temp_dir("demo");
    let a = write(&dir, "demo report.pdf", b"%PDF-1.4 demo");
    let n = Arc::new(Notify::new());
    let notify = n.clone();
    let core =
        Core::start_demo_in_runtime(false, DemoWorkspace::Second, chrono_tz::UTC, move || {
            notify.notify_one()
        });
    let run = Run { core, n };
    run.until(|v| v.status == Status::Ready && v.selected.is_some() && !v.messages.is_empty())
        .await;
    let channel = run.core.view().selected.clone().unwrap();
    run.attach(&channel, vec![a]);
    run.until(|v| uploaded_all(&v.pending_files.get(&channel).cloned(), 1))
        .await;
    run.core.send(Command::Send {
        channel: channel.clone(),
        thread_ts: None,
        text: "the report".into(),
        broadcast: false,
    });
    run.until(|v| {
        !v.pending_files.contains_key(&channel)
            && v.messages
                .last()
                .is_some_and(|m| m.files.len() == 1 && m.files[0].name == "demo report.pdf")
    })
    .await;
}
