//! Runs one request (or a list of steps) against a session: resolves the user and the self-DM,
//! checks the request with [`policy::prepare`], makes sure a write only touches the tool's own
//! test messages, paces calls across processes and redacts the reply.

use crate::media;
use crate::pace::{MAX_LIMIT, Pacer};
use crate::pictures::{Letter, counts};
use crate::policy::{self, Ctx, Mode, PREFIX, Refusal, Step, is_own_draft, own_message_key};
use crate::press::{self, Approve, Button, CONFIRM_WAIT, DeviceOwner, Target};
use crate::redact::{Redactor, is_ts};
use crate::shape::{error_code, shape};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use slack_api::{Client, EDGE_SEARCH_COUNT, Error, MediaError, is_cookie_host};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use url::Url;

/// Most steps one `run` takes.
pub const MAX_STEPS: usize = 50;
/// Longest `Retry-After` the tool waits out before its one retry; a longer one fails.
pub const RETRY_WAIT: Duration = Duration::from_secs(10);
/// `run` starts no step and no retry wait crosses this time after the runner was made, so a
/// run ends within an agent's three minutes.
pub const RUN_DEADLINE: Duration = Duration::from_secs(150);

/// How a request failed. Neither variant carries a value from the session.
#[derive(Debug)]
pub enum Failure {
    Refused(Refusal),
    /// Slack, the transport or a local limit failed; `error` is a plain code.
    Api {
        error: String,
        retry_after: Option<u64>,
    },
}

impl From<Refusal> for Failure {
    fn from(r: Refusal) -> Self {
        Self::Refused(r)
    }
}

impl Failure {
    pub fn to_json(&self) -> Value {
        match self {
            Self::Refused(r) => json!({"ok": false, "refused": r.0}),
            Self::Api { error, retry_after } => {
                let mut v = json!({"ok": false, "error": error});
                if let Some(s) = retry_after {
                    v["retry_after_s"] = json!(s);
                }
                v
            }
        }
    }
}

pub struct Runner {
    client: Client,
    redactor: Redactor,
    pacer: Pacer,
    shape: bool,
    auth: Option<Value>,
    self_dm: Option<String>,
    /// Raw replies of earlier steps, for `$N/pointer` references. Memory only.
    replies: Vec<Value>,
    /// Modes of the earlier steps, alongside `replies`.
    modes: Vec<Mode>,
    /// [`RUN_DEADLINE`] after the runner was made, unless set.
    deadline: Instant,
    /// Outputs of finished `run` steps, shared with the CLI's watchdog so a hard stop still
    /// prints them.
    finished: Arc<Mutex<Vec<Value>>>,
    /// Whether [`Runner::press`] ran: once per runner, and the CLI makes one runner.
    pressed: bool,
}

impl Runner {
    pub fn new(client: Client, redactor: Redactor, pacer: Pacer) -> Self {
        Self {
            client,
            redactor,
            pacer,
            shape: false,
            auth: None,
            self_dm: None,
            replies: Vec::new(),
            modes: Vec::new(),
            deadline: Instant::now() + RUN_DEADLINE,
            finished: Arc::default(),
            pressed: false,
        }
    }

    /// Output the reply's key-path shape instead of the redacted tree.
    pub fn with_shape(mut self, on: bool) -> Self {
        self.shape = on;
        self
    }

    /// An `auth.test` reply already fetched (by the caller choosing the API base).
    pub fn with_auth(mut self, auth: Value) -> Self {
        self.auth = Some(auth);
        self
    }

    /// Every API call goes through here. Each attempt is admitted (paced and counted) by the
    /// shared pacer. A rate limit is recorded for every process at once; when its
    /// `Retry-After` is at most [`RETRY_WAIT`], the call waits it out and retries once.
    /// The client itself never retries (its cap is zero).
    pub async fn api(
        &mut self,
        method: &str,
        pairs: &[(String, String)],
    ) -> Result<Value, Failure> {
        let method = method.to_owned();
        let pairs = pairs.to_vec();
        self.retrying(move |c| {
            let (method, pairs) = (method.clone(), pairs.clone());
            async move {
                let params: Vec<(&str, &str)> = pairs
                    .iter()
                    .map(|(k, v)| (k.as_str(), v.as_str()))
                    .collect();
                c.raw(&method, &params).await
            }
        })
        .await
    }

