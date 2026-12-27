//! Every field of every fixture made missing, null, oddly typed or unknown, one at a time. The
//! answer still has to read, and may differ only by what was touched.

mod table;
mod tree;

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Map, Value, json};

use table::Reader;
use tree::Node;

/// Keys whose value says how to read, or where to put, the object that holds it.
const KINDS: [&str; 6] = ["type", "subtype", "mode", "style", "is_mpim", "is_im"];

/// Fields that do not identify an item, yet may take the list entry they are in with them: the
/// end of the path, why.
const ACCEPTED: &[(&str, &str)] = &[
    // What a part of a message or dialog is there to show or do. It is drawn as unknown.
    (
        "text.text",
        "a text object, and the header, control or option it labels",
    ),
    ("actions.text", "the label of an old control"),
    ("options.text", "the label of an old option"),
    ("selected_options.text", "the label of an old option"),
    (
        "elements.text",
        "the text of a word, or the label of a control",
    ),
    ("elements.options", "the options of a menu"),
    ("fields.text", "one field of a section"),
    (
        "actions.data_source",
        "where the options of an old menu come from",
    ),
    ("image_url", "an image"),
    ("elements.url", "a link"),
    ("elements.name", "an emoji"),
    // One text that holds a list, or is copied into each control.
    ("prefs.muted_channels", "ids between commas"),
    ("prefs.all_notifications_prefs", "JSON as text"),
    ("blocks.block_id", "goes back to the app with each control"),
    (
        "attachments.callback_id",
        "goes back to the app with each control",
    ),
    ("element.action_id", "an input's answer is stored by it"),
    ("bookmarks.rank", "sorts the bookmarks"),
    (
        "user.name",
        "a changed user without a handle updates the profile only",
    ),
];

#[derive(Clone, Debug, PartialEq)]
enum Step {
    Key(String),
    At(usize),
}

struct Case {
    name: String,
    reader: Reader,
    needs: Vec<String>,
    /// The lists that take the place of what is cached.
    replaces: &'static [&'static str],
    json: Value,
}

struct Change {
    what: &'static str,
    path: Vec<Step>,
    json: Value,
    /// A form PHP gives the same value in: it has to read the same.
    same: bool,
}

fn fixtures() -> Vec<Case> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let load = |name: &str| -> Value {
        let text = std::fs::read_to_string(dir.join(format!("{name}.json"))).unwrap();
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("{name}: {e}"))
    };
    let mut cases = Vec::new();
    let mut add = |name: String, (reader, needs): table::Row, json: Value| {
        let needs = needs.iter().map(|n| (*n).to_owned()).collect();
        cases.push(Case {
            replaces: table::replaces(&name),
            name,
            reader,
            needs,
            json,
        });
    };
    for file in std::fs::read_dir(&dir).unwrap() {
        let path = file.unwrap().path();
        let name = path.file_stem().unwrap().to_str().unwrap();
        if matches!(name, "methods" | "events") {
            continue;
        }
        let row = table::fixture(name).unwrap_or_else(|| panic!("no row for fixture {name}"));
        add(name.to_owned(), row, load(name));
    }
    let Value::Object(methods) = load("methods") else {
        panic!("an object")
    };
    for (name, json) in methods {
        let row = table::method(&name).unwrap_or_else(|| panic!("no row for method {name}"));
        add(name, row, json);
    }
    let Value::Object(events) = load("events") else {
        panic!("an object")
    };
    cases.extend(events.into_iter().map(|(name, mut entry)| Case {
        name: format!("event {name}"),
        replaces: &[],
        reader: table::EVENT,
        needs: serde_json::from_value(entry["needs"].take()).unwrap(),
        json: entry["event"].take(),
    }));
    cases
}

fn at<'a>(json: &'a mut Value, path: &[Step]) -> &'a mut Value {
    path.iter().fold(json, |v, step| match step {
        Step::Key(k) => &mut v[k.as_str()],
        Step::At(i) => &mut v[*i],
    })
}

/// The scalars in `v`, an empty list or object counted as one.
fn leaves(v: &Value) -> usize {
    match v {
        Value::Array(a) => a.iter().map(leaves).sum::<usize>().max(1),
        Value::Object(m) => m.values().map(leaves).sum::<usize>().max(1),
        _ => 1,
    }
}

