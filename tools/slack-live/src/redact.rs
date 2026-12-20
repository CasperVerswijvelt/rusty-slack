//! Redacted copy of a reply: same structure, no content. Strings become `str(<len>)`, Slack ids
//! `id(<hash>)`, message timestamps `ts(#<rank>)` (ordering within the reply), large numbers
//! `num`. Kept as they are: field names, `ok` and other bools, nulls, small integers (counts),
//! enum-like values of a few keys (`type`, `subtype`, `error`, ...). In self-DM mode, `text`
//! that starts with the test prefix and timestamps stay plain.

use crate::policy::PREFIX;
use crate::shape::is_map;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

/// Keys whose short lower-case values are kept: they name kinds, not content.
const ENUM_KEYS: [&str; 9] = [
    "type",
    "subtype",
    "error",
    "warning",
    "needed",
    "provided",
    "presence",
    "item_type",
    "reason",
];
/// Integers kept as they are lie strictly within this bound (counts, limits, sizes).
const SMALL: i64 = 1_000_000;

#[derive(Clone)]
pub struct Redactor {
    salt: Vec<u8>,
    /// Self-DM mode: prefixed `text` and timestamps stay plain.
    pub self_dm: bool,
    /// Arrays longer than this keep their first `max_items` and end with `more(<n>)`.
    pub max_items: usize,
}

impl Redactor {
    /// `salt` makes the id hashes unguessable but stable across runs of one install.
    pub fn new(salt: &[u8]) -> Self {
        Self {
            salt: salt.to_vec(),
            self_dm: false,
            max_items: usize::MAX,
        }
    }

    pub fn self_dm(mut self, on: bool) -> Self {
        self.self_dm = on;
        self
    }

    pub fn max_items(mut self, n: usize) -> Self {
        self.max_items = n;
        self
    }

    pub fn redact(&self, v: &Value) -> Value {
        let mut ts = Vec::new();
        collect_ts(v, &mut ts);
        ts.sort_by_key(|s| ts_key(s));
        ts.dedup();
        let ranks: BTreeMap<&str, usize> = ts.iter().enumerate().map(|(i, s)| (*s, i)).collect();
        self.walk(v, None, &ranks)
    }

    /// Stable short token for an id: the same id gives the same token in every reply.
    pub fn hash(&self, s: &str) -> String {
        let mut h = Sha256::new();
        h.update(&self.salt);
        h.update(s.as_bytes());
        hex::encode(&h.finalize()[..4])
    }

    fn walk(&self, v: &Value, key: Option<&str>, ranks: &BTreeMap<&str, usize>) -> Value {
        match v {
            Value::Null | Value::Bool(_) => v.clone(),
            Value::Number(n) => match n.as_i64() {
                Some(i) if i.abs() < SMALL => v.clone(),
                _ => json!("num"),
            },
            Value::String(s) => self.string(s, key, ranks),
            Value::Array(a) => {
                let mut out: Vec<Value> = a
                    .iter()
                    .take(self.max_items)
                    .map(|x| self.walk(x, None, ranks))
                    .collect();
                if a.len() > self.max_items {
                    out.push(json!(format!("more({})", a.len() - self.max_items)));
                }
                Value::Array(out)
            }
            Value::Object(m) => {
                let map = is_map(key, m);
                let mut out = Map::new();
                for (k, x) in m {
                    if map {
                        out.insert(self.key_token(k), self.walk(x, None, ranks));
                    } else {
                        out.insert(k.clone(), self.walk(x, Some(k), ranks));
                    }
                }
                Value::Object(out)
            }
        }
    }

