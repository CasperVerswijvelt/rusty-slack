//! The shape of a JSON reply: key paths, value types, array lengths and true/false counts.
//! Never a string or number value, so a shape can be shared without leaking names or secrets.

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

/// One line per key path, sorted. Array items share the path `name[]`. A key that is not a plain
/// lower-case field name (an id or a name used as a map key) shows as `<key>`.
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
            for (k, item) in m {
                let sep = if path.is_empty() { "" } else { "." };
                walk(item, format!("{path}{sep}{}", key(k)), stats);
            }
        }
        _ => {}
    }
}

fn key(k: &str) -> &str {
    let plain = k.len() <= 40
        && k.starts_with(|c: char| c.is_ascii_lowercase() || c == '_')
        && k.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    if plain { k } else { "<key>" }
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

    #[test]
    fn error_code_keeps_plain_characters() {
        assert_eq!(error_code("invalid_auth"), "invalid_auth");
        assert_eq!(error_code("x <https://a.example/?t=1>"), "xhttpsaexamplet1");
    }
}