fn is_ts(s: &str) -> bool {
    s.split_once('.').is_some_and(|(secs, frac)| {
        frac.len() == 6
            && secs.len() == 10
            && (secs.bytes().chain(frac.bytes())).all(|b| b.is_ascii_digit())
    })
}

/// What a list turns into when it is one no more, or holds nothing that can be used.
const UNREADABLE: [&str; 5] = [
    "object to text",
    "to other text",
    "to false",
    "to an unknown object",
    "to unusable entries",
];

/// What `v` at `path` can turn into: how it is called, the value, whether it means the same.
fn odd_forms(v: &Value, key: Option<&str>) -> Vec<(&'static str, Value, bool)> {
    let mut forms = vec![("null", Value::Null, false)];
    match v {
        Value::Number(n) => {
            // Text is never sent as a number, and a ts gets its zeros only as one.
            let text = matches!(key, Some("text" | "title" | "ts" | "feed_ts"));
            forms.push(("number as text", n.to_string().into(), !text));
            forms.push(("number to object", json!({"a": 1}), false));
        }
        Value::String(s) => {
            match s.parse::<f64>() {
                Ok(n) if is_ts(s) => forms.push(("ts as a number", n.into(), n > 0.0)),
                _ => forms.push(("text to number", 7.into(), false)),
            }
            forms.push(("text to list", json!([]), false));
        }
        Value::Bool(b) => forms.push(("bool as 0 or 1", u8::from(*b).into(), true)),
        Value::Object(m) => {
            forms.push(("object to list", json!([]), m.is_empty()));
            forms.push(("object to text", "".into(), false));
            forms.push(("to other text", "odd".into(), false));
            forms.push(("to false", false.into(), false));
            forms.push(("to an unknown object", json!({"odd": 1}), false));
        }
        Value::Array(a) => {
            forms.push(("list to object", json!({}), a.is_empty()));
            let numbered = a
                .iter()
                .enumerate()
                .map(|(i, v)| (i.to_string(), v.clone()));
            let numbered = Value::Object(numbered.collect::<Map<_, _>>());
            forms.push(("list with number keys", numbered, true));
            forms.push(("to other text", "odd".into(), false));
            forms.push(("to false", false.into(), false));
            forms.push(("to an unknown object", json!({"odd": 1}), false));
            forms.push(("to unusable entries", json!([null, 7]), false));
        }
        Value::Null => forms.push(("null to number", 7.into(), false)),
    }
    if key.is_some_and(|k| KINDS.contains(&k)) && v.is_string() {
        forms.push(("unknown kind", "something_new".into(), false));
    }
    forms
}

/// Hands every change of `json` to `check`, one at a time.
fn each_change(json: &Value, check: &mut impl FnMut(&Change)) {
    fn walk(v: &Value, path: &mut Vec<Step>, out: &mut Vec<Vec<Step>>) {
        if !path.is_empty() {
            out.push(path.clone());
        }
        let mut into = |step, v| {
            path.push(step);
            walk(v, path, out);
            path.pop();
        };
        match v {
            Value::Object(m) => m.iter().for_each(|(k, v)| into(Step::Key(k.clone()), v)),
            Value::Array(a) => a.iter().enumerate().for_each(|(i, v)| into(Step::At(i), v)),
            _ => {}
        }
    }
    let mut paths = Vec::new();
    walk(json, &mut Vec::new(), &mut paths);
    for path in paths {
        let mut emit = |what, same, change: &dyn Fn(&mut Value)| {
            let mut json = json.clone();
            change(&mut json);
            check(&Change {
                what,
                path: path.clone(),
                json,
                same,
            });
        };
        let (last, parent) = path.split_last().expect("not the root");
        emit("gone", false, &|json| match (at(json, parent), last) {
            (Value::Object(m), Step::Key(k)) => drop(m.remove(k)),
            (Value::Array(a), Step::At(i)) => drop(a.remove(*i)),
            _ => unreachable!("the parent holds the step"),
        });
        let value = at(&mut json.clone(), &path).clone();
        let key = match last {
            Step::Key(k) => Some(k.as_str()),
            Step::At(_) => None,
        };
        for (what, odd, same) in odd_forms(&value, key) {
            emit(what, same, &|json| *at(json, &path) = odd.clone());
        }
        if value.is_array() {
            for (what, odd) in [
                ("null entry", json!(null)),
                ("number entry", json!(7)),
                ("empty entry", json!({})),
            ] {
                emit(what, false, &|json| {
                    at(json, &path)
                        .as_array_mut()
                        .unwrap()
                        .insert(0, odd.clone())
                });
            }
        }
    }
}