    fn string(&self, s: &str, key: Option<&str>, ranks: &BTreeMap<&str, usize>) -> Value {
        if let Some(k) = key {
            if ENUM_KEYS.contains(&k) && is_enum(s) {
                return json!(s);
            }
            if self.self_dm && k == "text" && s.starts_with(PREFIX) {
                return json!(s);
            }
        }
        if is_ts(s) {
            if self.self_dm {
                return json!(s);
            }
            return json!(format!("ts(#{})", ranks.get(s).copied().unwrap_or(0)));
        }
        if is_id(s) {
            return json!(format!("id({})", self.hash(s)));
        }
        json!(format!("str({})", s.chars().count()))
    }

    fn key_token(&self, k: &str) -> String {
        if is_id(k) {
            format!("id({})", self.hash(k))
        } else {
            format!("key({})", self.hash(k))
        }
    }
}

/// A Slack id: an upper-case letter then upper-case letters and digits (`U012AB3CD`).
pub fn is_id(s: &str) -> bool {
    (8..=15).contains(&s.len())
        && s.starts_with(|c: char| c.is_ascii_uppercase())
        && s.chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
}

/// A message timestamp: `1700000000.123456`.
pub fn is_ts(s: &str) -> bool {
    let Some((secs, micros)) = s.split_once('.') else {
        return false;
    };
    (9..=11).contains(&secs.len())
        && micros.len() == 6
        && secs
            .chars()
            .chain(micros.chars())
            .all(|c| c.is_ascii_digit())
}

fn ts_key(s: &str) -> (u64, u64) {
    let (a, b) = s.split_once('.').unwrap_or((s, "0"));
    (a.parse().unwrap_or(0), b.parse().unwrap_or(0))
}

fn is_enum(s: &str) -> bool {
    s.len() <= 40
        && s.starts_with(|c: char| c.is_ascii_lowercase())
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '.')
}

