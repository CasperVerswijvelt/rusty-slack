//! What the tool may call. `call` runs read methods only; `self` runs writes (and a few reads)
//! confined to the signed-in user's self-DM, each method with its own parameter allowlist, and
//! every posted text prefixed. [`prepare`] is pure: the CLI runs it with placeholder ids before
//! the session is read, so a refused request never reads the Keychain or calls Slack.

use crate::strict;
use serde_json::{Value, json};

/// Starts every text the tool posts, and marks the self-DM text a reply may show.
pub const PREFIX: &str = "[rusty-slack test]";
/// Starts the name of every file the tool uploads.
pub const FILE_PREFIX: &str = "rusty-slack-test-";

/// Read methods for `call`. Never `users.list` (it can log a session out on Enterprise Grid).
pub const READS: &[&str] = &[
    "activity.feed",
    "auth.test",
    "bookmarks.list",
    "chat.getPermalink",
    "chat.scheduledMessages.list",
    "client.appCommands",
    "client.counts",
    "client.userBoot",
    "commands.list",
    "conversations.history",
    "conversations.info",
    "conversations.list",
    "conversations.members",
    "conversations.replies",
    "dnd.info",
    "dnd.teamInfo",
    "emoji.list",
    "files.info",
    "files.list",
    "messages.list",
    "permissions.info",
    "pins.list",
    "reactions.get",
    "saved.list",
    "search.messages",
    "search.modules",
    "stars.list",
    "subscriptions.thread.getView",
    "team.info",
    "usergroups.list",
    "users.channelSections.list",
    "users.conversations",
    "users.getPresence",
    "users.info",
    "users.prefs.get",
    "users.profile.get",
];

/// Reads that take only these parameters. The other reads take any: their reply is redacted.
const READ_PARAMS: &[(&str, &[&str])] = &[("stars.list", &["count", "page", "limit", "cursor"])];

/// Methods for `self` and the only parameters each may take. `files.upload` is the tool's own
/// upload flow (`files.getUploadURLExternal`, the POST, `files.completeUploadExternal`). No
/// `file`, `file_comment`, `attachments`, `link_names` or `parse` anywhere.
pub const SELF_METHODS: &[(&str, &[&str])] = &[
    ("chat.delete", &["channel", "ts"]),
    ("chat.deleteAttachment", &["channel", "ts", "attachment"]),
    (
        "chat.deleteScheduledMessage",
        &["channel", "scheduled_message_id"],
    ),
    ("chat.getPermalink", &["channel", "message_ts"]),
    ("chat.meMessage", &["channel", "text"]),
    (
        "chat.postMessage",
        &[
            "channel",
            "text",
            "blocks",
            "thread_ts",
            "reply_broadcast",
            "unfurl_links",
            "unfurl_media",
            "mrkdwn",
        ],
    ),
    (
        "chat.scheduleMessage",
        &[
            "channel",
            "text",
            "blocks",
            "post_at",
            "thread_ts",
            "reply_broadcast",
        ],
    ),
    (
        "chat.scheduledMessages.list",
        &["channel", "latest", "oldest", "limit", "cursor"],
    ),
    ("chat.update", &["channel", "ts", "text", "blocks"]),
    (
        "conversations.history",
        &[
            "channel",
            "latest",
            "oldest",
            "inclusive",
            "limit",
            "cursor",
        ],
    ),
    ("conversations.info", &["channel"]),
    ("conversations.mark", &["channel", "ts"]),
    (
        "conversations.replies",
        &[
            "channel",
            "ts",
            "latest",
            "oldest",
            "inclusive",
            "limit",
            "cursor",
        ],
    ),
    ("drafts.create", &["destinations", "text", "date_scheduled"]),
    ("drafts.delete", &["draft_id", "client_last_updated_ts"]),
    ("drafts.list", &[]),
    (
        "drafts.update",
        &[
            "draft_id",
            "destinations",
            "text",
            "date_scheduled",
            "client_last_updated_ts",
        ],
    ),
    (
        "files.upload",
        &[
            "channel",
            "content",
            "filename",
            "title",
            "initial_comment",
            "thread_ts",
        ],
    ),
    ("pins.add", &["channel", "timestamp"]),
    ("pins.list", &["channel"]),
    ("pins.remove", &["channel", "timestamp"]),
    ("reactions.add", &["channel", "name", "timestamp"]),
    ("reactions.get", &["channel", "timestamp", "full"]),
    ("reactions.remove", &["channel", "name", "timestamp"]),
    ("saved.add", &["item_type", "item_id", "ts", "date_due"]),
    ("saved.delete", &["item_type", "item_id", "ts"]),
    (
        "saved.update",
        &["item_type", "item_id", "ts", "mark", "date_due"],
    ),
    (
        "subscriptions.thread.mark",
        &["channel", "thread_ts", "ts", "read"],
    ),
];

