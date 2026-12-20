//! What the tool may call. `call` runs read methods only; `self` runs writes (and a few reads)
//! confined to the signed-in user's self-DM, with every posted text prefixed.

use serde_json::{Value, json};

/// Starts every text the tool posts, and marks the self-DM text a reply may show.
pub const PREFIX: &str = "[rusty-slack test]";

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

/// Methods for `self`. `files.upload` is the tool's own upload flow
/// (`files.getUploadURLExternal`, the POST, `files.completeUploadExternal`).
pub const SELF_METHODS: &[&str] = &[
    "chat.delete",
    "chat.deleteAttachment",
    "chat.deleteScheduledMessage",
    "chat.getPermalink",
    "chat.meMessage",
    "chat.postMessage",
    "chat.scheduleMessage",
    "chat.scheduledMessages.list",
    "chat.update",
    "conversations.history",
    "conversations.info",
    "conversations.mark",
    "conversations.replies",
    "files.upload",
    "pins.add",
    "pins.list",
    "pins.remove",
    "reactions.add",
    "reactions.get",
    "reactions.remove",
    "saved.add",
    "saved.delete",
    "saved.update",
    "subscriptions.thread.mark",
];

/// Parameters that name a conversation. In `self` mode each must be the self-DM.
pub const CHANNEL_KEYS: [&str; 3] = ["channel", "channel_id", "item_id"];
/// Parameters that name a user; `"me"` stands for the signed-in user.
pub const USER_KEYS: [&str; 2] = ["user", "users"];
/// Parameters whose text is posted and so gets the prefix.
const TEXT_KEYS: [&str; 2] = ["text", "initial_comment"];
/// The only parameters a `self` step may fill from an earlier reply: ids and timestamps, never
/// text, so no read content can be copied into the self-DM and read back unredacted.
pub const SELF_REF_KEYS: [&str; 8] = [
    "ts",
    "thread_ts",
    "timestamp",
    "scheduled_message_id",
    "latest",
    "oldest",
    "file",
    "cursor",
];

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