impl Case {
    /// The path without list positions.
    fn dotted(path: &[Step]) -> String {
        let keys = path.iter().filter_map(|s| match s {
            Step::Key(k) => Some(k.as_str()),
            Step::At(_) => None,
        });
        keys.collect::<Vec<_>>().join(".")
    }

    /// Why `change` lost more than it touched, if it did.
    fn judge(&self, (text, base): (&str, &Node), change: &Change) -> Result<(), String> {
        let got = (self.reader)(&change.json);
        if got.as_deref() == Some(text) {
            return Ok(());
        }
        let got = got.map(|got| Node::parse(&got));
        let path = &change.path;
        let dotted = Self::dotted(path);
        let ends = |end: &str| dotted == end || dotted.ends_with(&format!(".{end}"));
        let is_key = matches!(path.last(), Some(Step::Key(_)));
        let mut accepted = ACCEPTED.iter().map(|(end, _)| *end);
        let needed = is_key && (self.needs.iter().any(|n| ends(n)) || accepted.any(ends));
        let kind = is_key && KINDS.iter().any(|k| ends(k));
        if let [Step::Key(key), rest @ ..] = &path[..]
            && self.replaces.contains(&key.as_str())
        {
            let left_out = needed && matches!(change.what, "gone" | "null");
            if rest.is_empty() && (left_out || UNREADABLE.contains(&change.what)) {
                return match got {
                    None => Ok(()),
                    Some(_) => Err("unreadable, but passes for an empty list".into()),
                };
            }
            // Its only entry was lost, or is the odd one: nothing in it is readable.
            let entries = match &change.json[key] {
                Value::Array(a) => a.len(),
                Value::Object(m) => m.len(),
                _ => 0,
            };
            let in_entry = !rest.is_empty() || change.what.ends_with(" entry");
            if got.is_none() && entries == 1 && in_entry {
                return Ok(());
            }
        }
        let loss = match &got {
            Some(got) => base.loss(got, !change.same),
            None => base.weight(),
        };
        if change.same {
            return match loss {
                0 => Ok(()),
                n => Err(format!("means the same but {n} fields differ")),
            };
        }
        // What the touched value belongs to: itself, the object it says the kind of, or the
        // entry (or answer) it identifies.
        let touched = if needed {
            let entry = path.iter().rposition(|s| matches!(s, Step::At(_)));
            &path[..entry.map_or(0, |i| i + 1)]
        } else if kind {
            &path[..path.len() - 1]
        } else {
            &path[..]
        };
        if got.is_none() && !touched.is_empty() {
            return Err("the whole answer is lost".into());
        }
        let whole = at(&mut self.json.clone(), touched).clone();
        // Some fill more than one field: a flag next to a text, a default, the JSON it came from.
        let fields = if whole.is_object() || whole.is_array() {
            4
        } else {
            2
        };
        let bound = leaves(&whole) * fields;
        if loss > bound {
            return Err(format!("{loss} fields differ, {bound} were touched"));
        }
        Ok(())
    }
}

#[test]
fn one_odd_field_never_drops_more_than_itself() {
    let (cases, next, changes) = (fixtures(), AtomicUsize::new(0), AtomicUsize::new(0));
    let work = || {
        let mut failures = Vec::new();
        while let Some(case) = cases.get(next.fetch_add(1, Ordering::Relaxed)) {
            let text = (case.reader)(&case.json).unwrap_or_else(|| panic!("{} reads", case.name));
            let base = Node::parse(&text);
            each_change(&case.json, &mut |change| {
                changes.fetch_add(1, Ordering::Relaxed);
                if let Err(why) = case.judge((&text, &base), change) {
                    let path = Case::dotted(&change.path);
                    failures.push(format!("{}: {path}: {}: {why}", case.name, change.what));
                }
            });
        }
        failures
    };
    let threads = std::thread::available_parallelism().map_or(4, usize::from);
    let mut failures: Vec<String> = std::thread::scope(|s| {
        let workers: Vec<_> = (0..threads).map(|_| s.spawn(work)).collect();
        let done = workers.into_iter().flat_map(|w| w.join().unwrap());
        done.collect()
    });
    failures.sort();
    failures.dedup();
    println!(
        "{} changes in {} answers",
        changes.into_inner(),
        cases.len()
    );
    assert!(
        failures.is_empty(),
        "{} losses:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