/// Requests that act on one existing self-DM message, the parameter naming it, and whether
/// that parameter is required. The tool fetches that message first and refuses unless its text
/// starts with [`PREFIX`]: Casper keeps notes in his self-DM, and the tool must never change,
/// pin, react to, save, delete, reply to or mark one of them.
pub const OWN_MESSAGE_ONLY: [(&str, &str, bool); 15] = [
    ("chat.update", "ts", true),
    ("chat.delete", "ts", true),
    ("chat.deleteAttachment", "ts", true),
    ("pins.add", "timestamp", true),
    ("pins.remove", "timestamp", true),
    ("reactions.add", "timestamp", true),
    ("reactions.remove", "timestamp", true),
    ("saved.add", "ts", true),
    ("saved.update", "ts", true),
    ("saved.delete", "ts", true),
    ("conversations.mark", "ts", true),
    ("subscriptions.thread.mark", "thread_ts", true),
    ("chat.postMessage", "thread_ts", false),
    ("chat.scheduleMessage", "thread_ts", false),
    ("files.upload", "thread_ts", false),
];

/// Parameters that name a conversation. In `self` mode each must be the self-DM.
pub const CHANNEL_KEYS: [&str; 3] = ["channel", "channel_id", "item_id"];
/// Parameters that name a user; `"me"` stands for the signed-in user.
pub const USER_KEYS: [&str; 2] = ["user", "users"];
/// Parameters whose text is posted and so gets the prefix.
const TEXT_KEYS: [&str; 3] = ["text", "initial_comment", "title"];
/// The only parameters a `self` step may fill from an earlier reply: ids and timestamps, never
/// text, so no read content can be copied into the self-DM and read back unredacted.
pub const SELF_REF_KEYS: [&str; 10] = [
    "draft_id",
    "ts",
    "thread_ts",
    "timestamp",
    "message_ts",
    "scheduled_message_id",
    "latest",
    "oldest",
    "cursor",
    "attachment",
];
/// Largest file `files.upload` posts.
pub const MAX_UPLOAD: usize = 1024 * 1024;
/// Methods that post text: they always get a `text` (so always the prefix).
const POSTS_TEXT: [&str; 4] = [
    "chat.postMessage",
    "chat.update",
    "chat.scheduleMessage",
    "chat.meMessage",
];
/// Stand-ins for the self-DM and the user's id when checking a request before the session is read.
pub const PLACEHOLDER_DM: &str = "D0PLACEHOLDER0";
pub const PLACEHOLDER_ME: &str = "U0PLACEHOLDER0";
/// Stand-in for a reference's value before any reply exists: a valid timestamp.
const PLACEHOLDER_REF: &str = "1700000000.000000";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// `call`: allowlisted reads, redacted.
    Read,
    /// `self`: writes and reads in the self-DM only.
    SelfDm,
}

/// Why a request was refused before anything was sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal(pub String);

impl Refusal {
    pub fn new(reason: impl Into<String>) -> Self {
        Self(reason.into())
    }
}

/// One request: `{"call": "<method>", "params": {...}}` or `{"self": ...}`.
#[derive(Debug, Clone)]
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
        if let Value::Object(m) = v
            && m.keys()
                .any(|k| !matches!(k.as_str(), "call" | "self" | "params"))
        {
            return Err(Refusal::new(
                "a step takes only \"call\" or \"self\", and \"params\"",
            ));
        }
        Ok(Self {
            mode,
            method: method.clone(),
            params: v.get("params").cloned().unwrap_or_else(|| json!({})),
        })
    }

    /// Whether the request names the self-DM (`self` mode, or `"self"` in a channel param).
    pub fn needs_self_dm(&self) -> bool {
        self.mode == Mode::SelfDm || self.has_placeholder(&CHANNEL_KEYS, "self")
    }

    pub fn needs_me(&self) -> bool {
        self.has_placeholder(&USER_KEYS, "me")
    }

    fn has_placeholder(&self, keys: &[&str], word: &str) -> bool {
        self.params
            .as_object()
            .is_some_and(|m| keys.iter().any(|k| m.get(*k).is_some_and(|v| v == word)))
    }
}

/// The parameter allowlist of a `self` method.
pub fn self_params(method: &str) -> Option<&'static [&'static str]> {
    SELF_METHODS
        .iter()
        .find(|(m, _)| *m == method)
        .map(|(_, p)| *p)
}

pub fn check_method(mode: Mode, method: &str) -> Result<(), Refusal> {
    let ok = match mode {
        Mode::Read => READS.contains(&method),
        Mode::SelfDm => self_params(method).is_some(),
    };
    if ok {
        return Ok(());
    }
    let hint = match mode {
        Mode::Read if self_params(method).is_some() => ": writes go through `self`",
        _ => "",
    };
    let list = match mode {
        Mode::Read => "read",
        Mode::SelfDm => "self-DM",
    };
    Err(Refusal::new(format!(
        "method {method} is not on the {list} allowlist{hint}"
    )))
}

