//! The one set of readers every answer and event goes through. A field of the wrong type reads
//! as missing, and an entry that cannot be used is left out of its list alone. PHP's habits
//! are read: `[]` for an empty object, `{}` for an empty list, a list with holes as an object
//! with number keys, 0 and 1 for a bool, numbers as text, a ts as a number.

use serde_json::Value;

use crate::decode::{inside, lost};

/// A non-empty string at `key`.
pub(crate) fn str_at(v: &Value, key: &str) -> Option<String> {
    raw_str_at(v, key).filter(|s| !s.is_empty())
}

/// A string at `key`, kept when empty: there and blank is not the same as left out.
pub(crate) fn raw_str_at(v: &Value, key: &str) -> Option<String> {
    v.get(key)?.as_str().map(str::to_owned)
}

/// Text at `key` that may be sent as a number, such as a time in a field of an app. A
/// message's ts is read by [`ts_at`].
pub(crate) fn text_at(v: &Value, key: &str) -> Option<String> {
    match v.get(key)? {
        Value::Number(n) => Some(n.to_string()),
        _ => str_at(v, key),
    }
}

/// The time of something at `key`: a ts, or whole seconds.
pub(crate) fn time_at(v: &Value, key: &str) -> Option<String> {
    match v.get(key)? {
        n @ Value::Number(_) if !n.is_i64() => ts_of(n),
        _ => text_at(v, key),
    }
}

/// The ts of a message at `key`.
pub(crate) fn ts_at(v: &Value, key: &str) -> Option<String> {
    ts_of(v.get(key)?)
}

/// A ts, or the ts of a message sent in its place.
pub(crate) fn latest_at(v: &Value, key: &str) -> Option<String> {
    let v = v.get(key)?;
    ts_of(v).or_else(|| ts_at(v, "ts"))
}

/// A usable ts, `<seconds>` or `<seconds>.<up to 6 digits>`: the cache orders by it. As a
/// number it lost the zeros at its end.
fn ts_of(v: &Value) -> Option<String> {
    let ts = match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => {
            let n = n.to_string();
            let (secs, frac) = n.split_once('.').unwrap_or((&n, ""));
            format!("{secs}.{frac:0<6}")
        }
        _ => return None,
    };
    let (secs, frac) = ts.split_once('.').unwrap_or((&ts, ""));
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    let fits = (1..=12).contains(&secs.len()) && frac.len() <= 6;
    (fits && digits(secs) && digits(frac)).then_some(ts)
}

/// A whole number at `key`, sent as a number or as a numeric string.
pub(crate) fn int_at(v: &Value, key: &str) -> Option<i64> {
    int_of(v.get(key)?)
}

pub(crate) fn int_of(v: &Value) -> Option<i64> {
    let whole = |f: Option<f64>| f.filter(|f| f.fract() == 0.0).map(|f| f as i64);
    match v {
        // PHP writes a whole float as `3.0`.
        Value::Number(n) => n.as_i64().or_else(|| whole(n.as_f64())),
        Value::String(s) => (s.trim().parse().ok()).or_else(|| whole(s.trim().parse().ok())),
        _ => None,
    }
}

/// [`int_at`] as another number type, when it fits.
pub(crate) fn num_at<T: TryFrom<i64>>(v: &Value, key: &str) -> Option<T> {
    T::try_from(int_at(v, key)?).ok()
}

/// A count at `key`, 0 when missing or unreadable.
pub(crate) fn count_at(v: &Value, key: &str) -> u32 {
    num_at(v, key).unwrap_or(0)
}

/// A flag at `key`; `None` when Slack does not say.
pub(crate) fn flag_at(v: &Value, key: &str) -> Option<bool> {
    match v.get(key)? {
        Value::Bool(b) => Some(*b),
        Value::String(s) if s == "true" => Some(true),
        Value::String(s) if s == "false" => Some(false),
        v => match int_of(v)? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        },
    }
}

pub(crate) fn bool_at(v: &Value, key: &str) -> bool {
    flag_at(v, key) == Some(true)
}

/// The entries of a list; `None` for anything that is not one.
pub(crate) fn list_of(v: &Value) -> Option<Vec<&Value>> {
    match v {
        Value::Array(a) => Some(a.iter().collect()),
        Value::Object(m) => {
            let at = |k: &String| k.parse::<u32>().ok();
            let mut entries: Vec<_> =
                (m.iter().map(|(k, v)| at(k).map(|k| (k, v)))).collect::<Option<_>>()?;
            entries.sort_by_key(|(k, _)| *k);
            Some(entries.into_iter().map(|(_, v)| v).collect())
        }
        _ => None,
    }
}

/// The entries of the list at `key`, none when it is left out or null. Another type is noted.
pub(crate) fn list_at<'a>(v: &'a Value, key: &'static str) -> Vec<&'a Value> {
    let Some(sent) = v.get(key).filter(|l| !l.is_null()) else {
        return Vec::new();
    };
    needed(v, key, "a list", list_of(sent)).unwrap_or_default()
}