    /// Runs one Slack request (`attempt` gets a clone of the client) with the shared pacing
    /// and the single retry. The retry wait never crosses the deadline and never exceeds
    /// [`RETRY_WAIT`] (also when another process recorded a longer limit).
    async fn retrying<T, F, Fut>(&mut self, mut attempt: F) -> Result<T, Failure>
    where
        F: FnMut(Client) -> Fut,
        Fut: std::future::Future<Output = slack_api::Result<T>>,
    {
        let mut retried = false;
        loop {
            // Waiting for another process's call ends at the deadline (`run_deadline`).
            let admitted = self.pacer.admit(self.deadline).await?;
            let result = attempt(self.client.clone()).await;
            // `limited` below takes the pace lock again: release it first.
            drop(admitted);
            match result {
                Err(Error::RateLimited { retry_after })
                    if !retried && retry_after <= RETRY_WAIT =>
                {
                    // The pacer refuses calls until the recorded time: wait past it.
                    let wait = self.pacer.limited(retry_after);
                    let too_long = wait > RETRY_WAIT + Duration::from_secs(1)
                        || Instant::now() + wait >= self.deadline;
                    if too_long {
                        return Err(api_failure(Error::RateLimited { retry_after: wait }));
                    }
                    tokio::time::sleep(wait).await;
                    retried = true;
                }
                r => return r.map_err(|e| self.failure(e)),
            }
        }
    }

    /// Sets the client (the CLI swaps in the team URL `auth.test` gave).
    pub fn set_client(&mut self, client: Client) {
        self.client = client;
    }

    /// Sets the deadline to `d` from now: `run` starts no step after it and no retry wait
    /// crosses it.
    pub fn with_run_deadline(mut self, d: Duration) -> Self {
        self.set_run_deadline(d);
        self
    }

    /// As [`Runner::with_run_deadline`], on a runner in use.
    pub fn set_run_deadline(&mut self, d: Duration) {
        self.deadline = Instant::now() + d;
    }

    fn failure(&self, e: Error) -> Failure {
        if let Error::RateLimited { retry_after } = &e {
            self.pacer.limited(*retry_after);
        }
        api_failure(e)
    }

    /// The signed-in user's id, from `auth.test`.
    pub async fn me(&mut self) -> Result<String, Failure> {
        if self.auth.is_none() {
            self.auth = Some(self.api("auth.test", &[]).await?);
        }
        self.auth
            .as_ref()
            .and_then(|a| a["user_id"].as_str())
            .map(String::from)
            .ok_or_else(|| Failure::Api {
                error: "auth_test_without_user_id".into(),
                retry_after: None,
            })
    }

    /// The self-DM's channel id: `conversations.open` with the user's own id.
    pub async fn self_dm(&mut self) -> Result<String, Failure> {
        if let Some(id) = &self.self_dm {
            return Ok(id.clone());
        }
        let me = self.me().await?;
        let opened = self
            .api(
                "conversations.open",
                &[("users".into(), me), ("return_im".into(), "true".into())],
            )
            .await?;
        let id = opened["channel"]["id"]
            .as_str()
            .map(String::from)
            .ok_or_else(|| Failure::Api {
                error: "conversations_open_without_channel".into(),
                retry_after: None,
            })?;
        self.self_dm = Some(id.clone());
        Ok(id)
    }

    /// Runs one request and returns its redacted reply.
    pub async fn step(&mut self, step: &Step) -> Result<Value, Failure> {
        // Refuse what the policy refuses before any call, the lookups below included.
        policy::prepare(step, &Ctx::placeholder(&self.modes))?;
        let dm = if step.needs_self_dm() {
            self.self_dm().await?
        } else {
            String::new()
        };
        let me = if step.needs_me() {
            self.me().await?
        } else {
            String::new()
        };
        let ctx = Ctx {
            self_dm: &dm,
            me: &me,
            replies: Some(&self.replies),
            earlier: &self.modes,
        };
        let pairs = policy::prepare(step, &ctx)?;
        let raw = match step.mode {
            Mode::Read => self.api(&step.method, &pairs).await?,
            Mode::SelfDm => {
                self.check_own_target(&step.method, &pairs, &dm).await?;
                if step.method == "files.upload" {
                    self.upload(&pairs).await?
                } else if policy::is_draft_method(&step.method) {
                    self.draft(&step.method, pairs, &dm).await?
                } else {
                    self.api(&step.method, &pairs).await?
                }
            }
        };
        let out = self.output(step.mode, &raw);
        self.replies.push(raw);
        self.modes.push(step.mode);
        Ok(out)
    }

