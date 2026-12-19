//! Lenient readers over `serde_json::Value` for undocumented web-only shapes: a field
//! of the wrong type reads as missing.

use serde::Deserialize;
use serde_json::Value;

use super::Message;

/// A non-empty string at `key`.
pub(crate) fn str_at(v: &Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

/// A ts or time at `key`, sent as a non-empty string or as a number; kept as text.
pub(crate) fn ts_at(v: &Value, key: &str) -> Option<String> {
    match v.get(key)? {
        Value::Number(n) => Some(n.to_string()),
        _ => str_at(v, key),
    }
}

/// A whole number at `key`, sent as a number or as a numeric string.
pub(crate) fn int_at(v: &Value, key: &str) -> Option<i64> {
    match v.get(key)? {
        Value::Number(n) => n.as_i64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

/// A count at `key`, 0 when missing or unreadable.
pub(crate) fn count_at(v: &Value, key: &str) -> u32 {
    int_at(v, key)
        .and_then(|n| u32::try_from(n).ok())
        .unwrap_or(0)
}

pub(crate) fn bool_at(v: &Value, key: &str) -> bool {
    v.get(key).and_then(Value::as_bool) == Some(true)
}

/// The strings of the array at `key`; other entries are skipped.
pub(crate) fn strs_at(v: &Value, key: &str) -> Vec<String> {
    v.get(key)
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// The messages of the array at `key`; entries that do not read as a message are skipped.
pub(crate) fn messages_at(v: &Value, key: &str) -> Vec<Message> {
    v.get(key)
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|m| Message::deserialize(m).ok())
                .collect()
        })
        .unwrap_or_default()
}

/// `response_metadata.next_cursor`, `None` when empty.
pub(crate) fn next_cursor(v: &Value) -> Option<String> {
    v.get("response_metadata")
        .and_then(|m| str_at(m, "next_cursor"))
}
