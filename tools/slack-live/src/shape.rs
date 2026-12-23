//! The shape of a JSON reply (`--shape`): key paths, value types, array lengths and true/false
//! counts. Never a string or number value, so a shape can be shared without leaking names.

use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt::Write;

#[derive(Default)]
struct Stat {
    types: BTreeMap<&'static str, usize>,
    lens: Option<(usize, usize)>,
    trues: usize,
    falses: usize,
}

/// One line per key path, sorted. Array items share the path `name[]`. The keys of a map-like
/// object (ids, names, handles or hashes used as keys) all show as `<key>`.
pub fn shape(v: &Value) -> String {
    let mut stats = BTreeMap::new();
    walk(v, String::new(), &mut stats);
    let mut out = String::new();
    for (path, s) in stats {
        let path = if path.is_empty() { "." } else { &path };
        let types: Vec<String> = s.types.iter().map(|(t, n)| format!("{t} x{n}")).collect();
        let _ = write!(out, "{path}: {}", types.join(", "));
        if let Some((lo, hi)) = s.lens {
            let _ = write!(out, " (len {lo}..{hi})");
        }
        if s.trues + s.falses > 0 {
            let _ = write!(out, " (true {}, false {})", s.trues, s.falses);
        }
        out.push('\n');
    }
    out
}

fn walk(v: &Value, path: String, stats: &mut BTreeMap<String, Stat>) {
    let s = stats.entry(path.clone()).or_default();
    let kind = match v {
        Value::Null => "null",
        Value::Bool(b) => {
            if *b {
                s.trues += 1;
            } else {
                s.falses += 1;
            }
            "bool"
        }
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(a) => {
            let n = a.len();
            s.lens = Some(s.lens.map_or((n, n), |(lo, hi)| (lo.min(n), hi.max(n))));
            "array"
        }
        Value::Object(_) => "object",
    };
    *s.types.entry(kind).or_default() += 1;
    match v {
        Value::Array(a) => {
            for item in a {
                walk(item, format!("{path}[]"), stats);
            }
        }
        Value::Object(m) => {
            let parent = path
                .rsplit('.')
                .next()
                .filter(|k| !k.is_empty() && !k.ends_with("[]"));
            let map = is_map(parent, m);
            for (k, item) in m {
                let sep = if path.is_empty() { "" } else { "." };
                let k = if map { "<key>" } else { k.as_str() };
                walk(item, format!("{path}{sep}{k}"), stats);
            }
        }
        _ => {}
    }
}

/// Keys whose object value is always a map (emoji names, pref names, channel ids as keys), so
/// even a small one never shows its keys.
const MAP_CONTAINERS: [&str; 4] = ["emoji", "prefs", "channels_priority", "emoji_aliases"];

/// Field names Slack objects carry; an object holding two is a record, not a map.
const FIELDS: [&str; 12] = [
    "id", "type", "subtype", "text", "ts", "user", "channel", "name", "title", "url", "ok", "error",
];

/// Whether `m` reads as a map (data as keys) rather than a fixed field set. Errs towards a map:
/// a hidden field name costs a little insight, a printed key may be a name or a handle.
pub(crate) fn is_map(parent: Option<&str>, m: &serde_json::Map<String, Value>) -> bool {
    if parent.is_some_and(|k| MAP_CONTAINERS.contains(&k)) {
        return true;
    }
    // A field name is short, lower case, starts with a letter or `_`, holds no digit and is
    // not a hex hash.
    let odd_key = |k: &str| {
        k.len() > 40
            || !k.starts_with(|c: char| c.is_ascii_lowercase() || c == '_')
            || !k.chars().all(|c| c.is_ascii_lowercase() || c == '_')
            || (k.len() >= 16 && k.chars().all(|c| c.is_ascii_hexdigit()))
    };
    if m.keys().any(|k| odd_key(k) && !is_numbered_field(k)) {
        return true;
    }
    // A message, event or profile with only string values still names its fields. Two hits,
    // so one emoji or channel called `ok` or `name` does not turn a map into a record.
    if m.keys().filter(|k| FIELDS.contains(&k.as_str())).count() >= 2 {
        return false;
    }
    // Values of one shape: objects with the same fields from 2 keys on, other kinds from 4.
    let mut values = m.values();
    let Some(first) = values.next() else {
        return false;
    };
    let same = values.all(|v| same_shape(first, v));
    match first {
        Value::Object(_) => same && m.len() >= 2,
        _ => same && m.len() >= 4,
    }
}

/// Slack's own field names with a digit: a file's `mp4`, `aac` and `thumb_360_w`, a profile's
/// `image_72`. Without them a file or profile object would read as a map and hide every key.
fn is_numbered_field(k: &str) -> bool {
    if matches!(k, "mp4" | "mp4_low" | "aac") {
        return true;
    }
    let Some(rest) = k
        .strip_prefix("thumb_")
        .or_else(|| k.strip_prefix("image_"))
    else {
        return false;
    };
    let (size, suffix) = rest.split_once('_').unwrap_or((rest, ""));
    (2..=4).contains(&size.len())
        && size.chars().all(|c| c.is_ascii_digit())
        && matches!(suffix, "" | "w" | "h" | "gif")
}

