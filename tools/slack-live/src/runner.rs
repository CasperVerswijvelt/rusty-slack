//! Runs one request (or a list of steps) against a session: resolves the user and the self-DM,
//! checks the request with [`policy::prepare`], makes sure a write only touches the tool's own
//! test messages, paces calls across processes and redacts the reply.

use crate::pace::Pacer;
use crate::policy::{self, Ctx, Mode, PREFIX, Refusal, Step, own_message_key};
use crate::redact::Redactor;
use crate::shape::{error_code, shape};
use serde_json::{Value, json};
use slack_api::{Client, Error};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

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
        self.deadline = Instant::now() + d;
        self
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
        let found = |reply: &Value| {
            reply["messages"]
                .as_array()
                .and_then(|a| a.iter().find(|m| m["ts"] == ts.as_str()).cloned())
        };
        let window = |ts: &str| {
            vec![
                ("channel".to_owned(), dm.to_owned()),
                ("latest".to_owned(), ts.to_owned()),
                ("oldest".to_owned(), ts.to_owned()),
                ("inclusive".to_owned(), "true".to_owned()),
                ("limit".to_owned(), "1".to_owned()),
            ]
        };
        let history = self.api("conversations.history", &window(&ts)).await?;
        let mut message = found(&history);
        if message.is_none() {
            // A thread reply is not in the history: ask its thread.
            let mut p = window(&ts);
            p.push(("ts".into(), ts.clone()));
            p.retain(|(k, _)| k != "limit");
            let replies = self.api("conversations.replies", &p).await?;
            message = found(&replies);
        }
        match message {
            Some(m) if is_test_text(&m["text"]) => Ok(()),
            Some(_) => Err(Refusal::new(
                "that message is not a test message of this tool: only prefixed messages may be changed",
            )
            .into()),
            None => Err(Refusal::new("no message with that ts in the self-DM").into()),
        }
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
                async move { c.get_upload_url(&name, len).await }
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

fn is_test_text(v: &Value) -> bool {
    v.as_str().is_some_and(|t| t.starts_with(PREFIX))
}

/// A client error reduced to a plain code. Transport errors carry no URL or body.
pub fn api_failure(e: Error) -> Failure {
    let (error, retry_after) = match e {
        Error::InvalidAuth => ("invalid_auth".to_owned(), None),
        Error::RateLimited { retry_after } => {
            ("ratelimited".to_owned(), Some(retry_after.as_secs()))
        }
        Error::Slack { code } => (error_code(&code), None),
        Error::Http(_) => ("http_error".to_owned(), None),
        Error::Decode(_) => ("reply_not_json".to_owned(), None),
        Error::Status(s) => (format!("http_status_{s}"), None),
        Error::Stalled => ("stalled".to_owned(), None),
        Error::Unsupported => ("unsupported".to_owned(), None),
    };
    Failure::Api { error, retry_after }
}
