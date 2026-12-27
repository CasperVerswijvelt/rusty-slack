//! Pending files and the upload pipeline (phase 7 T5) against a fake source. No network: file
//! inputs live in a temp dir, the fake answers every upload call.

use slack_api::{
    AuthTest, CompletedUpload, Conversation, ConversationCounts, ConversationKind as ApiKind,
    Counts, Event, File, FilesShare, GatewayEvent, HistoryPage, Media, MediaError, Message,
    PostedMessage, RichTextBlock, Team, UploadSlot, User, UserBoot,
};
use slack_core::*;
use slack_store::{Store, WorkspaceRecord};
use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::sync::{Notify, Semaphore};

const ME: &str = "U0";
const TS: &str = "1700000100.000100";
const ROOT: &str = "1700000050.000100";
const POSTED: &str = "1700000200.000100";
/// The ts `files.share` answers.
const SHARED: &str = "1700000250.000100";

#[derive(Clone, Copy, PartialEq)]
enum Answer {
    /// Posted, with the message's ts.
    Posted,
    /// Posted, without saying the ts.
    Unnamed,
    /// Taken, but no message appears.
    Nowhere,
    /// Posted, but the reply is lost.
    LostPosted,
    /// Never reached Slack.
    Unreached,
    /// Lost before Slack posted it.
    Lost,
    Refused(&'static str),
}

type Posts = Arc<Mutex<Vec<(Option<String>, bool, Message)>>>;

/// Bytes each upload read: (file id, bytes).
type Uploaded = Arc<Mutex<Vec<(String, Vec<u8>)>>>;
type Completed = (
    Vec<(String, String)>,
    Option<String>,
    Option<String>,
    Option<String>,
);

#[derive(Default)]
struct Fake {
    /// `get_upload_url` calls: (filename, length).
    slots: Arc<Mutex<Vec<(String, u64)>>>,
    /// The description of each of those calls.
    alts: Arc<Mutex<Vec<Option<String>>>>,
    /// The type of each `get_snippet_upload_url` call.
    snippet_types: Arc<Mutex<Vec<Option<String>>>>,
    /// The codes the next of those calls are refused with, in order.
    refuse_snippets: Mutex<VecDeque<&'static str>>,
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
    /// How the next posts (`complete_upload` with a channel, `share_files`) end, in order;
    /// then as the fields above say.
    answers: Mutex<VecDeque<Answer>>,
    /// The messages those made: (thread, also in the channel, message).
    posts: Posts,
    /// Older messages: while there are any, `history_range` and `replies` answer these pages,
    /// whatever is asked.
    pages: Arc<Mutex<VecDeque<HistoryPage>>>,
    /// Where each page of the channel was asked to end.
    befores: Arc<Mutex<Vec<Option<String>>>>,
    /// `history_range` and `replies` fail.
    offline: Arc<AtomicBool>,
    /// How many `open_conversation` calls are refused before one works.
    fail_open: AtomicUsize,
    /// When set, `open_conversation` waits for a permit.
    open_gate: Option<Arc<Semaphore>>,
    /// `share_files` calls.
    shared: Arc<Mutex<Vec<FilesShare>>>,
    /// How many `share_files` calls fail before one works.
    fail_share: AtomicUsize,
    /// How many failing `share_files` calls, first, have no Slack answer (a timeout) rather
    /// than a refusal.
    share_lost: AtomicUsize,
    /// `delete_file` calls.
    deleted: Arc<Mutex<Vec<String>>>,
    /// When set, `complete_upload` waits for a permit.
    complete_gate: Option<Arc<Semaphore>>,
    /// The posted message's files come back as stubs (size 0, no mimetype).
    stub_files: bool,
    /// `history_range` calls (refetches).
    refetches: Arc<AtomicUsize>,
    /// `get_media` calls.
    media_calls: Arc<AtomicUsize>,
    realtime: Mutex<Option<UnboundedReceiver<GatewayEvent>>>,
    /// Thread `ROOT` pages as Slack does (newest first, cursor older, parent on every page);
    /// `Some(true)`: the posted reply is on page 2 once completed.
    thread: Option<bool>,
    /// `conversations.info` says the channel is archived.
    archived: bool,
    /// Slack's clock against this computer's, in seconds.
    clock: i64,
    /// The cursor of each `replies` call.
    reply_cursors: Arc<Mutex<Vec<Option<String>>>>,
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
        mimetype: (!stub).then(|| match name.ends_with(".png") {
            true => "image/png".into(),
            false => "text/plain".into(),
        }),
        filetype: (!stub).then(|| "text".into()),
        size: Some(if stub { 0 } else { 3 }),
        ..File::default()
    }
}

