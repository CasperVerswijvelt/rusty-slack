//! Runs one request (or a list of steps) against a session: checks the policy, resolves
//! placeholders and references, paces calls and redacts the reply.

use crate::policy::{
    self, CHANNEL_KEYS, Mode, PREFIX, Refusal, SELF_REF_KEYS, USER_KEYS, check_method, guard_self,
};
use crate::redact::Redactor;
use crate::shape::{error_code, shape};
use serde_json::{Value, json};
use slack_api::{Client, Error};
use std::time::Duration;
use tokio::time::Instant;

/// Default gap between two API calls: about three calls a second at most.
pub const DEFAULT_GAP: Duration = Duration::from_millis(350);
/// Largest file `files.upload` posts.
const MAX_UPLOAD: usize = 1024 * 1024;
/// Methods that post text: they always get a `text` (so always the prefix).
const POSTS_TEXT: [&str; 4] = [
    "chat.postMessage",
    "chat.update",
    "chat.scheduleMessage",
    "chat.meMessage",
];

/// How a request failed. Neither variant carries a value from the session.
#[derive(Debug)]
pub enum Failure {
    Refused(Refusal),
    /// Slack or the transport failed; `error` is a plain code.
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

/// One step of `run`: `{"call": "<method>", "params": {...}}` or `{"self": ...}`.
pub struct Step {
    pub mode: Mode,
    pub method: String,
    pub params: Value,
}

impl Step {
    pub fn parse(v: &Value) -> Result<Self, Refusal> {
        let (mode, method) = match (v.get("call"), v.get("self")) {
            (Some(Value::String(m)), None) => (Mode::Read, m),
            (None, Some(Value::String(m))) => (Mode::SelfDm, m),
            _ => {
                return Err(Refusal::new(
                    "a step needs exactly one of \"call\" or \"self\"",
                ));
            }
        };
        Ok(Self {
            mode,
            method: method.clone(),
            params: v.get("params").cloned().unwrap_or_else(|| json!({})),
        })
    }
}

pub struct Runner {
    client: Client,
    redactor: Redactor,
    shape: bool,
    gap: Duration,
    last_call: Option<Instant>,
    auth: Option<Value>,
    self_dm: Option<String>,
    /// Raw replies of earlier steps, for `$N/pointer` references. Memory only.
    replies: Vec<Value>,
}

impl Runner {
    pub fn new(client: Client, redactor: Redactor) -> Self {
        Self {
            client,
            redactor,
            shape: false,
            gap: DEFAULT_GAP,
            last_call: None,
            auth: None,
            self_dm: None,
            replies: Vec::new(),
        }
    }

    /// Output the reply's key-path shape instead of the redacted tree.
    pub fn with_shape(mut self, on: bool) -> Self {
        self.shape = on;
        self
    }

    pub fn with_gap(mut self, gap: Duration) -> Self {
        self.gap = gap;
        self
    }

    /// An `auth.test` reply already fetched (by the caller choosing the API base).
    pub fn with_auth(mut self, auth: Value) -> Self {
        self.auth = Some(auth);
        self.last_call = Some(Instant::now());
        self
    }

    /// Every API call goes through here: paced, and retried once after `Retry-After` (by the
    /// client, capped at a minute).
    pub async fn api(
        &mut self,
        method: &str,
        pairs: &[(String, String)],
    ) -> Result<Value, Failure> {
        self.pace().await;
        let params: Vec<(&str, &str)> = pairs
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        self.client.raw(method, &params).await.map_err(api_failure)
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
        check_method(step.mode, &step.method)?;
        let mut params = step.params.clone();
        let Value::Object(map) = &mut params else {
            return Err(Refusal::new("params must be a JSON object").into());
        };
        if step.mode == Mode::SelfDm && POSTS_TEXT.contains(&step.method.as_str()) {
            map.entry("text").or_insert_with(|| json!(""));
        }
        for (k, v) in map.iter_mut() {
            if let Some(resolved) = self.reference(step.mode, k, v)? {
                *v = resolved;
            }
            if CHANNEL_KEYS.contains(&k.as_str()) && v == "self" {
                *v = json!(self.self_dm().await?);
            }
            if USER_KEYS.contains(&k.as_str()) && v == "me" {
                *v = json!(self.me().await?);
            }
        }
        let mut pairs = policy::to_pairs(&params)?;
        let raw = match step.mode {
            Mode::Read => self.api(&step.method, &pairs).await?,
            Mode::SelfDm => {
                let dm = self.self_dm().await?;
                if step.method == "files.upload" {
                    pairs.push(("channel".into(), dm.clone()));
                    guard_self(&mut pairs, &dm)?;
                    self.upload(&pairs).await?
                } else {
                    guard_self(&mut pairs, &dm)?;
                    self.api(&step.method, &pairs).await?
                }
            }
        };
        let out = self.output(step.mode, &raw);
        self.replies.push(raw);
        Ok(out)
    }