/// What [`prepare`] resolves placeholders and references with.
pub struct Ctx<'a> {
    pub self_dm: &'a str,
    pub me: &'a str,
    /// Raw replies of the earlier steps; `None` when checking before the session is read
    /// (a reference then stands for a valid timestamp).
    pub replies: Option<&'a [Value]>,
    /// The modes of the earlier steps (so its length is this step's index). References point
    /// only to earlier steps, and a `self` step only to earlier `self` steps.
    pub earlier: &'a [Mode],
}

impl<'a> Ctx<'a> {
    /// The context used before the session is read.
    pub fn placeholder(earlier: &'a [Mode]) -> Self {
        Self {
            self_dm: PLACEHOLDER_DM,
            me: PLACEHOLDER_ME,
            replies: None,
            earlier,
        }
    }
}

/// Checks a request and turns it into form pairs: method and parameter allowlists, references,
/// placeholders, and for `self` the channel guard and the text prefix.
pub fn prepare(step: &Step, ctx: &Ctx) -> Result<Vec<(String, String)>, Refusal> {
    check_method(step.mode, &step.method)?;
    let mut params = step.params.clone();
    let Value::Object(map) = &mut params else {
        return Err(Refusal::new("params must be a JSON object"));
    };
    if step.mode == Mode::Read
        && let Some((_, allowed)) = READ_PARAMS.iter().find(|(m, _)| *m == step.method)
        && let Some(k) = map.keys().find(|k| !allowed.contains(&k.as_str()))
    {
        return Err(Refusal::new(format!(
            "parameter {k} is not allowed for {}",
            step.method
        )));
    }
    if step.mode == Mode::SelfDm {
        let allowed = self_params(&step.method).unwrap_or(&[]);
        if let Some(k) = map.keys().find(|k| !allowed.contains(&k.as_str())) {
            return Err(Refusal::new(format!(
                "parameter {k} is not allowed for self {}",
                step.method
            )));
        }
        // Drafts name the self-DM inside a JSON parameter and have their own guard.
        if is_draft_method(&step.method) {
            return prepare_draft(step, map, ctx);
        }
        if POSTS_TEXT.contains(&step.method.as_str()) {
            map.entry("text").or_insert_with(|| json!(""));
        }
        if step.method == "files.upload" {
            map.entry("channel").or_insert_with(|| json!("self"));
            map.entry("initial_comment").or_insert_with(|| json!(""));
        }
    }
    for (k, v) in map.iter_mut() {
        if let Some(resolved) = reference(step.mode, k, v, ctx)? {
            *v = json!(resolved);
        }
        if CHANNEL_KEYS.contains(&k.as_str()) && v == "self" {
            *v = json!(ctx.self_dm);
        }
        if USER_KEYS.contains(&k.as_str()) && v == "me" {
            *v = json!(ctx.me);
        }
    }
    let mut pairs = to_pairs(&params)?;
    if step.mode == Mode::SelfDm {
        guard_self(&step.method, &mut pairs, ctx.self_dm)?;
    }
    Ok(pairs)
}

/// The `drafts.*` family: a scheduled message is a draft with a send time.
pub fn is_draft_method(method: &str) -> bool {
    method.starts_with("drafts.")
}

/// The form of `drafts.list`.
pub fn draft_list_form() -> Vec<(String, String)> {
    vec![
        ("is_active".into(), "true".into()),
        ("limit".into(), "100".into()),
    ]
}

/// Checks a `drafts.*` request and builds its form. The destination must be exactly the
/// self-DM, the text becomes one prefixed rich_text block, and a send time is required (no
/// unscheduled drafts). The runner adds the message id and, for a draft it verified as its
/// own, the draft's version. Shapes: docs/reference/drafts-and-actions.md.
fn prepare_draft(
    step: &Step,
    map: &serde_json::Map<String, Value>,
    ctx: &Ctx,
) -> Result<Vec<(String, String)>, Refusal> {
    let mut out: Vec<(String, String)> = Vec::new();
    if step.method == "drafts.list" {
        return Ok(draft_list_form());
    }
    for (k, v) in map {
        let resolved = reference(step.mode, k, v, ctx)?;
        match k.as_str() {
            "draft_id" => {
                let id = resolved
                    .or_else(|| v.as_str().map(String::from))
                    .filter(|id| ref_value_ok(id))
                    .ok_or_else(|| Refusal::new("draft_id must be a draft id"))?;
                out.push((k.clone(), id));
            }
            "destinations" => {
                only_self_dm(v, ctx.self_dm)?;
                let v = json!([{"channel_id": ctx.self_dm}]);
                out.push((k.clone(), v.to_string()));
            }
            "text" => {
                let text = v
                    .as_str()
                    .ok_or_else(|| Refusal::new("text must be a string"))?;
                if foreign_ids(text).any(|id| id != ctx.self_dm) {
                    return Err(Refusal::new(
                        "text mentions a conversation, file or workspace other than the self-DM",
                    ));
                }
                let blocks = json!([{"type": "rich_text", "elements": [{"type": "rich_text_section",
                    "elements": [{"type": "text", "text": prefixed(text)}]}]}]);
                out.push(("blocks".into(), blocks.to_string()));
            }
            "date_scheduled" => {
                let at = v
                    .as_u64()
                    .filter(|t| (1_000_000_000..10_000_000_000).contains(t))
                    .ok_or_else(|| Refusal::new("date_scheduled must be a time in unix seconds"))?;
                out.push((k.clone(), at.to_string()));
            }
            // Only the escape hatch for an unconfirmed detail; the runner fills in the time.
            "client_last_updated_ts" if v == "now" => out.push((k.clone(), "now".into())),
            _ => {
                return Err(Refusal::new(format!(
                    "{k} can only be \"now\", or left out"
                )));
            }
        }
    }
    let required: &[&str] = match step.method.as_str() {
        "drafts.create" => &["destinations", "blocks", "date_scheduled"],
        "drafts.update" => &["draft_id", "destinations", "blocks", "date_scheduled"],
        _ => &["draft_id"],
    };
    if let Some(k) = required.iter().find(|k| !out.iter().any(|(o, _)| o == *k)) {
        let k = if *k == "blocks" { "text" } else { k };
        return Err(Refusal::new(format!("{k} is required")));
    }
    if step.method != "drafts.delete" {
        out.push(("file_ids".into(), "[]".into()));
        out.push(("is_from_composer".into(), "true".into()));
    }
    Ok(out)
}

