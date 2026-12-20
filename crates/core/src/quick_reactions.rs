//! The three quick reaction chips (D19): the first of Slack's frequently used emoji, read from
//! the `frecency` pref, else `emoji_use`, padded with Slack's defaults. Read only.

use serde_json::{Map, Value};

/// How many chips the hover toolbar shows.
pub(crate) const COUNT: usize = 3;
/// Slack's list for someone with no history.
pub(crate) const DEFAULTS: [&str; COUNT] = ["slightly_smiling_face", "heart", "+1"];
/// The prefs to ask for.
pub(crate) const PREFS: [&str; 2] = ["frecency", "emoji_use"];

/// A pref value is JSON text; accept the parsed value too.
fn json(v: &Value) -> Option<Value> {
    match v {
        Value::String(s) => serde_json::from_str(s).ok(),
        other => Some(other.clone()),
    }
}

fn valid(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "_+-'".contains(c))
}

/// `frecency`: entries `{id: "E<name>", count, visits[]}`, in a list or under `emoji`.
fn frecency(v: &Value) -> Vec<(String, u64)> {
    let list = match v {
        Value::Array(a) => a,
        Value::Object(o) => match o.get("emoji") {
            Some(Value::Array(a)) => a,
            _ => return Vec::new(),
        },
        _ => return Vec::new(),
    };
    list.iter()
        .filter_map(|e| {
            let name = e.get("id")?.as_str()?.strip_prefix('E')?;
            let count = e.get("count").and_then(Value::as_u64).or_else(|| {
                e.get("visits")
                    .and_then(Value::as_array)
                    .map(|v| v.len() as u64)
            });
            valid(name).then(|| (name.to_string(), count.unwrap_or(0)))
        })
        .collect()
}

/// `emoji_use`: `{name: count}`.
fn emoji_use(v: &Value) -> Vec<(String, u64)> {
    let Value::Object(o) = v else {
        return Vec::new();
    };
    o.iter()
        .filter(|(n, _)| valid(n))
        .map(|(n, c)| (n.clone(), c.as_u64().unwrap_or(0)))
        .collect()
}

/// The three names: most used first, ties in the order Slack listed them.
pub(crate) fn from_prefs(prefs: &Map<String, Value>) -> Vec<String> {
    let mut used = prefs
        .get("frecency")
        .and_then(json)
        .map(|v| frecency(&v))
        .filter(|l| !l.is_empty())
        .or_else(|| prefs.get("emoji_use").and_then(json).map(|v| emoji_use(&v)))
        .unwrap_or_default();
    used.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    let mut out: Vec<String> = Vec::new();
    let known = used
        .into_iter()
        .map(|(n, _)| n)
        .chain(DEFAULTS.iter().map(|d| d.to_string()));
    for name in known {
        if out.len() < COUNT && !out.contains(&name) {
            out.push(name);
        }
    }
    out
}
