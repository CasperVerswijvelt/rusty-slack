//! Edits Slack did not take (#93): what was typed is kept, until the app drops it or the
//! message is edited again. In memory only.

use crate::Doc;
use std::collections::HashMap;
use std::sync::Arc;

/// A refused edit of message `ts`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailedEdit {
    pub channel: String,
    pub ts: String,
    /// The document that was to be saved.
    pub doc: Doc,
    /// Larger than every earlier refusal's: a new value is a new refusal.
    pub seq: u64,
}

#[derive(Default)]
pub(crate) struct FailedEdits {
    list: Arc<Vec<FailedEdit>>,
    /// The newest edit sent of each message: an earlier one's refusal is out of date.
    sent: HashMap<(String, String), u64>,
    next: u64,
}

impl FailedEdits {
    /// An edit of the message is on its way: what was kept of it goes. Returns its id.
    pub fn sending(&mut self, channel: &str, ts: &str) -> u64 {
        self.next += 1;
        self.sent.insert((channel.into(), ts.into()), self.next);
        self.drop_kept(channel, ts);
        self.next
    }

    /// Edit `id` was refused: `doc` is kept, unless a newer edit of the message was sent.
    pub fn failed(&mut self, channel: &str, ts: &str, id: u64, doc: Doc) {
        if self.sent.get(&(channel.into(), ts.into())) != Some(&id) {
            return;
        }
        Arc::make_mut(&mut self.list).push(FailedEdit {
            channel: channel.into(),
            ts: ts.into(),
            doc,
            seq: id,
        });
    }

    /// Forgets what was kept of the message.
    pub fn drop_kept(&mut self, channel: &str, ts: &str) {
        if self.list.iter().any(|f| f.channel == channel && f.ts == ts) {
            Arc::make_mut(&mut self.list).retain(|f| f.channel != channel || f.ts != ts);
        }
    }

    pub fn list(&self) -> Arc<Vec<FailedEdit>> {
        self.list.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_earlier_edits_refusal_is_out_of_date() {
        let mut edits = FailedEdits::default();
        let first = edits.sending("C1", "1");
        let second = edits.sending("C1", "1");
        edits.failed("C1", "1", first, Doc::from_mrkdwn("one"));
        assert!(edits.list().is_empty());
        edits.failed("C1", "1", second, Doc::from_mrkdwn("two"));
        assert_eq!(edits.list()[0].doc, Doc::from_mrkdwn("two"));
        // Another message's edit leaves it.
        edits.sending("C1", "2");
        assert_eq!(edits.list().len(), 1);
    }
}
