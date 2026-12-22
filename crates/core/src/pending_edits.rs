//! Edits on their way: what each message held when Slack last confirmed it, so a refusal
//! never leaves text on a row that Slack did not take.

use serde_json::Value;
use slack_store::MessageRecord;
use std::collections::HashMap;

/// What an edit changes of a message.
#[derive(Clone)]
pub(crate) struct Content {
    text: String,
    edited: bool,
    rich: Vec<Value>,
}

impl Content {
    pub fn new(text: String, edited: bool, rich: Vec<Value>) -> Self {
        Self { text, edited, rich }
    }

    pub fn of(m: &MessageRecord) -> Self {
        Self::new(m.text.clone(), m.edited, m.rich_text.clone())
    }

    /// Whether `m` says this.
    pub fn is(&self, m: &MessageRecord) -> bool {
        m.text == self.text && m.rich_text == self.rich
    }

    pub fn put(&self, m: &mut MessageRecord) {
        m.text = self.text.clone();
        m.edited = self.edited;
        m.rich_text = self.rich.clone();
    }
}

struct Message {
    confirmed: Content,
    /// Edits up to this id cannot change `confirmed`: a later one was taken, or Slack sent
    /// the message since.
    as_of: u64,
    newest: u64,
    /// What an edit or an answer last put on the row.
    shown: Content,
    pending: Vec<(u64, Content)>,
}

impl Message {
    /// What the row should say: the newest edit still on its way, else the confirmed text.
    fn current(&self) -> &Content {
        let newest = self.pending.iter().rev().find(|(id, _)| *id > self.as_of);
        newest.map_or(&self.confirmed, |(_, c)| c)
    }
}

/// How an answered edit changes its message.
pub(crate) struct Answer {
    was: [Content; 2],
    now: Content,
    confirmed: Content,
}

impl Answer {
    /// Updates a loaded row, unless it says something else than was put there.
    pub fn apply(&self, row: &mut MessageRecord) {
        if self.was.iter().any(|c| c.is(row)) {
            self.now.put(row);
        }
    }

    /// The row as the cache may keep it: without the text of an edit still on its way.
    pub fn cached(&self, mut row: MessageRecord) -> MessageRecord {
        if self.now.is(&row) {
            self.confirmed.put(&mut row);
        }
        row
    }
}

#[derive(Default)]
pub(crate) struct PendingEdits(HashMap<(String, String), Message>);

impl PendingEdits {
    /// Edit `id` of a row that said `before` is on its way with `new`.
    pub fn sending(&mut self, channel: &str, ts: &str, id: u64, before: Content, new: Content) {
        let key = (channel.to_string(), ts.to_string());
        let m = self.0.entry(key).or_insert_with(|| Message {
            confirmed: before.clone(),
            as_of: 0,
            newest: 0,
            shown: before,
            pending: Vec::new(),
        });
        m.newest = id;
        m.shown = new.clone();
        m.pending.push((id, new));
    }

    /// Slack sent the message with `text`: that is confirmed. `rich` is `None` without blocks.
    pub fn received(
        &mut self,
        channel: &str,
        ts: &str,
        text: &str,
        edited: bool,
        rich: Option<&[Value]>,
    ) {
        let key = (channel.to_string(), ts.to_string());
        let Some(m) = self.0.get_mut(&key).filter(|_| !text.is_empty()) else {
            return;
        };
        let rich = match rich {
            Some(rich) => rich.to_vec(),
            None if text == m.confirmed.text => m.confirmed.rich.clone(),
            None => Vec::new(),
        };
        m.confirmed = Content::new(text.into(), edited, rich);
        m.as_of = m.newest;
    }

    /// Slack took (`ok`) or refused edit `id`.
    pub fn answered(&mut self, channel: &str, ts: &str, id: u64, ok: bool) -> Option<Answer> {
        let key = (channel.to_string(), ts.to_string());
        let m = self.0.get_mut(&key)?;
        let at = m.pending.iter().position(|(i, _)| *i == id)?;
        let (_, content) = m.pending.remove(at);
        let was = [m.shown.clone(), m.confirmed.clone()];
        if ok && id > m.as_of {
            m.confirmed = content;
            m.as_of = id;
        }
        m.shown = m.current().clone();
        let answer = Answer {
            was,
            now: m.shown.clone(),
            confirmed: m.confirmed.clone(),
        };
        if m.pending.is_empty() {
            self.0.remove(&key);
        }
        Some(answer)
    }
}
