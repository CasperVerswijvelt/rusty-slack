//! Shared fake Slack source and helpers for the media tests. No network.

#![allow(dead_code)]

pub use slack_api::{
    AuthTest, Conversation, ConversationCounts, ConversationKind as ApiKind, Counts, File,
    HistoryPage, Media, MediaError, Message, Team, User, UserBoot,
};
pub use slack_core::*;
pub use slack_store::{Store, WorkspaceRecord};
pub use std::collections::HashMap;
pub use std::path::{Path, PathBuf};
pub use std::sync::atomic::{AtomicUsize, Ordering};
pub use std::sync::{Arc, Mutex};
pub use std::time::Duration;
pub use tokio::sync::{Notify, Semaphore};

pub const ME: &str = "U0";
pub const TS: &str = "1700000100.000100";
pub const OLD: &str = "1600000100.000100";

#[derive(Default)]
pub struct Fake {
    /// Answers by URL; a missing URL fails with status 404.
    pub media: HashMap<String, (Vec<u8>, Option<String>)>,
    /// `get_media` calls, by URL.
    pub calls: Arc<Mutex<Vec<String>>>,
    /// When set, `get_media` waits for a permit.
    pub gate: Option<Arc<Semaphore>>,
    pub in_flight: Arc<AtomicUsize>,
    pub max_in_flight: Arc<AtomicUsize>,
    /// URLs whose first fetch fails.
    pub fail_once: Mutex<Vec<String>>,
    pub files: Vec<File>,
    /// On the message `OLD`, which only `history_range` gives; without any there is none.
    pub old_files: Vec<File>,
    /// When set, `download_media` writes some bytes into `dest` and then never finishes.
    pub stall_download: bool,
    /// As `stall_download` for these URLs only.
    pub stall_urls: Vec<String>,
    /// Told when a download stalls, its bytes written.
    pub stalled: Arc<Notify>,
}

impl AppSource for Fake {}
impl slack_core::ChannelAdminSource for Fake {}
impl PeopleSource for Fake {}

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
                text: "files".into(),
                edited: false,
                reply_count: 0,
                thread_ts: None,
                latest_reply: None,
                reply_users: Vec::new(),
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
        let old = Message {
            ts: OLD.into(),
            user: Some(ME.into()),
            text: "old".into(),
            files: Some(self.old_files.clone()),
            ..Default::default()
        };
        Ok(HistoryPage {
            messages: match self.old_files.is_empty() {
                true => vec![],
                false => vec![old],
            },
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
    async fn delete_file(&self, _: &str) -> slack_api::Result<()> {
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
        if self.stall_download || self.stall_urls.iter().any(|u| u == url) {
            std::fs::write(dest, b"partial").unwrap();
            self.stalled.notify_one();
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
        if m.bytes.len() > max_bytes {
            return Err(MediaError::TooLarge { max_bytes });
        }
        // A folder that is not there fails the fetch, as it does the real client's.
        if std::fs::write(dest, &m.bytes).is_err() {
            return Err(MediaError::NotAllowed);
        }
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

pub fn user(id: &str) -> User {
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

pub fn store() -> Store {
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

/// A temp folder of this test's own, removed when the guard drops: keep it bound.
pub fn scratch() -> (tempfile::TempDir, std::path::PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().to_path_buf();
    (tmp, dir)
}

pub struct Run {
    pub core: Core,
    pub n: Arc<Notify>,
}

impl Run {
    pub async fn start(f: Fake, media: MediaOptions) -> Run {
        Run::start_on(store(), f, media).await
    }

    pub async fn start_on(store: Store, f: Fake, media: MediaOptions) -> Run {
        let n = Arc::new(Notify::new());
        let notify = n.clone();
        let core =
            Core::start_in_runtime(store, f, chrono_tz::UTC, media, move || notify.notify_one());
        let run = Run { core, n };
        run.until(|_, v| v.status == Status::Ready).await;
        run
    }

    pub async fn until(&self, pred: impl Fn(&Core, &ViewState) -> bool) {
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

    pub async fn settled(&self, key: &MediaKey) -> MediaState {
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

pub fn key(url: &str) -> MediaKey {
    MediaKey(url.into())
}

pub fn png(url: &str, bytes: &[u8]) -> (String, (Vec<u8>, Option<String>)) {
    (url.into(), (bytes.to_vec(), Some("image/png".into())))
}
