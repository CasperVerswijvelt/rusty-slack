//! Edits on their way: what each message held when Slack last confirmed it, so a refusal
//! never leaves text on a row that Slack did not take.

use serde_json::Value;
use slack_store::MessageRecord;
use std::collections::HashMap;
use std::sync::Arc;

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
    /// A delete of it is on its way: its row is gone, the answers are still needed.
    deleting: bool,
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
            deleting: false,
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

    /// (channel, ts) of the messages with an edit on its way.
    pub fn list(&self) -> Arc<Vec<(String, String)>> {
        Arc::new(self.0.keys().cloned().collect())
    }

    /// `row` as the cache may keep it: without the text of an edit still on its way. Every
    /// cache write of a loaded row goes through this.
    pub fn cached(&self, mut row: MessageRecord) -> MessageRecord {
        let key = (row.channel.clone(), row.ts.clone());
        if let Some(m) = self.0.get(&key).filter(|m| m.shown.is(&row)) {
            m.confirmed.put(&mut row);
        }
        row
    }

    /// [`PendingEdits::cached`] for each of `rows`.
    pub fn cached_all(&self, rows: Vec<MessageRecord>) -> Vec<MessageRecord> {
        rows.into_iter().map(|r| self.cached(r)).collect()
    }

    /// The message's row is gone until its delete is answered.
    pub fn deleting(&mut self, channel: &str, ts: &str) {
        if let Some(m) = self.0.get_mut(&(channel.into(), ts.into())) {
            m.deleting = true;
        }
    }

    /// The delete is answered. Refused, `row` comes back: it takes what it should say now,
    /// and the confirmed row for the cache is returned.
    pub fn delete_answered(
        &mut self,
        row: &mut MessageRecord,
        refused: bool,
    ) -> Option<MessageRecord> {
        let key = (row.channel.clone(), row.ts.clone());
        let m = self.0.get_mut(&key)?;
        m.deleting = false;
        let stored = refused.then(|| {
            m.shown = m.current().clone();
            m.shown.put(row);
            let mut stored = row.clone();
            m.confirmed.put(&mut stored);
            stored
        });
        if !refused || m.pending.is_empty() {
            self.0.remove(&key);
        }
        stored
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
        if m.pending.is_empty() && !m.deleting {
            self.0.remove(&key);
        }
        Some(answer)
    }
}
