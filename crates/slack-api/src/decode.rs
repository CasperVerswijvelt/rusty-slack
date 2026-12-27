//! What reading an answer or event left out: one line on stderr per distinct loss, so a change
//! on Slack's side can be found in a log. It names places in our own code and kinds of JSON,
//! never a value.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::sync::Mutex;

use serde::Deserialize;
use serde::de::Error as _;
use serde_json::Value;

use crate::error::Error;

/// Distinct lines written per process.
const LIMIT: usize = 200;

/// The JSON kind of `v`, `missing` for none.
pub(crate) fn kind(v: Option<&Value>) -> &'static str {
    match v {
        None => "missing",
        Some(Value::Null) => "null",
        Some(Value::Bool(_)) => "bool",
        Some(Value::Number(_)) => "number",
        Some(Value::String(s)) if s.is_empty() => "empty text",
        Some(Value::String(_)) => "text",
        Some(Value::Array(_)) => "list",
        Some(Value::Object(_)) => "object",
    }
}

type Loss = (String, String, &'static str, &'static str);

/// The losses already written.
#[derive(Default)]
struct Seen(HashSet<Loss>);

impl Seen {
    /// The line for `loss`, once.
    fn line(&mut self, loss: Loss) -> Option<String> {
        if self.0.len() >= LIMIT || self.0.contains(&loss) {
            return None;
        }
        let (place, path, expected, found) = &loss;
        let line = format!("rusty-slack: {place}: {path}: expected {expected}, found {found}");
        self.0.insert(loss);
        Some(line)
    }
}

thread_local! {
    static PLACE: RefCell<String> = const { RefCell::new(String::new()) };
    static PATH: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
    static LOST: Cell<u32> = const { Cell::new(0) };
}

/// Runs `read` on an answer of `place`: a method, or an event type this client knows.
pub(crate) fn at<T>(place: &str, read: impl FnOnce() -> T) -> T {
    let before = PLACE.with(|p| p.replace(place.to_owned()));
    let out = read();
    PLACE.with(|p| p.replace(before));
    out
}

/// Runs `read` on an entry of the list `key`.
pub(crate) fn inside<T>(key: &'static str, read: impl FnOnce() -> T) -> T {
    PATH.with(|p| p.borrow_mut().push(key));
    let out = read();
    PATH.with(|p| p.borrow_mut().pop());
    out
}

/// Notes that what holds `key` is left out: it needs `expected` there. An empty `key` is the
/// entry itself.
pub(crate) fn lost(key: &'static str, expected: &'static str, found: Option<&Value>) {
    static SEEN: Mutex<Option<Seen>> = Mutex::new(None);
    LOST.with(|n| n.set(n.get() + 1));
    let place = PLACE.with(|p| match p.borrow().as_str() {
        "" => "a stored answer".to_owned(),
        place => place.to_owned(),
    });
    let path = PATH.with(|p| {
        let list = p
            .borrow()
            .iter()
            .map(|k| format!("{k}[]"))
            .collect::<Vec<_>>();
        let key = (!key.is_empty()).then(|| key.to_owned());
        list.into_iter().chain(key).collect::<Vec<_>>().join(".")
    });
    let path = if path.is_empty() {
        "answer".into()
    } else {
        path
    };
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let line = seen
        .get_or_insert_default()
        .line((place, path, expected, kind(found)));
    drop(seen);
    if let Some(line) = line {
        eprintln!("{line}");
    }
}

/// How often [`lost`] was called on this thread.
#[cfg(test)]
pub(crate) fn losses() -> u32 {
    LOST.with(Cell::get)
}

/// The error of an answer to `method` that lacks what the call cannot go on without. A fixed
/// text: serde's own can quote the answer.
pub(crate) fn missing(method: &str, field: &'static str) -> Error {
    at(method, || lost(field, "a usable value", None));
    Error::Decode(serde_json::Error::custom(format!(
        "no {field} in the reply"
    )))
}

/// A type read from the JSON of an answer, field by field: only what identifies it is needed.
pub(crate) trait Read: Sized {
    /// What it cannot be read without, for the error text.
    const NEEDS: &'static str;

    fn read(v: &Value) -> Option<Self>;

    /// [`Read::read`] with an error text that quotes nothing.
    fn from_json<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Self::read(&Value::deserialize(d)?)
            .ok_or_else(|| D::Error::custom(format!("no {} in the reply", Self::NEEDS)))
    }
}

/// `Deserialize` through [`Read`].
macro_rules! deserialize_by_reading {
    ($($name:ty),* $(,)?) => {$(
        impl<'de> serde::Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                <$name as crate::decode::Read>::from_json(d)
            }
        }
    )*};
}
pub(crate) use deserialize_by_reading;

#[cfg(test)]
mod tests {
    use super::*;

    fn loss(path: &str) -> Loss {
        ("a.method".into(), path.into(), "text", "null")
    }

    #[test]
    fn a_loss_is_written_once_and_the_log_is_bounded() {
        let mut seen = Seen::default();
        assert_eq!(
            seen.line(loss("messages[].ts")).as_deref(),
            Some("rusty-slack: a.method: messages[].ts: expected text, found null")
        );
        assert_eq!(seen.line(loss("messages[].ts")), None);
        let written = (0..LIMIT * 2)
            .filter(|i| seen.line(loss(&i.to_string())).is_some())
            .count();
        assert_eq!(written, LIMIT - 1);
    }
}