    /// Runs at most [`MAX_STEPS`] steps in order and stops at the first failure, or before a
    /// step once the deadline has passed (`"error": "run_deadline"`). Each output is
    /// `{"step": i, ...}`.
    pub async fn run(&mut self, steps: &[Step]) -> (Vec<Value>, bool) {
        if steps.len() > MAX_STEPS {
            let f = Failure::from(Refusal::new(format!("run takes at most {MAX_STEPS} steps")));
            return (vec![f.to_json()], false);
        }
        for (i, step) in steps.iter().enumerate() {
            if Instant::now() >= self.deadline {
                self.finish(json!({"ok": false, "error": "run_deadline", "step": i}));
                return (self.finished(), false);
            }
            match self.step(step).await {
                Ok(v) => self.finish(json!({"step": i, "ok": true, "reply": v})),
                Err(f) => {
                    let mut v = f.to_json();
                    v["step"] = json!(i);
                    self.finish(v);
                    return (self.finished(), false);
                }
            }
        }
        (self.finished(), true)
    }

    /// The outputs of finished `run` steps so far, kept where a hard stop can print them.
    pub fn finished_steps(&self) -> Arc<Mutex<Vec<Value>>> {
        self.finished.clone()
    }

    fn finish(&self, v: Value) {
        self.finished
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(v);
    }