/// Refuses `destinations` (JSON, or a string holding it) unless it is exactly
/// `[{"channel_id": <self-DM>}]`: no second entry, no other key, no repeated key.
fn only_self_dm(v: &Value, self_dm: &str) -> Result<(), Refusal> {
    let parsed = match v {
        Value::String(s) => strict::parse(s)?,
        other => other.clone(),
    };
    if parsed == json!([{"channel_id": "self"}]) || parsed == json!([{"channel_id": self_dm}]) {
        return Ok(());
    }
    Err(Refusal::new(
        "destinations must be exactly [{\"channel_id\": \"self\"}]",
    ))
}

/// Whether a draft from `drafts.list` is the tool's own: live, addressed to the self-DM alone
/// (not a thread) and starting with [`PREFIX`].
pub fn is_own_draft(d: &Value, self_dm: &str) -> bool {
    let to_self_dm = d["destinations"].as_array().is_some_and(|a| {
        a.len() == 1
            && a[0]["channel_id"] == self_dm
            && a[0]
                .as_object()
                .is_some_and(|m| m.keys().all(|k| k == "channel_id" || k == "user_ids"))
    });
    to_self_dm
        && d["is_sent"] != true
        && d["is_deleted"] != true
        && d.pointer("/blocks/0/elements/0/elements/0/text")
            .and_then(Value::as_str)
            .is_some_and(|t| t.starts_with(PREFIX))
}

/// Refuses steps a gateway recording may not run beside it: anything but `self` steps, and
/// `drafts.*`.
pub fn check_recording_steps(steps: &[Step]) -> Result<(), Refusal> {
    match steps
        .iter()
        .find(|s| s.mode != Mode::SelfDm || is_draft_method(&s.method))
    {
        Some(s) => Err(Refusal::new(format!(
            "{} cannot run during a recording: only self steps, without drafts",
            s.method
        ))),
        None => Ok(()),
    }
}

/// A `"$N/json/pointer"` value, from the raw reply of an earlier step N. In `self` mode only id
/// and timestamp parameters may take one, and only a plain token (see [`ref_value_ok`]).
fn reference(mode: Mode, key: &str, v: &Value, ctx: &Ctx) -> Result<Option<String>, Refusal> {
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
    let Some(&from) = ctx.earlier.get(n) else {
        return Err(Refusal::new(format!(
            "{key}: step {} can only refer to an earlier step",
            ctx.earlier.len()
        )));
    };
    // A read reply never feeds a write: the self-DM only takes ids it produced itself.
    if mode == Mode::SelfDm && from != Mode::SelfDm {
        return Err(Refusal::new(format!(
            "{key}: a self step can only refer to an earlier self step"
        )));
    }
    let Some(replies) = ctx.replies else {
        return Ok(Some(PLACEHOLDER_REF.to_owned()));
    };
    let reply = replies
        .get(n)
        .ok_or_else(|| Refusal::new(format!("no reply from step {n}")))?;
    let found = reply
        .pointer(&rest[split..])
        .ok_or_else(|| Refusal::new(format!("{key}: pointer matches nothing in step {n}")))?;
    let value = match found {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    if mode == Mode::SelfDm && !ref_value_ok(&value) {
        return Err(Refusal::new(format!(
            "{key}: a self-mode reference must be an id or a timestamp"
        )));
    }
    Ok(Some(value))
}

/// A value a `self` reference may carry: at most 64 ASCII letters, digits, `.`, `_`, `-`, `=`.
pub fn ref_value_ok(v: &str) -> bool {
    !v.is_empty()
        && v.len() <= 64
        && v.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '='))
}