pub fn check_method(mode: Mode, method: &str) -> Result<(), Refusal> {
    let list = match mode {
        Mode::Read => READS,
        Mode::SelfDm => SELF_METHODS,
    };
    if list.contains(&method) {
        Ok(())
    } else {
        let hint = match mode {
            Mode::Read if SELF_METHODS.contains(&method) => ": writes go through `self`",
            _ => "",
        };
        Err(Refusal::new(format!(
            "method {method} is not on the {} allowlist{hint}",
            match mode {
                Mode::Read => "read",
                Mode::SelfDm => "self-DM",
            }
        )))
    }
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
/// at least one must be given, and no parameter may mention another conversation id.
pub fn guard_self(pairs: &mut [(String, String)], self_dm: &str) -> Result<(), Refusal> {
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
    }
    if !named {
        return Err(Refusal::new(
            "self requests must name the self-DM: add \"channel\": \"self\"",
        ));
    }
    for (k, v) in pairs.iter() {
        if conversation_ids(v).any(|id| id != self_dm) {
            return Err(Refusal::new(format!(
                "{k} mentions a conversation other than the self-DM"
            )));
        }
    }
    for (k, v) in pairs.iter_mut() {
        if TEXT_KEYS.contains(&k.as_str()) {
            *v = prefixed(v);
        } else if k == "blocks" {
            *v = prefixed_blocks(v)?;
        }
    }
    Ok(())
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

/// Blocks whose first text starts with the prefix; otherwise a prefix line goes first.
fn prefixed_blocks(raw: &str) -> Result<String, Refusal> {
    let Ok(Value::Array(mut blocks)) = serde_json::from_str::<Value>(raw) else {
        return Err(Refusal::new("blocks must be a JSON array"));
    };
    let first = blocks.iter().find_map(first_text);
    if !first.is_some_and(|t| t.starts_with(PREFIX)) {
        blocks.insert(
            0,
            json!({"type": "rich_text", "elements": [{"type": "rich_text_section",
                "elements": [{"type": "text", "text": PREFIX}]}]}),
        );
    }
    Ok(Value::Array(blocks).to_string())
}

/// The first `text` string in document order.
fn first_text(v: &Value) -> Option<&str> {
    match v {
        Value::Object(m) => {
            if let Some(Value::String(t)) = m.get("text") {
                return Some(t);
            }
            m.values().find_map(first_text)
        }
        Value::Array(a) => a.iter().find_map(first_text),
        _ => None,
    }
}

/// Conversation-like ids (`C…`, `D…`, `G…`) anywhere in `s`, including inside mentions
/// (`<#C123…>`) and JSON.
fn conversation_ids(s: &str) -> impl Iterator<Item = &str> {
    s.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| {
        w.len() >= 9
            && w.starts_with(['C', 'D', 'G'])
            && w.chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
            && w.chars().any(|c| c.is_ascii_digit())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const DM: &str = "D0SELFDM01";

    fn pairs(v: Value) -> Vec<(String, String)> {
        to_pairs(&v).unwrap()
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
        ] {
            assert!(check_method(Mode::SelfDm, m).is_err(), "{m}");
        }
        assert!(check_method(Mode::SelfDm, "chat.postMessage").is_ok());
    }

    #[test]
    fn self_guard_requires_the_self_dm() {
        let mut p = pairs(json!({"channel": "C0OTHER123", "text": "hi"}));
        assert!(guard_self(&mut p, DM).is_err());
        let mut p = pairs(json!({"text": "hi"}));
        assert!(guard_self(&mut p, DM).is_err());
        let mut p = pairs(json!({"channel": DM, "item_id": "G0OTHER123", "ts": "1.2"}));
        assert!(guard_self(&mut p, DM).is_err());
        let mut p = pairs(json!({"channel": DM, "text": "see <#C0OTHER123|x>"}));
        assert!(guard_self(&mut p, DM).is_err());
        let mut p = pairs(json!({"channel": DM, "blocks": [{"type": "rich_text",
            "elements": [{"type": "channel", "channel_id": "C0OTHER123"}]}]}));
        assert!(guard_self(&mut p, DM).is_err());
        let mut p = pairs(json!({"channel": DM, "text": "fine", "thread_ts": "1700000000.000100"}));
        assert!(guard_self(&mut p, DM).is_ok());
    }

    #[test]
    fn self_guard_prefixes_posted_text_once() {
        let mut p = pairs(json!({"channel": DM, "text": "hello", "initial_comment": ""}));
        guard_self(&mut p, DM).unwrap();
        assert_eq!(get(&p, "text"), "[rusty-slack test] hello");
        assert_eq!(get(&p, "initial_comment"), PREFIX);
        let mut p = pairs(json!({"channel": DM, "text": "[rusty-slack test] again"}));
        guard_self(&mut p, DM).unwrap();
        assert_eq!(get(&p, "text"), "[rusty-slack test] again");
    }

    #[test]
    fn self_guard_prefixes_blocks() {
        let section = |t: &str| {
            json!([{"type": "rich_text", "elements": [{"type": "rich_text_section",
                "elements": [{"type": "text", "text": t}]}]}])
        };
        let mut p = pairs(json!({"channel": DM, "blocks": section("bold claim")}));
        guard_self(&mut p, DM).unwrap();
        let blocks: Value = serde_json::from_str(get(&p, "blocks")).unwrap();
        assert_eq!(blocks.as_array().unwrap().len(), 2);
        assert_eq!(first_text(&blocks), Some(PREFIX));

        let mut p = pairs(json!({"channel": DM, "blocks": section("[rusty-slack test] ok")}));
        guard_self(&mut p, DM).unwrap();
        let blocks: Value = serde_json::from_str(get(&p, "blocks")).unwrap();
        assert_eq!(blocks.as_array().unwrap().len(), 1);

        let mut p = pairs(json!({"channel": DM, "blocks": "not json"}));
        assert!(guard_self(&mut p, DM).is_err());
    }
}