fn collect_ts<'a>(v: &'a Value, out: &mut Vec<&'a str>) {
    match v {
        Value::String(s) if is_ts(s) => out.push(s),
        Value::Array(a) => a.iter().for_each(|x| collect_ts(x, out)),
        Value::Object(m) => m.values().for_each(|x| collect_ts(x, out)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply() -> Value {
        serde_json::from_str(
            r#"{"ok": true, "has_more": false, "pin_count": 3,
                "messages": [
                    {"type": "message", "user": "U0SECRET1", "text": "Jane's secret plan",
                     "ts": "1700000002.000200", "reply_count": 2},
                    {"type": "message", "subtype": "channel_join", "user": "U0SECRET1",
                     "text": "[rusty-slack test] hello", "ts": "1700000001.000100",
                     "edited": {"user": "U0OTHER22", "ts": "1700000003.000000"}},
                    {"type": "message", "user": "U0OTHER22", "text": "x", "ts": "1700000000.000001",
                     "date_create": 1700000000, "score": 0.75}
                ],
                "response_metadata": {"next_cursor": "dXNlcjpVMDYxTkZUVDI="},
                "error": "missing_scope"}"#,
        )
        .unwrap()
    }

    #[test]
    fn reads_keep_structure_and_hide_every_value() {
        let r = Redactor::new(b"salt");
        let out = r.redact(&reply());
        let text = out.to_string();
        for leak in [
            "Jane", "secret", "SECRET", "U0", "hello", "1700000", "0.75", "dXNlcj",
        ] {
            assert!(!text.contains(leak), "{leak} in {text}");
        }
        assert_eq!(out["ok"], true);
        assert_eq!(out["has_more"], false);
        assert_eq!(out["pin_count"], 3);
        assert_eq!(out["error"], "missing_scope");
        let m = &out["messages"];
        assert_eq!(m[0]["type"], "message");
        assert_eq!(m[1]["subtype"], "channel_join");
        assert_eq!(m[0]["text"], "str(18)");
        assert_eq!(m[2]["date_create"], "num");
        assert_eq!(m[2]["score"], "num");
        assert_eq!(m[0]["reply_count"], 2);
        // Identity survives hashing; different ids differ.
        assert_eq!(m[0]["user"], m[1]["user"]);
        assert_ne!(m[0]["user"], m[2]["user"]);
        assert!(m[0]["user"].as_str().unwrap().starts_with("id("));
        // Ordering survives: ranks over every ts in the reply.
        assert_eq!(m[2]["ts"], "ts(#0)");
        assert_eq!(m[1]["ts"], "ts(#1)");
        assert_eq!(m[0]["ts"], "ts(#2)");
        assert_eq!(m[1]["edited"]["ts"], "ts(#3)");
    }

    #[test]
    fn self_dm_mode_shows_only_prefixed_text_and_plain_ts() {
        let r = Redactor::new(b"salt").self_dm(true);
        let out = r.redact(&reply());
        let m = &out["messages"];
        assert_eq!(m[1]["text"], "[rusty-slack test] hello");
        assert_eq!(m[0]["text"], "str(18)");
        assert_eq!(m[1]["ts"], "1700000001.000100");
        assert!(!out.to_string().contains("U0SECRET1"));
    }

    #[test]
    fn hashes_are_stable_per_salt() {
        let a = Redactor::new(b"one");
        let b = Redactor::new(b"two");
        assert_eq!(a.hash("U0SECRET1"), a.hash("U0SECRET1"));
        assert_ne!(a.hash("U0SECRET1"), b.hash("U0SECRET1"));
    }

    #[test]
    fn map_keys_and_long_arrays_are_hidden() {
        let v: Value = serde_json::from_str(
            r#"{"emoji": {"party_parrot": "https://e/1", "shipit": "https://e/2",
                          "blobwave": "alias:wave", "thumbsup_all": "https://e/3"},
                "channels_priority": {"C0ALPHA12": 0.5, "D0BETA123": 1},
                "members": ["U01", "U02", "U03", "U04"]}"#,
        )
        .unwrap();
        let out = Redactor::new(b"s").max_items(2).redact(&v);
        let text = out.to_string();
        for leak in ["party_parrot", "shipit", "blobwave", "C0ALPHA12", "alias"] {
            assert!(!text.contains(leak), "{leak} in {text}");
        }
        assert_eq!(out["emoji"].as_object().unwrap().len(), 4);
        assert_eq!(out["members"].as_array().unwrap().len(), 3);
        assert_eq!(out["members"][2], "more(2)");
    }

    #[test]
    fn self_dm_mode_hides_unprefixed_nested_text() {
        let v = json!({"messages": [{"text": "[rusty-slack test] ok", "ts": "1700000001.000100",
            "attachments": [{"text": "a quoted note", "fallback": "[rusty-slack test] x",
                "fields": [{"title": "t", "value": "secret value"}]}]}]});
        let out = Redactor::new(b"s").self_dm(true).redact(&v);
        let a = &out["messages"][0]["attachments"][0];
        assert_eq!(a["text"], "str(13)");
        assert_eq!(a["fallback"], "str(20)");
        assert_eq!(a["fields"][0]["value"], "str(12)");
        assert_eq!(out["messages"][0]["text"], "[rusty-slack test] ok");
    }

    /// A small emoji or prefs map has too few keys for the shape rule; its keys still hide.
    #[test]
    fn known_map_containers_always_hide_keys() {
        let v = json!({"emoji": {"shipit": "https://e/1"},
            "prefs": {"secret_pref_name": true, "other": 1}});
        let text = Redactor::new(b"s").redact(&v).to_string();
        for leak in ["shipit", "secret_pref_name", "other"] {
            assert!(!text.contains(leak), "{leak} in {text}");
        }
        let shape = crate::shape::shape(&v);
        assert!(
            !shape.contains("shipit") && !shape.contains("secret_pref"),
            "{shape}"
        );
    }

    #[test]
    fn enum_keys_keep_only_plain_tokens() {
        let v = json!({"type": "Jane Doe's channel", "error": "invalid_auth"});
        let out = Redactor::new(b"s").redact(&v);
        assert_eq!(out["type"], "str(18)");
        assert_eq!(out["error"], "invalid_auth");
    }
}