/// A JSON params object as form pairs: strings as they are, other values as JSON.
pub fn to_pairs(params: &Value) -> Result<Vec<(String, String)>, Refusal> {
    let Value::Object(m) = params else {
        return Err(Refusal::new("params must be a JSON object"));
    };
    Ok(m.iter()
        .map(|(k, v)| {
            let v = match v {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            (k.clone(), v)
        })
        .collect())
}

/// Checks a `self` request and prefixes its text. Every channel parameter must be `self_dm`,
/// at least one must be given, and no parameter may mention another conversation, file or
/// workspace id.
pub fn guard_self(
    method: &str,
    pairs: &mut [(String, String)],
    self_dm: &str,
) -> Result<(), Refusal> {
    let allowed = self_params(method)
        .ok_or_else(|| Refusal::new(format!("method {method} is not on the self-DM allowlist")))?;
    if let Some((k, _)) = pairs.iter().find(|(k, _)| !allowed.contains(&k.as_str())) {
        return Err(Refusal::new(format!(
            "parameter {k} is not allowed for self {method}"
        )));
    }
    let mut named = false;
    for (k, v) in pairs.iter() {
        if CHANNEL_KEYS.contains(&k.as_str()) {
            if v != self_dm {
                return Err(Refusal::new(format!(
                    "{k} must be the self-DM (pass \"self\")"
                )));
            }
            named = true;
        }
        if k == "item_type" && v != "message" {
            return Err(Refusal::new("item_type must be \"message\""));
        }
    }
    if !named {
        return Err(Refusal::new(
            "self requests must name the self-DM: add \"channel\": \"self\"",
        ));
    }
    for (k, v) in pairs.iter() {
        // JSON escapes can hide an id: look at what `blocks` says once parsed.
        let foreign = if k == "blocks" {
            mentions_foreign(&strict::parse(v)?, self_dm)
        } else {
            foreign_ids(v).any(|id| id != self_dm)
        };
        if foreign {
            return Err(Refusal::new(format!(
                "{k} mentions a conversation, file or workspace other than the self-DM"
            )));
        }
    }
    if pairs
        .iter()
        .any(|(k, v)| k == "content" && v.len() > MAX_UPLOAD)
    {
        return Err(Refusal::new("content is larger than 1 MB"));
    }
    for (k, v) in pairs.iter_mut() {
        if TEXT_KEYS.contains(&k.as_str()) {
            *v = prefixed(v);
        } else if k == "filename" {
            if !v.starts_with(FILE_PREFIX) {
                *v = format!("{FILE_PREFIX}{v}");
            }
        } else if k == "blocks" {
            *v = prefixed_blocks(v)?;
        }
    }
    Ok(())
}

/// The parameter naming the message `method` acts on, and whether it is required
/// ([`OWN_MESSAGE_ONLY`]).
pub fn own_message_key(method: &str) -> Option<(&'static str, bool)> {
    OWN_MESSAGE_ONLY
        .iter()
        .find(|(m, _, _)| *m == method)
        .map(|(_, k, required)| (*k, *required))
}

/// `text` with the prefix in front, unless it already starts with it.
pub fn prefixed(text: &str) -> String {
    if text.starts_with(PREFIX) {
        text.to_owned()
    } else if text.is_empty() {
        PREFIX.to_owned()
    } else {
        format!("{PREFIX} {text}")
    }
}

/// Blocks with a prefix line always first.
fn prefixed_blocks(raw: &str) -> Result<String, Refusal> {
    let Ok(Value::Array(mut blocks)) = strict::parse(raw) else {
        return Err(Refusal::new("blocks must be a JSON array"));
    };
    blocks.insert(
        0,
        json!({"type": "rich_text", "elements": [{"type": "rich_text_section",
            "elements": [{"type": "text", "text": PREFIX}]}]}),
    );
    Ok(Value::Array(blocks).to_string())
}

/// Ids of conversations (`C`, `D`, `G`), files (`F`) and workspaces or enterprise users (`W`)
/// anywhere in `s`, including inside mentions (`<#C123…>`) and JSON.
fn foreign_ids(s: &str) -> impl Iterator<Item = &str> {
    s.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| {
        w.len() >= 9
            && w.starts_with(['C', 'D', 'G', 'F', 'W'])
            && w.chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
            && w.chars().any(|c| c.is_ascii_digit())
    })
}