fn same_shape(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Object(a), Value::Object(b)) => a.keys().eq(b.keys()),
        _ => std::mem::discriminant(a) == std::mem::discriminant(b),
    }
}

/// A Slack error code kept to its plain characters.
pub fn error_code(code: &str) -> String {
    code.chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .take(60)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shape_never_prints_values() {
        let v: Value = serde_json::from_str(
            r#"{"ok": true, "token": "xoxc-1234-secret", "cookie": "xoxd-secret%2Fvalue",
                "self": {"id": "U0SECRETID", "real_name": "Jane Secret", "deleted": false},
                "channels": [
                    {"id": "C0ALPHA", "name": "secret-project", "is_member": true, "members": ["U0X", "U0Y"]},
                    {"id": "C0BETA", "name": "other-secret", "latest": 1700000000.5}
                ],
                "channels_priority": {"C0ALPHA": 0.5, "Jane Secret": 1},
                "ims": []}"#,
        )
        .unwrap();
        let out = shape(&v);
        println!("{out}");
        for secret in [
            "xoxc",
            "xoxd",
            "secret",
            "Secret",
            "U0",
            "C0",
            "ALPHA",
            "1700000000",
            "0.5",
        ] {
            assert!(!out.contains(secret), "{secret} in:\n{out}");
        }
        assert!(out.contains("channels: array x1 (len 2..2)"), "{out}");
        assert!(
            out.contains("channels[].is_member: bool x1 (true 1, false 0)"),
            "{out}"
        );
        assert!(out.contains("channels[].members[]: string x2"), "{out}");
        assert!(out.contains("channels_priority.<key>: number x2"), "{out}");
        assert!(out.contains("ims: array x1 (len 0..0)"), "{out}");
    }

    /// Map keys that look like field names (channel names, handles, emoji names, hashes) never
    /// print; real field names still do.
    #[test]
    fn shape_hides_map_keys_that_look_like_fields() {
        let hex = "0123456789abcdef0123456789abcdef01234567";
        let v: Value = serde_json::from_str(&format!(
            r#"{{"ok": true,
                "channels": [{{"id": "C1", "name": "n", "is_member": true, "is_archived": false}}],
                "channels_priority": {{"project_apollo": 0.5, "general": 1, "random": 2, "launch": 3}},
                "handles": {{"jdoe": {{"id": "U1"}}, "asmith": {{"id": "U2"}}}},
                "emoji": {{"party_parrot": "https://e/1", "shipit": "https://e/2",
                          "thumbsup_all": "https://e/3", "blobwave": "alias:wave"}},
                "hashes": {{"{hex}": true}},
                "digests": {{"deadbeefcafebabefacade": 1, "id": 2}},
                "team": {{"id": "T1", "name": "n", "domain": "d", "is_verified": false}}}}"#
        ))
        .unwrap();
        let out = shape(&v);
        println!("{out}");
        for leak in [
            "project_apollo",
            "general",
            "random",
            "launch",
            "jdoe",
            "asmith",
            "party_parrot",
            "shipit",
            "thumbsup_all",
            "blobwave",
            hex,
            "deadbeef",
        ] {
            assert!(!out.contains(leak), "{leak} in:\n{out}");
        }
        for field in [
            "channels[].is_member",
            "channels[].is_archived",
            "channels_priority.<key>",
            "emoji.<key>",
            "hashes.<key>",
            "digests.<key>",
            "team.domain",
            "team.is_verified",
        ] {
            assert!(out.contains(field), "{field} missing in:\n{out}");
        }
    }

    /// Slack's file and profile fields with digits are field names, so a file object shows them.
    #[test]
    fn file_objects_keep_their_field_names() {
        let file = serde_json::json!({"id": "F1", "mimetype": "video/mp4", "mp4": "u", "mp4_low": "u",
            "aac": "u", "thumb_64": "u", "thumb_360_w": 1, "thumb_360_gif": "u", "image_72": "u"});
        let out = shape(&serde_json::json!({"files": [file]}));
        for field in [
            "mp4",
            "mp4_low",
            "aac",
            "thumb_64",
            "thumb_360_w",
            "thumb_360_gif",
            "image_72",
        ] {
            assert!(
                out.contains(&format!("files[].{field}:")),
                "{field} in:\n{out}"
            );
        }
        // Any other key with a digit still makes the object a map.
        let map = shape(&serde_json::json!({"x": {"mp4": "u", "jane_2": "u", "thumb_jane": "u"}}));
        assert!(!map.contains("jane") && map.contains("x.<key>"), "{map}");
    }

    #[test]
    fn error_code_keeps_plain_characters() {
        assert_eq!(error_code("invalid_auth"), "invalid_auth");
        assert_eq!(error_code("x <https://a.example/?t=1>"), "xhttpsaexamplet1");
    }
}