impl Fake {
    /// Makes the message `answer` says, and answers its ts when it says one.
    fn post(
        &self,
        answer: Answer,
        ids: &[String],
        thread: Option<&str>,
        broadcast: bool,
        text: &str,
        ts: &str,
    ) -> slack_api::Result<Option<String>> {
        use Answer::*;
        if matches!(answer, Posted | Unnamed | LostPosted) {
            let msg = Message {
                ts: ts.into(),
                user: Some(ME.into()),
                text: text.into(),
                thread_ts: thread.map(Into::into),
                subtype: broadcast.then(|| "thread_broadcast".into()),
                files: Some(ids.iter().map(|id| api_file(id, id, false)).collect()),
                ..Default::default()
            };
            let in_channel = broadcast || thread.is_none();
            let post = (thread.map(Into::into), in_channel, msg);
            self.posts.lock().unwrap().push(post);
        }
        match answer {
            Posted => Ok(Some(ts.into())),
            Unnamed | Nowhere => Ok(None),
            LostPosted | Lost => Err(slack_api::Error::Stalled),
            // Any error that says the call did not run, as a failed connect.
            Unreached => Err(slack_api::Error::Status(400)),
            Refused(code) => Err(slack_api::Error::Slack { code: code.into() }),
        }
    }

    /// The posted messages of thread `root`, or of the channel.
    fn posted(&self, root: Option<&str>) -> slack_api::Result<HistoryPage> {
        if self.offline.load(Ordering::SeqCst) {
            return Err(slack_api::Error::Status(500));
        }
        if let Some(page) = self.pages.lock().unwrap().pop_front() {
            return Ok(page);
        }
        let posts = self.posts.lock().unwrap();
        let there = posts.iter().filter(|(thread, in_channel, _)| match root {
            Some(root) => thread.as_deref() == Some(root),
            None => *in_channel,
        });
        Ok(HistoryPage {
            messages: there.map(|p| p.2.clone()).collect(),
            has_more: false,
            next_cursor: None,
        })
    }
}

impl AppSource for Fake {}
impl slack_core::ChannelAdminSource for Fake {}
impl PeopleSource for Fake {}