    /// Runs steps in order and stops at the first failure. Each output is
    /// `{"step": i, ...}`.
    pub async fn run(&mut self, steps: &[Value]) -> (Vec<Value>, bool) {
        let mut out = Vec::new();
        for (i, s) in steps.iter().enumerate() {
            let result = match Step::parse(s) {
                Ok(step) => self.step(&step).await,
                Err(r) => Err(r.into()),
            };
            match result {
                Ok(v) => out.push(json!({"step": i, "ok": true, "reply": v})),
                Err(f) => {
                    let mut v = f.to_json();
                    v["step"] = json!(i);
                    out.push(v);
                    return (out, false);
                }
            }
        }
        (out, true)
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

    /// A `"$N/json/pointer"` value, taken from the raw reply of step N. In `self` mode only
    /// id and timestamp parameters may be filled this way, and only with plain tokens.
    fn reference(&self, mode: Mode, key: &str, v: &Value) -> Result<Option<Value>, Refusal> {
        let Some(rest) = v.as_str().and_then(|s| s.strip_prefix('$')) else {
            return Ok(None);
        };
        let split = rest.find('/').unwrap_or(rest.len());
        let Ok(n) = rest[..split].parse::<usize>() else {
            return Ok(None);
        };
        if mode == Mode::SelfDm && !SELF_REF_KEYS.contains(&key) {
            return Err(Refusal::new(format!(
                "{key} cannot take a reference in self mode"
            )));
        }
        let reply = self
            .replies
            .get(n)
            .ok_or_else(|| Refusal::new(format!("no reply from step {n}")))?;
        let found = reply
            .pointer(&rest[split..])
            .ok_or_else(|| Refusal::new(format!("{key}: pointer matches nothing in step {n}")))?;
        let value = match found {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        if mode == Mode::SelfDm
            && !(value.len() <= 64
                && value
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '=')))
        {
            return Err(Refusal::new(format!(
                "{key}: a self-mode reference must be an id or a timestamp"
            )));
        }
        Ok(Some(json!(value)))
    }

    /// `files.upload`: `filename`, `content` (text), `title`, `initial_comment`, `thread_ts`.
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
        if content.len() > MAX_UPLOAD {
            return Err(Refusal::new("content is larger than 1 MB").into());
        }
        let filename = get("filename").unwrap_or("rusty-slack-test.txt").to_owned();
        let title = policy::prefixed(get("title").unwrap_or(&filename));
        let comment = policy::prefixed(get("initial_comment").unwrap_or(PREFIX));
        let channel = get("channel").unwrap_or_default().to_owned();
        let thread_ts = get("thread_ts").map(String::from);
        let len = content.len() as u64;
        self.pace().await;
        let slot = self
            .client
            .get_upload_url(&filename, len)
            .await
            .map_err(api_failure)?;
        let file_id = slot.file_id.clone();
        self.client
            .upload_bytes(&slot, std::io::Cursor::new(content), len, |_| {})
            .await
            .map_err(api_failure)?;
        self.pace().await;
        self.client
            .complete_upload(
                &[(file_id.clone(), title)],
                &channel,
                thread_ts.as_deref(),
                Some(&comment),
            )
            .await
            .map_err(api_failure)?;
        Ok(json!({"ok": true, "file": {"id": file_id}}))
    }

    /// Waits until `gap` has passed since the previous call.
    async fn pace(&mut self) {
        if let Some(last) = self.last_call {
            tokio::time::sleep_until(last + self.gap).await;
        }
        self.last_call = Some(Instant::now());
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
        Error::Http(_) => ("http_error".to_owned(), None),
        Error::Decode(_) => ("reply_not_json".to_owned(), None),
        Error::Status(s) => (format!("http_status_{s}"), None),
        Error::Stalled => ("stalled".to_owned(), None),
        Error::Unsupported => ("unsupported".to_owned(), None),
    };
    Failure::Api { error, retry_after }
}