/// Whether a string or key anywhere in `v` holds a foreign id.
fn mentions_foreign(v: &Value, self_dm: &str) -> bool {
    let foreign = |s: &str| foreign_ids(s).any(|id| id != self_dm);
    match v {
        Value::String(s) => foreign(s),
        Value::Array(a) => a.iter().any(|v| mentions_foreign(v, self_dm)),
        Value::Object(m) => m
            .iter()
            .any(|(k, v)| foreign(k) || mentions_foreign(v, self_dm)),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DM: &str = "D0SELFDM01";

    const SELFS: [Mode; 2] = [Mode::SelfDm, Mode::SelfDm];

    fn ctx(earlier: &'static [Mode]) -> Ctx<'static> {
        Ctx {
            self_dm: DM,
            me: "U0ME123456",
            replies: None,
            earlier,
        }
    }

    fn prep(method: &str, params: Value) -> Result<Vec<(String, String)>, Refusal> {
        let step = Step {
            mode: Mode::SelfDm,
            method: method.into(),
            params,
        };
        prepare(&step, &ctx(&[]))
    }

    fn get<'a>(p: &'a [(String, String)], k: &str) -> &'a str {
        &p.iter().find(|(key, _)| key == k).unwrap().1
    }

    #[test]
    fn read_allowlist_refuses_writes_and_users_list() {
        assert!(check_method(Mode::Read, "conversations.history").is_ok());
        for m in [
            "chat.postMessage",
            "users.list",
            "auth.signout",
            "chat.command",
            "conversations.open",
        ] {
            assert!(check_method(Mode::Read, m).is_err(), "{m}");
        }
        for m in [
            "users.list",
            "chat.command",
            "chat.shareMessage",
            "users.profile.set",
            "files.getUploadURLExternal",
        ] {
            assert!(check_method(Mode::SelfDm, m).is_err(), "{m}");
        }
        assert!(check_method(Mode::SelfDm, "chat.postMessage").is_ok());
    }

    #[test]
    fn self_params_are_allowlisted_per_method() {
        for (m, p) in [
            (
                "reactions.add",
                json!({"channel": "self", "name": "eyes", "file": "F0ABC1234"}),
            ),
            (
                "reactions.remove",
                json!({"channel": "self", "name": "eyes", "file": "F0ABC1234"}),
            ),
            (
                "reactions.remove",
                json!({"channel": "self", "name": "eyes", "file_comment": "Fc0ABC1234"}),
            ),
            (
                "chat.postMessage",
                json!({"channel": "self", "text": "x", "attachments": []}),
            ),
            (
                "chat.postMessage",
                json!({"channel": "self", "text": "x", "link_names": true}),
            ),
            (
                "chat.postMessage",
                json!({"channel": "self", "text": "x", "parse": "full"}),
            ),
            ("pins.add", json!({"channel": "self", "file": "F0ABC1234"})),
        ] {
            let err = prep(m, p.clone()).unwrap_err();
            assert!(err.0.contains("not allowed"), "{m} {p}: {}", err.0);
        }
        assert!(
            prep(
                "reactions.add",
                json!({"channel": "self", "name": "eyes", "timestamp": "1.2"})
            )
            .is_ok()
        );
    }

    #[test]
    fn self_guard_requires_the_self_dm() {
        let refused = |m: &str, p: Value| assert!(prep(m, p.clone()).is_err(), "{m} {p}");
        refused(
            "chat.postMessage",
            json!({"channel": "C0OTHER123", "text": "hi"}),
        );
        refused("chat.postMessage", json!({"text": "hi"}));
        refused("saved.add", json!({"item_id": "G0OTHER123", "ts": "1.2"}));
        refused(
            "saved.add",
            json!({"item_id": "self", "item_type": "file", "ts": "1.2"}),
        );
        refused(
            "chat.postMessage",
            json!({"channel": "self", "text": "see <#C0OTHER123|x>"}),
        );
        refused(
            "chat.postMessage",
            json!({"channel": "self", "text": "file F0ABC12345 here"}),
        );
        refused(
            "chat.postMessage",
            json!({"channel": "self", "text": "user W0ABC12345"}),
        );
        refused(
            "chat.postMessage",
            json!({"channel": "self", "blocks": [{"type": "rich_text",
                "elements": [{"type": "channel", "channel_id": "C0OTHER123"}]}]}),
        );
        assert!(
            prep(
                "chat.postMessage",
                json!({"channel": "self", "text": "fine", "thread_ts": "1700000000.000100"})
            )
            .is_ok()
        );
    }

    #[test]
    fn self_guard_prefixes_posted_text_titles_and_file_names() {
        let p = prep(
            "chat.postMessage",
            json!({"channel": "self", "text": "hello"}),
        )
        .unwrap();
        assert_eq!(get(&p, "text"), "[rusty-slack test] hello");
        assert_eq!(get(&p, "channel"), DM);
        let p = prep(
            "chat.postMessage",
            json!({"channel": "self", "text": "[rusty-slack test] again"}),
        )
        .unwrap();
        assert_eq!(get(&p, "text"), "[rusty-slack test] again");
        let p = prep("files.upload", json!({"filename": "a.txt", "title": "A"})).unwrap();
        assert_eq!(get(&p, "filename"), "rusty-slack-test-a.txt");
        assert_eq!(get(&p, "title"), "[rusty-slack test] A");
        assert_eq!(get(&p, "initial_comment"), PREFIX);
        assert_eq!(get(&p, "channel"), DM);
    }

    #[test]
    fn self_guard_always_puts_a_prefix_block_first() {
        let section = |t: &str| {
            json!([{"type": "rich_text", "elements": [{"type": "rich_text_section",
                "elements": [{"type": "text", "text": t}]}]}])
        };
        for t in ["bold claim", "[rusty-slack test] already"] {
            let p = prep(
                "chat.postMessage",
                json!({"channel": "self", "blocks": section(t)}),
            )
            .unwrap();
            let blocks: Value = serde_json::from_str(get(&p, "blocks")).unwrap();
            assert_eq!(blocks.as_array().unwrap().len(), 2);
            assert_eq!(blocks[0]["elements"][0]["elements"][0]["text"], PREFIX);
        }
        assert!(
            prep(
                "chat.postMessage",
                json!({"channel": "self", "blocks": "not json"})
            )
            .is_err()
        );
    }

    #[test]
    fn a_json_escape_cannot_hide_a_foreign_id_in_blocks() {
        let blocks = |text: &str| {
            let raw = format!(r#"[{{"type": "section", "text": "{text}"}}]"#);
            prep(
                "chat.postMessage",
                json!({"channel": "self", "blocks": raw}),
            )
        };
        assert!(blocks("fine").is_ok());
        for text in [
            "C0OTHER123",
            r"\u0043OTHER1234",
            r"<#\u0043\u0030OTHER123>",
            r"\nC0OTHER123",
        ] {
            assert!(blocks(text).unwrap_err().0.contains("mentions"), "{text}");
        }
        let nested = json!([{"type": "x", "text": "line\nC0OTHER123"}]);
        let key = r#"[{"\u0043OTHER1234": 1}]"#;
        for b in [nested, json!(key)] {
            let p = json!({"channel": "self", "blocks": b});
            assert!(prep("chat.postMessage", p).is_err());
        }
    }

    #[test]
    fn reference_values_must_be_short_ascii_tokens() {
        assert!(ref_value_ok("1700000000.000100"));
        assert!(ref_value_ok("Q0ABC_12-x="));
        assert!(ref_value_ok(&"a".repeat(64)));
        assert!(!ref_value_ok(&"a".repeat(65)));
        assert!(!ref_value_ok(""));
        assert!(!ref_value_ok("two words"));
        assert!(!ref_value_ok("caf\u{e9}"));
        assert!(!ref_value_ok("<@U123>"));

        let step = Step {
            mode: Mode::SelfDm,
            method: "chat.delete".into(),
            params: json!({"channel": "self", "ts": "$0/x"}),
        };
        let long = [json!({"x": "1".repeat(65)})];
        let spaced = [json!({"x": "not a ts"})];
        let fine = [json!({"x": "1700000000.000100"})];
        for (replies, ok) in [(&long[..], false), (&spaced[..], false), (&fine[..], true)] {
            let c = Ctx {
                replies: Some(replies),
                ..ctx(&SELFS[..1])
            };
            assert_eq!(prepare(&step, &c).is_ok(), ok, "{replies:?}");
        }
        // A reference to this or a later step is refused, even before any reply exists.
        assert!(prepare(&step, &ctx(&[])).is_err());
        assert!(prepare(&step, &Ctx::placeholder(&SELFS[..1])).is_ok());
        // A self step never takes a value from a read reply.
        assert!(prepare(&step, &Ctx::placeholder(&[Mode::Read])).is_err());
        let read = Step {
            mode: Mode::Read,
            method: "conversations.replies".into(),
            params: json!({"channel": "self", "ts": "$0/x"}),
        };
        assert!(prepare(&read, &Ctx::placeholder(&[Mode::SelfDm])).is_ok());
    }

    fn step(mode: Mode, method: &str, params: Value) -> Step {
        Step {
            mode,
            method: method.into(),
            params,
        }
    }

    #[test]
    fn stars_list_is_a_read_with_its_own_parameters() {
        let check = |p: Value| prepare(&step(Mode::Read, "stars.list", p), &ctx(&[]));
        assert!(check(json!({"page": 1, "count": 100})).is_ok());
        assert!(check(json!({"user": "U0OTHER123"})).is_err());
        for m in ["stars.add", "stars.remove"] {
            assert!(check_method(Mode::Read, m).is_err());
            assert!(check_method(Mode::SelfDm, m).is_err());
        }
    }

    #[test]
    fn a_press_is_never_a_step() {
        for mode in [Mode::Read, Mode::SelfDm] {
            assert!(check_method(mode, crate::press::METHOD).is_err());
        }
        for v in [
            json!({"press": "blocks.actions", "params": {}}),
            json!({"call": "auth.test", "press": {}}),
        ] {
            assert!(Step::parse(&v).is_err(), "{v}");
        }
    }

    fn draft(destinations: Value) -> Value {
        json!({"destinations": destinations, "text": "later", "date_scheduled": 1900000000})
    }

    #[test]
    fn a_draft_goes_to_exactly_the_self_dm() {
        let other = "C0OTHER123";
        for d in [
            json!("self"),
            json!([]),
            json!({"channel_id": "self"}),
            json!([{"channel_id": other}]),
            json!([{"channel_id": "self"}, {"channel_id": other}]),
            json!([{"channel_id": "self"}, {"channel_id": "self"}]),
            json!([{"channel_id": "self", "thread_ts": "1700000000.000100"}]),
            json!([{"channel_id": "self", "user_ids": ["U0OTHER123"]}]),
            json!([{"user_ids": ["U0OTHER123"]}]),
            json!([{"channel_id": ["self", other]}]),
            json!([{"channel_id": "$0/channel"}]),
            json!("$0/draft/destinations"),
            // As JSON text, a repeated key among them.
            json!(r#"[{"channel_id": "C0OTHER123"}]"#),
            json!(r#"[{"channel_id": "C0OTHER123", "channel_id": "self"}]"#),
            json!(r#"[{"channel_id": "self"}] x"#),
        ] {
            for m in ["drafts.create", "drafts.update"] {
                let mut p = draft(d.clone());
                if m == "drafts.update" {
                    p["draft_id"] = json!("Dr0ABC12345");
                }
                let s = step(Mode::SelfDm, m, p);
                assert!(prepare(&s, &ctx(&SELFS[..1])).is_err(), "{m} {d}");
            }
        }
        for d in [
            json!([{"channel_id": "self"}]),
            json!([{"channel_id": DM}]),
            json!(r#"[{"channel_id": "self"}]"#),
        ] {
            let p = prep("drafts.create", draft(d)).unwrap();
            assert_eq!(get(&p, "destinations"), r#"[{"channel_id":"D0SELFDM01"}]"#);
            assert!(get(&p, "blocks").contains("[rusty-slack test] later"));
            assert_eq!(get(&p, "date_scheduled"), "1900000000");
            assert_eq!(p.len(), 5);
        }
    }

    #[test]
    fn a_draft_takes_only_what_a_scheduled_message_needs() {
        let base = || draft(json!([{"channel_id": "self"}]));
        for (k, v) in [
            ("blocks", json!([])),
            ("file_ids", json!(["F0ABC12345"])),
            ("channel", json!("self")),
            ("attachments", json!([])),
            ("is_from_composer", json!(false)),
            ("client_last_updated_ts", json!("now")),
            ("text", json!("see <#C0OTHER123>")),
            ("text", json!({"text": "x"})),
            ("text", json!("$0/draft/id")),
            ("date_scheduled", json!(0)),
            ("date_scheduled", json!("tomorrow")),
        ] {
            let mut p = base();
            p[k] = v.clone();
            let s = step(Mode::SelfDm, "drafts.create", p);
            assert!(prepare(&s, &ctx(&SELFS[..1])).is_err(), "{k} {v}");
        }
        for k in ["destinations", "text", "date_scheduled"] {
            let mut p = base();
            p.as_object_mut().unwrap().remove(k);
            assert!(prep("drafts.create", p).unwrap_err().0.contains(k));
        }
        assert!(prep("drafts.list", json!({"limit": 1})).is_err());
        assert!(prep("drafts.delete", json!({})).is_err());
        let delete = |ts: Value| {
            prep(
                "drafts.delete",
                json!({"draft_id": "Dr0ABC12345", "client_last_updated_ts": ts}),
            )
        };
        assert!(delete(json!("now")).is_ok());
        assert!(delete(json!("1700000000.0000000")).is_err());
        assert!(prep("drafts.send", json!({})).is_err());
        for m in ["drafts.create", "drafts.list", "drafts.delete"] {
            assert!(check_method(Mode::Read, m).is_err());
        }
    }

    #[test]
    fn only_a_live_prefixed_draft_to_the_self_dm_is_own() {
        let own = json!({"destinations": [{"channel_id": DM, "user_ids": ["U0ME123456"]}],
            "is_sent": false, "is_deleted": false, "blocks": [{"type": "rich_text", "elements": [
                {"type": "rich_text_section", "elements": [
                    {"type": "text", "text": "[rusty-slack test] x"}]}]}]});
        assert!(is_own_draft(&own, DM));
        for (at, v) in [
            ("/destinations/0/channel_id", json!("C0OTHER123")),
            ("/destinations", json!([])),
            (
                "/destinations",
                json!([{"channel_id": DM}, {"channel_id": "C0OTHER123"}]),
            ),
            (
                "/destinations/0",
                json!({"channel_id": DM, "thread_ts": "1700000000.000100"}),
            ),
            ("/is_sent", json!(true)),
            ("/is_deleted", json!(true)),
            ("/blocks/0/elements/0/elements/0/text", json!("my own note")),
            ("/blocks", json!([])),
        ] {
            let mut d = own.clone();
            *d.pointer_mut(at).unwrap() = v.clone();
            assert!(!is_own_draft(&d, DM), "{at} {v}");
        }
    }

    #[test]
    fn a_recording_runs_only_self_steps_without_drafts() {
        let post = step(Mode::SelfDm, "chat.postMessage", json!({}));
        assert!(check_recording_steps(std::slice::from_ref(&post)).is_ok());
        for s in [
            step(Mode::Read, "conversations.history", json!({})),
            step(Mode::SelfDm, "drafts.create", json!({})),
        ] {
            assert!(check_recording_steps(&[post.clone(), s]).is_err());
        }
    }
}