impl SlackSource for Fake {
    fn clock_offset(&self) -> i64 {
        self.clock
    }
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
                is_general: None,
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
            sidebar_behavior: None,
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
        latest: Option<&str>,
        _: bool,
        _: u32,
    ) -> slack_api::Result<HistoryPage> {
        if oldest.is_none() {
            self.befores.lock().unwrap().push(latest.map(Into::into));
            return self.posted(None);
        }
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
        root: &str,
        _: u32,
        cursor: Option<&str>,
    ) -> slack_api::Result<HistoryPage> {
        self.reply_cursors
            .lock()
            .unwrap()
            .push(cursor.map(Into::into));
        let Some(found) = self.thread else {
            return self.posted(Some(root));
        };
        let msg = |ts: &str, text: &str| Message {
            ts: ts.into(),
            user: Some(ME.into()),
            text: text.into(),
            thread_ts: Some(ROOT.into()),
            ..Default::default()
        };
        let mut messages = vec![msg(ROOT, "root")];
        let page = match cursor {
            None => {
                messages.push(msg("1700000400.000100", "newer"));
                (true, Some("older".into()))
            }
            Some("older") => {
                if found && !self.completed.lock().unwrap().is_empty() {
                    let mut posted = msg(POSTED, "");
                    posted.files = Some(vec![api_file("F1", "a.txt", false)]);
                    messages.push(posted);
                }
                // A cursor with `has_more` false still ends the paging.
                (false, Some("older2".into()))
            }
            Some(_) => (false, None),
        };
        Ok(HistoryPage {
            messages,
            has_more: page.0,
            next_cursor: page.1,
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
    async fn post_blocks(
        &self,
        channel: &str,
        _: &[RichTextBlock],
        _: &str,
        _: Option<&str>,
        _: bool,
    ) -> slack_api::Result<PostedMessage> {
        let message = Message {
            ts: "1700000300.000100".into(),
            user: Some(ME.into()),
            ..Default::default()
        };
        Ok(PostedMessage {
            channel: channel.into(),
            ts: message.ts.clone(),
            message,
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
    async fn conversation_info(&self, id: &str) -> slack_api::Result<slack_api::ConversationInfo> {
        Ok(slack_api::ConversationInfo {
            id: id.into(),
            name: "general".into(),
            is_member: Some(true),
            is_archived: self.archived,
            ..Default::default()
        })
    }
    async fn open_conversation(&self, _: &[String]) -> slack_api::Result<String> {
        if let Some(g) = &self.open_gate {
            g.acquire().await.unwrap().forget();
        }
        let fail = self
            .fail_open
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1));
        if fail.is_ok() {
            return Err(slack_api::Error::Status(500));
        }
        Ok("D9".into())
    }
    async fn get_upload_url(
        &self,
        filename: &str,
        length: u64,
        alt_txt: Option<&str>,
    ) -> slack_api::Result<UploadSlot> {
        self.alts.lock().unwrap().push(alt_txt.map(Into::into));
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
    async fn get_snippet_upload_url(
        &self,
        filename: &str,
        length: u64,
        snippet_type: Option<&str>,
    ) -> slack_api::Result<UploadSlot> {
        let kind = snippet_type.map(Into::into);
        self.snippet_types.lock().unwrap().push(kind);
        if let Some(code) = self.refuse_snippets.lock().unwrap().pop_front() {
            return Err(slack_api::Error::Slack { code: code.into() });
        }
        self.get_upload_url(filename, length, None).await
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
        channel: Option<&str>,
        thread_ts: Option<&str>,
        initial_comment: Option<&str>,
    ) -> slack_api::Result<CompletedUpload> {
        self.completed.lock().unwrap().push((
            files.to_vec(),
            channel.map(Into::into),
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
        let mut message_ts = channel.map(|_| POSTED.into());
        let answer = channel.and_then(|_| self.answers.lock().unwrap().pop_front());
        if let Some(answer) = answer {
            let ids: Vec<String> = files.iter().map(|f| f.0.clone()).collect();
            let text = initial_comment.unwrap_or_default();
            message_ts = self.post(answer, &ids, thread_ts, false, text, POSTED)?;
        }
        Ok(CompletedUpload {
            files: files
                .iter()
                .map(|(id, title)| api_file(id, title, self.stub_files))
                .collect(),
            message_ts,
        })
    }
    async fn share_files(&self, args: FilesShare) -> slack_api::Result<String> {
        self.shared.lock().unwrap().push(args.clone());
        let answer = self.answers.lock().unwrap().pop_front();
        if let Some(answer) = answer {
            let (thread, text) = (args.thread_ts.as_deref(), &args.comment);
            let ts = self.post(answer, &args.files, thread, args.broadcast, text, SHARED)?;
            return Ok(ts.unwrap_or_default());
        }
        let fail = self
            .fail_share
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
            .is_ok();
        let lost = || {
            self.share_lost
                .try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
                .is_ok()
        };
        if fail && lost() {
            return Err(slack_api::Error::Stalled);
        }
        if fail {
            return Err(slack_api::Error::Slack {
                code: "invalid_arguments".into(),
            });
        }
        Ok(SHARED.into())
    }
    async fn delete_file(&self, file_id: &str) -> slack_api::Result<()> {
        self.deleted.lock().unwrap().push(file_id.into());
        Ok(())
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
    with_workspace(Store::open_in_memory().unwrap())
}

fn with_workspace(store: Store) -> Store {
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

/// A temp folder of this test's own, removed when the guard drops: keep it bound.
fn scratch() -> (tempfile::TempDir, std::path::PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().to_path_buf();
    (tmp, dir)
}

fn write(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, bytes).unwrap();
    p
}

/// A view's end of a New message page, and its selection.
type Ends = (Option<String>, Option<String>);

struct Run {
    core: Arc<Core>,
    n: Arc<Notify>,
    /// Of every view published: the conversation it ends a New message page for, and the one
    /// it has selected.
    ends: Arc<Mutex<Vec<Ends>>>,
}

impl Run {
    /// Of a core the test started itself: `ends` stays empty.
    fn of(core: Core, n: Arc<Notify>) -> Run {
        let ends = Default::default();
        Run {
            core: Arc::new(core),
            n,
            ends,
        }
    }

    async fn start(f: Fake) -> Run {
        Run::start_with(f, MediaOptions::default()).await
    }

    async fn start_with(f: Fake, media: MediaOptions) -> Run {
        Run::start_on(store(), f, media).await
    }

    async fn start_on(store: Store, f: Fake, media: MediaOptions) -> Run {
        Run::start_as(store, f, media, Prefs::default()).await
    }

    async fn start_as(store: Store, f: Fake, media: MediaOptions, prefs: Prefs) -> Run {
        let n = Arc::new(Notify::new());
        let notify = n.clone();
        let ends = Arc::new(Mutex::new(Vec::new()));
        let (seen, this) = (ends.clone(), Arc::new(OnceLock::<Weak<Core>>::new()));
        let core = this.clone();
        let publish = move || {
            if let Some(core) = core.get().and_then(Weak::upgrade) {
                let v = core.view();
                let sent = v.new_message.as_ref().and_then(|o| o.opened.clone());
                let left = v.slash_open.as_ref().and_then(|o| match &o.open {
                    SlashOpen::LeavePane(to) => Some(to.clone()),
                    _ => None,
                });
                seen.lock()
                    .unwrap()
                    .push((sent.or(left), v.selected.clone()));
            }
            notify.notify_one()
        };
        let core = Core::start_in_runtime_with(store, f, chrono_tz::UTC, media, prefs, publish);
        let core = Arc::new(core);
        this.set(Arc::downgrade(&core)).unwrap();
        let run = Run { core, n, ends };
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
        // Longer than the waits for an unconfirmed post, which run in paused time.
        if tokio::time::timeout(Duration::from_secs(60), wait)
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
        self.send_with(thread_ts, text, false);
    }

    /// A send with "Also send to the channel" as given.
    fn send_with(&self, thread_ts: Option<&str>, text: &str, broadcast: bool) {
        self.core.send(Command::Send {
            channel: "C1".into(),
            thread_ts: thread_ts.map(Into::into),
            text: text.into(),
            broadcast,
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

mod archived;
mod broadcast;
mod edit;
mod files;
mod held_files;
mod kept_files;
mod kept_text;
mod lost_send;
mod new_message;
mod pipeline;
mod recording;
mod recording_retry;
mod snippet;
