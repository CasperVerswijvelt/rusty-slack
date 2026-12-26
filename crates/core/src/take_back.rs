//! Taking back the message just sent (Cmd+Z in an empty message box): which one, and until when.
//! The delete and the text's way back are in `sync/take_back.rs`.

use crate::compose::Outgoing;
use crate::drafts::composer_key;
use std::collections::HashSet;

/// How long after Send, in ms: Slack's own limit.
const LIMIT: i64 = 15_000;

/// How long, in ms and while connected, a deletion Slack reports may be the delete that got no
/// answer. One after that is someone's own.
const LATE: i64 = 30_000;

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
    /// The stored copy of its text.
    row: i64,
    /// Slack said it is deleted.
    gone: bool,
    /// The delete got no answer: Slack may have done it.
    unanswered: Option<Unanswered>,
}

#[derive(Default)]
struct Unanswered {
    /// Until when a deletion counts as this one; `None` while there is no connection.
    until: Option<i64>,
    /// Slack is being asked for the message.
    looking: bool,
}

/// A take back that is over, with the stored copy of its text.
#[derive(Debug, PartialEq)]
pub(crate) enum Over {
    /// The message is gone: its text goes back.
    Back(Sent, i64),
    /// The message stays, or was deleted on purpose: the copy goes.
    Drop(i64),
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

    /// Message `ts` was edited or deleted by hand: the stored copy that may go.
    pub fn end_message(&mut self, channel: &str, ts: &str) -> Option<i64> {
        self.sent.retain(|s| !s.is(channel, ts));
        let at = self.unanswered(channel, ts)?;
        Some(self.taking.remove(at).row)
    }

