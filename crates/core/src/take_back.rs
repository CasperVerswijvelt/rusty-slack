//! Taking back the message just sent (Cmd+Z in an empty message box): which one, and until when.
//! The delete and the text's way back are in `sync/take_back.rs`.

use crate::compose::Outgoing;
use crate::drafts::composer_key;
use std::collections::HashSet;

/// How long after Send, in ms: Slack's own limit.
const LIMIT: i64 = 15_000;

/// A message this app sent from a message box.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Sent {
    /// Its [`crate::model::Local::id`].
    pub local: u64,
    pub channel: String,
    pub thread: Option<String>,
    pub out: Outgoing,
    /// Wall clock of the Send in ms: it goes on while the computer sleeps.
    pub at: i64,
    /// `None` until Slack has answered the post.
    pub ts: Option<String>,
}

impl Sent {
    pub fn key(&self) -> String {
        composer_key(&self.channel, self.thread.as_deref())
    }

    fn is(&self, channel: &str, ts: &str) -> bool {
        self.channel == channel && self.ts.as_deref() == Some(ts)
    }
}

/// A message whose delete Slack was asked for.
struct Taking {
    sent: Sent,
    /// Slack said it is deleted.
    gone: bool,
    /// The delete got no answer: Slack may have done it.
    unanswered: bool,
}

/// How a delete was answered.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Answer {
    Deleted,
    Refused,
    /// Nothing came back.
    Lost,
}

#[derive(Default)]
pub(crate) struct TakeBack {
    /// The last message of each composer, while its conversation shows.
    sent: Vec<Sent>,
    /// Asked for before Slack answered the post.
    waiting: Vec<Sent>,
    taking: Vec<Taking>,
    /// (channel, ts) of those deleted: a late echo does not show them again.
    taken: HashSet<(String, String)>,
    /// How many came back ([`crate::ViewState::taken_back`]).
    pub count: u64,
}

impl TakeBack {
    pub fn sent(&mut self, sent: Sent) {
        self.end(&sent.key());
        self.sent.push(sent);
    }

    /// Composer `key` has no message to take back any more.
    pub fn end(&mut self, key: &str) {
        self.sent.retain(|s| s.key() != key);
    }

    pub fn end_all(&mut self) {
        self.sent.clear();
    }

    /// Message `ts` was edited or deleted by hand.
    pub fn end_message(&mut self, channel: &str, ts: &str) {
        self.sent.retain(|s| !s.is(channel, ts));
        self.taking
            .retain(|t| !(t.unanswered && t.sent.is(channel, ts)));
    }

    /// Keeps those of the conversation and the thread shown.
    pub fn keep_shown(&mut self, shown: impl Fn(&str, Option<&str>) -> bool) {
        self.sent.retain(|s| shown(&s.channel, s.thread.as_deref()));
    }

    /// Cmd+Z in the empty composer `key` at `now`: the message to delete. One still being posted
    /// waits for [`TakeBack::posted`]. A second press finds nothing.
    pub fn press(&mut self, key: &str, now: i64) -> Option<Sent> {
        let at = self.sent.iter().position(|s| s.key() == key)?;
        let sent = self.sent.remove(at);
        // A clock set back offers nothing either.
        if !(0..LIMIT).contains(&(now - sent.at)) {
            return None;
        }
        if sent.ts.is_none() {
            self.waiting.push(sent);
            return None;
        }
        Some(sent)
    }

    /// Slack posted `local` as `ts`: the message to delete, when that was asked meanwhile.
    pub fn posted(&mut self, local: u64, ts: &str) -> Option<Sent> {
        if let Some(s) = self.sent.iter_mut().find(|s| s.local == local) {
            s.ts = Some(ts.into());
        }
        let at = self.waiting.iter().position(|s| s.local == local)?;
        let mut sent = self.waiting.remove(at);
        sent.ts = Some(ts.into());
        Some(sent)
    }

    /// The post of `local` failed: it stays a failed message.
    pub fn failed(&mut self, local: u64) {
        self.sent.retain(|s| s.local != local);
        self.waiting.retain(|s| s.local != local);
    }

    /// The delete of `sent` goes out.
    pub fn taking(&mut self, sent: Sent) {
        if let Some(ts) = &sent.ts {
            self.taken.insert((sent.channel.clone(), ts.clone()));
        }
        self.taking.push(Taking {
            sent,
            gone: false,
            unanswered: false,
        });
    }

    /// Message `ts` is being deleted, or was.
    pub fn is_taken(&self, channel: &str, ts: &str) -> bool {
        self.taken.contains(&(channel.to_string(), ts.to_string()))
    }

    /// The delete is answered: the message whose text goes back.
    pub fn answered(&mut self, channel: &str, ts: &str, answer: Answer) -> Option<Sent> {
        let at = self.taking.iter().position(|t| t.sent.is(channel, ts))?;
        if answer == Answer::Deleted || self.taking[at].gone {
            return Some(self.taking.remove(at).sent);
        }
        self.taken.remove(&(channel.to_string(), ts.to_string()));
        if answer == Answer::Lost {
            self.taking[at].unanswered = true;
        } else {
            self.taking.remove(at);
        }
        None
    }