/// The entries of the list at `key` of an answer that takes the place of what is cached.
/// `None` fails the answer: it is of another type, or `read` can use none of its entries.
pub(crate) fn whole_list<T>(
    v: &Value,
    key: &'static str,
    read: impl Fn(&Value) -> Option<T>,
) -> Option<Vec<T>> {
    let Some(sent) = v.get(key).filter(|l| !l.is_null()) else {
        return Some(Vec::new());
    };
    let by_id = || Some(sent.as_object()?.values().collect());
    let list = needed(v, key, "a list", list_of(sent).or_else(by_id))?;
    let empty = list.is_empty();
    let read = items(list, key, read);
    (empty || !read.is_empty()).then_some(read)
}

/// [`whole_list`] that Slack always sends: `None` without it too.
pub(crate) fn need_list<T>(
    v: &Value,
    key: &'static str,
    read: impl Fn(&Value) -> Option<T>,
) -> Option<Vec<T>> {
    needed(v, key, "a list", v.get(key).filter(|l| !l.is_null()))?;
    whole_list(v, key, read)
}

/// The entries of the list at `key` that `read` can use. One it cannot is left out alone;
/// what it lacked is logged by the `need_` readers.
pub(crate) fn items_at<T>(
    v: &Value,
    key: &'static str,
    read: impl Fn(&Value) -> Option<T>,
) -> Vec<T> {
    items(list_at(v, key), key, read)
}

pub(crate) fn items<T>(
    list: Vec<&Value>,
    key: &'static str,
    read: impl Fn(&Value) -> Option<T>,
) -> Vec<T> {
    let read = |e: &&Value| {
        if !e.is_object() {
            lost("", "an object", Some(e));
            return None;
        }
        read(e)
    };
    inside(key, || list.iter().filter_map(read).collect())
}

/// The strings of the list at `key`; other entries are left out.
pub(crate) fn strs_at(v: &Value, key: &'static str) -> Vec<String> {
    let strs = list_at(v, key).into_iter().filter_map(Value::as_str);
    strs.map(str::to_owned).collect()
}

/// The text at `key` an entry cannot do without.
pub(crate) fn need_str(v: &Value, key: &'static str) -> Option<String> {
    needed(v, key, "text", str_at(v, key))
}

/// The ts at `key` an entry cannot do without.
pub(crate) fn need_ts(v: &Value, key: &'static str) -> Option<String> {
    needed(v, key, "a ts", ts_at(v, key))
}

/// The object at `key` an entry cannot do without.
pub(crate) fn need_obj<'a>(v: &'a Value, key: &'static str) -> Option<&'a Value> {
    let found = v.get(key).filter(|o| o.is_object());
    needed(v, key, "an object", found)
}

/// `found`, noted as lost when there is none.
pub(crate) fn needed<T>(
    v: &Value,
    key: &'static str,
    expected: &'static str,
    found: Option<T>,
) -> Option<T> {
    if found.is_none() {
        lost(key, expected, v.get(key));
    }
    found
}

/// `response_metadata.next_cursor`, `None` when empty.
pub(crate) fn next_cursor(v: &Value) -> Option<String> {
    v.get("response_metadata")
        .and_then(|m| str_at(m, "next_cursor"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_ts_sent_as_a_number_gets_its_zeros_back() {
        let v = json!({"a": 1700000400.0004, "b": 1700000400, "c": "1.0", "d": "x.1", "e": "1.1234567", "f": ""});
        assert_eq!(ts_at(&v, "a").as_deref(), Some("1700000400.000400"));
        assert_eq!(ts_at(&v, "b").as_deref(), Some("1700000400.000000"));
        assert_eq!(ts_at(&v, "c").as_deref(), Some("1.0"));
        for key in ["d", "e", "f", "g"] {
            assert_eq!(ts_at(&v, key), None, "{key}");
        }
    }

    #[test]
    fn a_list_with_holes_keeps_its_order() {
        let v = json!({"a": {"10": "c", "0": "a", "2": "b"}, "b": {}, "c": {"x": 1}});
        assert_eq!(strs_at(&v, "a"), ["a", "b", "c"]);
        assert_eq!(v.get("b").and_then(list_of), Some(Vec::new()));
        assert_eq!(v.get("c").and_then(list_of), None);
    }

    #[test]
    fn a_list_of_another_type_is_noted() {
        let v = json!({"a": "x", "b": null, "c": {}, "d": {"x": 1}});
        let before = crate::decode::losses();
        for key in ["a", "b", "c", "d", "e"] {
            assert!(list_at(&v, key).is_empty(), "{key}");
        }
        assert_eq!(crate::decode::losses() - before, 2);
    }

    #[test]
    fn a_whole_list_keyed_by_id_reads_as_its_values() {
        let v = json!({"m": {"A": {"id": "A"}, "B": {"id": "B"}}});
        let ids = whole_list(&v, "m", |e| need_str(e, "id"));
        assert_eq!(ids, Some(vec!["A".to_owned(), "B".to_owned()]));
    }

    #[test]
    fn an_entry_that_cannot_be_used_is_noted() {
        let v = json!({"m": [{"id": "A"}, {"id": 1}, null]});
        let before = crate::decode::losses();
        assert_eq!(items_at(&v, "m", |e| need_str(e, "id")), ["A"]);
        assert_eq!(crate::decode::losses() - before, 2);
    }
}