    fn unanswered(&self, channel: &str, ts: &str) -> Option<usize> {
        (self.taking.iter()).position(|t| t.unanswered.is_some() && t.sent.is(channel, ts))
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

    /// The delete of `sent` goes out; `row` holds its text.
    pub fn taking(&mut self, sent: Sent, row: i64) {
        if let Some(ts) = &sent.ts {
            self.taken.insert((sent.channel.clone(), ts.clone()));
        }
        self.taking.push(Taking {
            sent,
            row,
            gone: false,
            unanswered: None,
        });
    }

    /// Message `ts` is being deleted, or was.
    pub fn is_taken(&self, channel: &str, ts: &str) -> bool {
        self.taken.contains(&(channel.to_string(), ts.to_string()))
    }

    /// The delete is answered at `now`. `None` when nothing came back: what happened is found
    /// out later ([`TakeBack::deleted`], [`TakeBack::looked`]), and the copy stays till then.
    pub fn answered(
        &mut self,
        channel: &str,
        ts: &str,
        answer: Answer,
        connected: bool,
        now: i64,
    ) -> Option<Over> {
        let at = self.taking.iter().position(|t| t.sent.is(channel, ts))?;
        if answer == Answer::Deleted || self.taking[at].gone {
            return Some(self.back(at));
        }
        self.taken.remove(&(channel.to_string(), ts.to_string()));
        if answer == Answer::Lost {
            self.taking[at].unanswered = Some(Unanswered {
                until: connected.then_some(now + LATE),
                looking: false,
            });
            return None;
        }
        Some(Over::Drop(self.taking.remove(at).row))
    }

    fn back(&mut self, at: usize) -> Over {
        let Taking { sent, row, .. } = self.taking.remove(at);
        if let Some(ts) = &sent.ts {
            self.taken.insert((sent.channel.clone(), ts.clone()));
        }
        Over::Back(sent, row)
    }

    /// The connection is back at `now`: a deletion missed meanwhile is told soon.
    pub fn connected(&mut self, now: i64) {
        for u in self.taking.iter_mut().filter_map(|t| t.unanswered.as_mut()) {
            u.until.get_or_insert(now + LATE);
        }
    }

    /// Slack says at `now` that message `ts` was deleted.
    pub fn deleted(&mut self, channel: &str, ts: &str, now: i64) -> Option<Over> {
        self.sent.retain(|s| !s.is(channel, ts));
        let at = self.taking.iter().position(|t| t.sent.is(channel, ts))?;
        let Some(u) = &self.taking[at].unanswered else {
            self.taking[at].gone = true;
            return None;
        };
        if u.until.is_some_and(|until| now > until) {
            return Some(Over::Drop(self.taking.remove(at).row));
        }
        Some(self.back(at))
    }

    /// The messages of `channel` (`None`: any) to ask Slack for, once at a time.
    pub fn unsettled(&mut self, channel: Option<&str>) -> Vec<Sent> {
        let mut found = Vec::new();
        for t in &mut self.taking {
            if let Some(u) = t.unanswered.as_mut().filter(|u| !u.looking)
                && channel.is_none_or(|c| c == t.sent.channel)
            {
                u.looking = true;
                found.push(t.sent.clone());
            }
        }
        found
    }

    /// Whether Slack still has message `ts`; `None` when it could not say.
    pub fn looked(&mut self, channel: &str, ts: &str, there: Option<bool>) -> Option<Over> {
        let at = self.unanswered(channel, ts)?;
        match there {
            Some(true) => Some(Over::Drop(self.taking.remove(at).row)),
            Some(false) => Some(self.back(at)),
            None => {
                if let Some(u) = &mut self.taking[at].unanswered {
                    u.looking = false;
                }
                None
            }
        }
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
        assert_eq!(t.deleted("C1", "1.1", 1500), None);
        assert!(t.press("C1", 2000).is_none());
    }

    /// A press at 2000 whose delete is out.
    fn asked() -> TakeBack {
        let mut t = posted();
        let s = t.press("C1", 2000).unwrap();
        t.taking(s, 7);
        t
    }

    /// The delete got no answer at 3000.
    fn lost(connected: bool) -> TakeBack {
        let mut t = asked();
        assert_eq!(answered(&mut t, Answer::Lost, connected), None);
        assert!(!t.is_taken("C1", "1.1"), "it shows again");
        t
    }

    fn answered(t: &mut TakeBack, answer: Answer, connected: bool) -> Option<Over> {
        t.answered("C1", "1.1", answer, connected, 3000)
    }

    fn back(over: Option<Over>) -> bool {
        matches!(over, Some(Over::Back(_, 7)))
    }

    #[test]
    fn the_text_goes_back_only_for_a_message_that_is_gone() {
        let mut t = asked();
        assert!(t.is_taken("C1", "1.1"));
        assert!(back(answered(&mut t, Answer::Deleted, true)));
        assert!(t.is_taken("C1", "1.1"));

        let mut t = asked();
        assert_eq!(answered(&mut t, Answer::Refused, true), Some(Over::Drop(7)));
        assert!(!t.is_taken("C1", "1.1"));
        assert_eq!(t.deleted("C1", "1.1", 3001), None, "deleted by hand later");

        let mut t = asked();
        assert_eq!(t.deleted("C1", "1.1", 2500), None);
        assert!(back(answered(&mut t, Answer::Lost, true)));
    }

    #[test]
    fn a_lost_answer_is_settled_by_what_slack_shows() {
        let mut t = lost(true);
        assert!(back(t.deleted("C1", "1.1", 3000 + LATE)));
        assert!(t.is_taken("C1", "1.1"));
        assert_eq!(t.deleted("C1", "1.1", 4000), None);

        let mut t = lost(true);
        assert_eq!(t.unsettled(Some("C2")), []);
        assert_eq!(t.unsettled(Some("C1")).len(), 1);
        assert_eq!(t.unsettled(None), [], "one look at a time");
        assert_eq!(t.looked("C1", "1.1", None), None);
        assert_eq!(t.unsettled(None).len(), 1);
        assert_eq!(t.looked("C1", "1.1", Some(true)), Some(Over::Drop(7)));
        assert_eq!(t.deleted("C1", "1.1", 4000), None);

        let mut t = lost(true);
        assert!(back(t.looked("C1", "1.1", Some(false))));

        let mut t = lost(true);
        assert_eq!(t.end_message("C1", "1.1"), Some(7), "deleted by hand");
        assert_eq!(t.deleted("C1", "1.1", 4000), None);
    }

    #[test]
    fn a_deletion_long_after_a_lost_answer_is_someones_own() {
        let mut t = lost(true);
        assert_eq!(t.deleted("C1", "1.1", 3001 + LATE), Some(Over::Drop(7)));
        // Without a connection nothing could be told: the time runs from the next one.
        let mut t = lost(false);
        t.connected(9_000_000);
        t.connected(9_900_000);
        assert_eq!(
            t.deleted("C1", "1.1", 9_000_001 + LATE),
            Some(Over::Drop(7))
        );
        let mut t = lost(false);
        t.connected(9_000_000);
        assert!(back(t.deleted("C1", "1.1", 9_000_000 + LATE)));
    }
}