    /// Slack says message `ts` was deleted. The text goes back when that was the delete that got
    /// no answer.
    pub fn deleted(&mut self, channel: &str, ts: &str) -> Option<Sent> {
        self.sent.retain(|s| !s.is(channel, ts));
        let at = self.taking.iter().position(|t| t.sent.is(channel, ts))?;
        if self.taking[at].unanswered {
            self.taken.insert((channel.to_string(), ts.to_string()));
            return Some(self.taking.remove(at).sent);
        }
        self.taking[at].gone = true;
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sent(local: u64, thread: Option<&str>, at: i64) -> Sent {
        Sent {
            local,
            channel: "C1".into(),
            thread: thread.map(Into::into),
            out: Outgoing::Text(format!("text {local}")),
            at,
            ts: None,
        }
    }

    /// One message, posted as "1.1", sent at 1000.
    fn posted() -> TakeBack {
        let mut t = TakeBack::default();
        t.sent(sent(1, None, 1000));
        assert_eq!(t.posted(1, "1.1"), None);
        t
    }

    #[test]
    fn fifteen_seconds_from_send() {
        assert!(posted().press("C1", 1000).is_some());
        assert!(posted().press("C1", 15_999).is_some());
        assert!(posted().press("C1", 16_000).is_none());
        assert!(posted().press("C1", 999).is_none(), "a clock set back");
        // Slack's late answer gives no more time.
        let mut late = TakeBack::default();
        late.sent(sent(1, None, 1000));
        assert_eq!(late.posted(1, "1.1"), None);
        assert!(late.press("C1", 16_000).is_none());
    }

    #[test]
    fn a_press_during_the_post_waits_for_its_answer() {
        let mut t = TakeBack::default();
        t.sent(sent(1, None, 1000));
        assert_eq!(t.press("C1", 2000), None);
        assert_eq!(t.press("C1", 2100), None);
        t.end_all();
        let taken = t.posted(1, "1.1").expect("asked for in time");
        assert_eq!(taken.ts.as_deref(), Some("1.1"));
        assert_eq!(t.posted(1, "1.1"), None);

        t.sent(sent(2, None, 1000));
        t.press("C1", 2000);
        t.failed(2);
        assert_eq!(t.posted(2, "1.2"), None, "a retry is not taken back");
    }

    #[test]
    fn each_composer_offers_its_last_message_once() {
        let mut t = posted();
        t.sent(sent(2, Some("9.9"), 1000));
        t.posted(2, "1.2");
        t.sent(sent(3, None, 1000));
        t.posted(3, "1.3");
        assert_eq!(t.press("C2", 2000), None);
        let key = composer_key("C1", Some("9.9"));
        assert_eq!(t.press(&key, 2000).unwrap().local, 2);
        assert_eq!(t.press("C1", 2000).unwrap().local, 3);
        assert_eq!(t.press("C1", 2000), None, "not the one before");
    }

    #[test]
    fn leaving_an_edit_or_a_delete_ends_it() {
        let mut t = posted();
        t.keep_shown(|channel, thread| channel == "C1" && thread.is_none());
        assert!(t.press("C1", 2000).is_some());
        let mut t = posted();
        t.keep_shown(|channel, _| channel == "C2");
        assert!(t.press("C1", 2000).is_none());
        let mut t = posted();
        t.end_message("C1", "1.1");
        assert!(t.press("C1", 2000).is_none());
        let mut t = posted();
        assert_eq!(t.deleted("C1", "1.1"), None);
        assert!(t.press("C1", 2000).is_none());
    }

    #[test]
    fn the_text_goes_back_only_for_a_message_that_is_gone() {
        let ask = || {
            let mut t = posted();
            let s = t.press("C1", 2000).unwrap();
            t.taking(s);
            t
        };
        let mut t = ask();
        assert!(t.is_taken("C1", "1.1"));
        assert!(t.answered("C1", "1.1", Answer::Deleted).is_some());
        assert!(t.is_taken("C1", "1.1"));

        let mut t = ask();
        assert_eq!(t.answered("C1", "1.1", Answer::Refused), None);
        assert!(!t.is_taken("C1", "1.1"));
        assert_eq!(t.deleted("C1", "1.1"), None, "deleted by hand later");

        let mut t = ask();
        assert_eq!(t.answered("C1", "1.1", Answer::Lost), None);
        assert!(t.deleted("C1", "1.1").is_some(), "Slack had done it");
        assert_eq!(t.deleted("C1", "1.1"), None);

        let mut t = ask();
        assert_eq!(t.answered("C1", "1.1", Answer::Lost), None);
        t.end_message("C1", "1.1");
        assert_eq!(t.deleted("C1", "1.1"), None, "deleted by hand");

        let mut t = ask();
        assert_eq!(t.deleted("C1", "1.1"), None);
        assert!(t.answered("C1", "1.1", Answer::Lost).is_some());
    }
}