    fn finished(&self) -> Vec<Value> {
        self.finished
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// For a request on an existing message (an edit, a reaction, a reply in its thread, a read
    /// mark) or a scheduled message: fetches it from the self-DM and refuses unless its text
    /// starts with the test prefix.
    async fn check_own_target(
        &mut self,
        method: &str,
        pairs: &[(String, String)],
        dm: &str,
    ) -> Result<(), Failure> {
        let get = |k: &str| {
            pairs
                .iter()
                .find(|(key, _)| key == k)
                .map(|(_, v)| v.clone())
        };
        if method == "chat.deleteScheduledMessage" {
            let id = get("scheduled_message_id")
                .ok_or_else(|| Refusal::new("scheduled_message_id is required"))?;
            let list = self
                .api(
                    "chat.scheduledMessages.list",
                    &[("channel".into(), dm.into())],
                )
                .await?;
            let own = list["scheduled_messages"].as_array().is_some_and(|a| {
                a.iter()
                    .any(|m| m["id"] == id.as_str() && is_test_text(&m["text"]))
            });
            return own.then_some(()).ok_or_else(|| {
                Refusal::new("that scheduled message is not a test message of this tool").into()
            });
        }
        let Some((key, required)) = own_message_key(method) else {
            return Ok(());
        };
        let Some(ts) = get(key) else {
            return if required {
                Err(Refusal::new(format!("{key} is required")).into())
            } else {
                Ok(())
            };
        };
        match self.message(dm, &ts).await? {
            Some(m) if is_test_text(&m["text"]) => Ok(()),
            Some(_) => Err(Refusal::new(
                "that message is not a test message of this tool: only prefixed messages may be changed",
            )
            .into()),
            None => Err(Refusal::new("no message with that ts in the self-DM").into()),
        }
    }

    /// One message of a conversation, from its history or, for a thread reply, its thread.
    async fn message(&mut self, channel: &str, ts: &str) -> Result<Option<Value>, Failure> {
        let found = |reply: &Value| {
            reply["messages"]
                .as_array()
                .and_then(|a| a.iter().find(|m| m["ts"] == ts).cloned())
        };
        let mut window: Vec<(String, String)> = [
            ("channel", channel),
            ("latest", ts),
            ("oldest", ts),
            ("inclusive", "true"),
            ("limit", "1"),
        ]
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .to_vec();
        let history = self.api("conversations.history", &window).await?;
        if let Some(m) = found(&history) {
            return Ok(Some(m));
        }
        // A thread reply is not in the history: ask its thread.
        window.retain(|(k, _)| k != "limit");
        window.push(("ts".into(), ts.into()));
        Ok(found(&self.api("conversations.replies", &window).await?))
    }

    /// A `drafts.*` request whose form the policy built. A list keeps only the tool's own
    /// drafts, for the output and for references; an update or delete first finds the draft
    /// among them and takes its version from there.
    async fn draft(
        &mut self,
        method: &str,
        mut pairs: Vec<(String, String)>,
        dm: &str,
    ) -> Result<Value, Failure> {
        if method == "drafts.list" {
            let mut reply = self.api(method, &pairs).await?;
            let all = match reply["drafts"].take() {
                Value::Array(a) => a,
                _ => Vec::new(),
            };
            let total = all.len();
            let own: Vec<Value> = all.into_iter().filter(|d| is_own_draft(d, dm)).collect();
            return Ok(json!({"ok": true, "other_drafts_hidden": total - own.len(),
                "has_more": reply["has_more"], "drafts": own}));
        }
        if method != "drafts.create" {
            let own = self.own_draft(&pairs, dm).await?;
            let now = pairs.iter().any(|(k, _)| k == "client_last_updated_ts");
            pairs.retain(|(k, _)| k != "client_last_updated_ts");
            let version = if now {
                let t = since_epoch();
                format!("{}.{:06}", t.as_secs(), t.subsec_micros())
            } else {
                // Public clients pad the draft's six decimals to seven.
                format!("{own}0")
            };
            pairs.push(("client_last_updated_ts".into(), version));
        }
        if method != "drafts.delete" {
            pairs.push(("client_msg_id".into(), message_id()));
        }
        self.api(method, &pairs).await
    }

    /// The `last_updated_ts` of the draft `pairs` names, refused unless it is the tool's own.
    async fn own_draft(&mut self, pairs: &[(String, String)], dm: &str) -> Result<String, Failure> {
        let id = pairs
            .iter()
            .find(|(k, _)| k == "draft_id")
            .map(|(_, v)| v.clone())
            .ok_or_else(|| Refusal::new("draft_id is required"))?;
        let list = self.api("drafts.list", &policy::draft_list_form()).await?;
        list["drafts"]
            .as_array()
            .and_then(|a| a.iter().find(|d| d["id"] == id.as_str()))
            .filter(|d| is_own_draft(d, dm))
            .and_then(|d| d["last_updated_ts"].as_str())
            .filter(|t| is_ts(t))
            .map(String::from)
            .ok_or_else(|| Refusal::new("that draft is not a test draft of this tool").into())
    }

    /// Presses one button: fetches the message, asks the owner of this Mac to approve and sends
    /// `blocks.actions` once if he does. A second call is refused, whatever the first one did.
    /// Never retried: after a failure the press may still have landed.
    pub async fn press(&mut self, target: &Target) -> Result<Value, Failure> {
        self.press_with(target, &mut DeviceOwner).await
    }

    /// Private, so a caller cannot bring its own approval.
    async fn press_with(
        &mut self,
        target: &Target,
        approve: &mut dyn Approve,
    ) -> Result<Value, Failure> {
        if std::mem::replace(&mut self.pressed, true) {
            return Err(Refusal::new("one press per process").into());
        }
        self.me().await?;
        let own_team = self
            .auth
            .as_ref()
            .and_then(|a| a["team_id"].as_str())
            .unwrap_or_default()
            .to_owned();
        let message = self
            .message(&target.channel, &target.ts)
            .await?
            .ok_or_else(|| Refusal::new("no message with that ts in that conversation"))?;
        let button = Button::find(&message, target, &own_team)?;
        let left = self.deadline.saturating_duration_since(Instant::now());
        let confirmed = press::confirm(&button, approve, CONFIRM_WAIT.min(left))?;
        if Instant::now() >= self.deadline {
            return Err(Failure::Api {
                error: "run_deadline".into(),
                retry_after: None,
            });
        }
        let form = button.form(&confirmed, since_epoch().as_millis());
        let params: Vec<(&str, &str)> =
            form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let admitted = self.pacer.admit(self.deadline).await?;
        let client = self.client.clone().with_max_retry_wait(Duration::ZERO);
        let sent = client.raw(press::METHOD, &params).await;
        // `failure` may take the pace lock again: release it first.
        drop(admitted);
        let raw = sent.map_err(|e| self.failure(e))?;
        Ok(self.output(Mode::Read, &raw))
    }

    /// The composer's own people search for one letter, then `users.info` of the signed-in user
    /// to compare with, both as [`counts`]. The edge scope and the conversation the search names
    /// come from `client.userBoot`, as in the app. A failed `users.info` keeps the search counts.
    pub async fn edge_pictures(&mut self, query: &Letter) -> Result<Value, Failure> {
        let me = self.me().await?;
        let boot = self
            .retrying(|c| async move { c.user_boot().await })
            .await?;
        let scope = boot.edge_scope_id();
        let own_dm = boot.ims.iter().find(|c| c.user.as_ref() == Some(&me));
        let channel = own_dm.or_else(|| boot.all().next()).map(|c| c.id.as_str());
        let found = self
            .retrying(|c| async move {
                c.edge_users_search_raw(scope, query.as_str(), EDGE_SEARCH_COUNT, channel)
                    .await
            })
            .await?;
        let client = self.client.clone();
        let count = |users: &[Value]| counts(users, |url| client.may_load_media(url));
        let own = match self.api("users.info", &[("user".into(), me)]).await {
            Ok(reply) => count(std::slice::from_ref(&reply["user"])),
            Err(f) => f.to_json(),
        };
        Ok(json!({"ok": true, "edge_users_search": count(&found), "users_info_me": own}))
    }

    /// The files of the self-DM message at `ts`: their type facts, and each media URL fetched
    /// with the `d` cookie alone and described. Reads only; nothing of the files is printed.
    pub async fn media(&mut self, ts: &str) -> Result<Value, Failure> {
        let dm = self.self_dm().await?;
        let message = self
            .message(&dm, ts)
            .await?
            .ok_or_else(|| Refusal::new("no message with that ts in the self-DM"))?;
        let mut files = Vec::new();
        for file in message["files"]
            .as_array()
            .into_iter()
            .flatten()
            .take(media::MAX_FILES)
        {
            let mut out = media::facts(file);
            let mut fetched = Vec::new();
            for field in media::URL_FIELDS {
                if let Some(url) = file[field].as_str() {
                    let mut got = self.fetch(url.to_owned()).await?;
                    got["field"] = json!(field);
                    fetched.push(got);
                }
            }
            out["fetched"] = Value::Array(fetched);
            files.push(out);
        }
        Ok(json!({"ok": true, "files": files}))
    }

    /// One media URL, and what a playlist names first, up to [`media::PLAYLIST_DEPTH`].
    async fn fetch(&mut self, mut url: String) -> Result<Value, Failure> {
        let mut levels = Vec::new();
        loop {
            let slack_host = Url::parse(&url)
                .ok()
                .and_then(|u| u.host_str().map(is_cookie_host))
                .unwrap_or(false);
            // Paced and counted as an API call is.
            let admitted = self.pacer.admit(self.deadline).await?;
            let left = self.deadline.saturating_duration_since(Instant::now());
            let got =
                tokio::time::timeout(left, self.client.get_media(&url, media::MAX_BYTES)).await;
            drop(admitted);
            let mut next = None;
            let mut level = match got {
                Ok(Ok(m)) => {
                    let mut v = media::describe(&m.bytes);
                    v["ok"] = json!(true);
                    v["bytes"] = json!(m.bytes.len());
                    let kind = m.content_type.as_deref().and_then(|c| c.split(';').next());
                    v["content_type"] = json!(kind.map(media::token));
                    next = media::first_uri(&m.bytes)
                        .and_then(|u| Url::parse(&url).ok()?.join(u).ok())
                        .map(String::from);
                    v
                }
                // Its `Retry-After` is not passed on: hold every process for the longest.
                Ok(Err(MediaError::RateLimited { .. })) => {
                    let retry_after = MAX_LIMIT;
                    return Err(self.failure(Error::RateLimited { retry_after }));
                }
                Ok(Err(e)) => json!({"ok": false, "error": media_error(&e)}),
                Err(_) => json!({"ok": false, "error": "run_deadline"}),
            };
            level["slack_host"] = json!(slack_host);
            levels.push(level);
            match next {
                Some(n) if levels.len() <= media::PLAYLIST_DEPTH => url = n,
                _ => break,
            }
        }
        // Each level holds the one it led to.
        Ok(levels
            .into_iter()
            .rev()
            .reduce(|inner, mut outer| {
                outer["first"] = inner;
                outer
            })
            .unwrap_or_default())
    }

    fn output(&self, mode: Mode, raw: &Value) -> Value {
        if self.shape {
            return json!(shape(raw).lines().collect::<Vec<_>>());
        }
        self.redactor
            .clone()
            .self_dm(mode == Mode::SelfDm)
            .redact(raw)
    }

    /// `files.upload`, with pairs already checked and prefixed by the policy.
    async fn upload(&mut self, pairs: &[(String, String)]) -> Result<Value, Failure> {
        let get = |k: &str| {
            pairs
                .iter()
                .find(|(key, _)| key == k)
                .map(|(_, v)| v.as_str())
        };
        let content = get("content")
            .unwrap_or("rusty-slack live test file\n")
            .as_bytes()
            .to_vec();
        let filename = get("filename")
            .map(String::from)
            .unwrap_or_else(|| format!("{}file.txt", policy::FILE_PREFIX));
        let title = policy::prefixed(get("title").unwrap_or(&filename));
        let comment = policy::prefixed(get("initial_comment").unwrap_or(PREFIX));
        let channel = get("channel").unwrap_or_default().to_owned();
        let thread_ts = get("thread_ts").map(String::from);
        let len = content.len() as u64;
        let name = filename.clone();
        let slot = self
            .retrying(move |c| {
                let name = name.clone();
                async move { c.get_upload_url(&name, len, None).await }
            })
            .await?;
        let file_id = slot.file_id.clone();
        self.retrying(|c| {
            let (slot, content) = (slot.clone(), content.clone());
            async move {
                c.upload_bytes(&slot, std::io::Cursor::new(content), len, |_| {})
                    .await
            }
        })
        .await?;
        let files = [(file_id.clone(), title)];
        self.retrying(|c| {
            let (files, channel, thread_ts, comment) = (
                files.clone(),
                channel.clone(),
                thread_ts.clone(),
                comment.clone(),
            );
            async move {
                c.complete_upload(&files, Some(&channel), thread_ts.as_deref(), Some(&comment))
                    .await
            }
        })
        .await?;
        Ok(json!({"ok": true, "file": {"id": file_id}}))
    }
}

fn since_epoch() -> Duration {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
}

/// A fresh lower-case UUID v4 for `client_msg_id`. Unique, not secret.
fn message_id() -> String {
    let seed = format!("{}-{}", since_epoch().as_nanos(), std::process::id());
    let mut b = Sha256::digest(seed.as_bytes());
    b[6] = b[6] & 0x0f | 0x40;
    b[8] = b[8] & 0x3f | 0x80;
    let h = hex::encode(&b[..16]);
    format!(
        "{}-{}-{}-{}-{}",
        &h[..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..]
    )
}

fn is_test_text(v: &Value) -> bool {
    v.as_str().is_some_and(|t| t.starts_with(PREFIX))
}

/// A media error as a plain code.
fn media_error(e: &MediaError) -> String {
    match e {
        MediaError::NotAllowed => "not_allowed".into(),
        MediaError::TooManyRedirects => "too_many_redirects".into(),
        MediaError::TooLarge { .. } => "too_large".into(),
        MediaError::Status(s) => format!("http_status_{s}"),
        _ => "http_error".into(),
    }
}

/// A client error reduced to a plain code. Transport errors carry no URL or body.
pub fn api_failure(e: Error) -> Failure {
    let (error, retry_after) = match e {
        Error::InvalidAuth => ("invalid_auth".to_owned(), None),
        Error::RateLimited { retry_after } => {
            ("ratelimited".to_owned(), Some(retry_after.as_secs()))
        }
        Error::Slack { code } => (error_code(&code), None),
        Error::Http(e) => match e.status() {
            Some(s) => (format!("http_status_{}", s.as_u16()), None),
            None => ("http_error".to_owned(), None),
        },
        Error::Proxy(_) => ("proxy_failed".to_owned(), None),
        Error::Decode(_) => ("reply_not_json".to_owned(), None),
        Error::Status(s) => (format!("http_status_{s}"), None),
        Error::Stalled => ("stalled".to_owned(), None),
        Error::Unsupported => ("unsupported".to_owned(), None),
    };
    Failure::Api { error, retry_after }
}

#[cfg(test)]
mod tests;
