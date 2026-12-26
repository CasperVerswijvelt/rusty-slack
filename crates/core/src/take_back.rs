//! Taking back the message just sent (Cmd+Z in an empty message box): which one, and until when.
//! The delete and the text's way back are in `sync/take_back.rs`.

use crate::compose::Outgoing;
use crate::drafts::composer_key;
use std::collections::HashSet;
use std::time::Duration;

/// How long after Send, in ms: Slack's own limit.
const LIMIT: i64 = 15_000;

/// How long, in ms and while connected, a message found gone may be the delete that got no
/// answer. After that it is someone's own, and the take back is over.
const LATE: i64 = 30_000;

/// The waits after a lost answer or a new connection: the last look, then the end.
pub(crate) const LAST_WAITS: [Duration; 2] = [Duration::from_secs(20), Duration::from_secs(11)];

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

struct Unanswered {
    /// What was left of [`LATE`] at `since`.
    left: i64,
    /// Connected since then; `None` while there is no connection.
    since: Option<i64>,
    /// Slack is being asked for the message.
    looking: bool,
}

impl Unanswered {
    fn left(&self, now: i64) -> i64 {
        // A clock set back gives no more time.
        self.left - self.since.map_or(0, |since| (now - since).max(0))
    }

    fn over(&self, now: i64) -> bool {
        self.left(now) < 0
    }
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
                left: LATE,
                since: connected.then_some(now),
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
            u.since.get_or_insert(now);
        }
    }

    /// The connection went at `now`: the limit waits for the next one.
    pub fn disconnected(&mut self, now: i64) {
        for u in self.taking.iter_mut().filter_map(|t| t.unanswered.as_mut()) {
            u.left = u.left(now);
            u.since = None;
        }
    }

    /// Slack says at `now` that message `ts` was deleted. After the limit the text does not go
    /// back; its stored copy stays, for the next start.
    pub fn deleted(&mut self, channel: &str, ts: &str, now: i64) -> Option<Over> {
        self.sent.retain(|s| !s.is(channel, ts));
        let at = self.taking.iter().position(|t| t.sent.is(channel, ts))?;
        let Some(u) = &self.taking[at].unanswered else {
            self.taking[at].gone = true;
            return None;
        };
        if u.over(now) {
            self.taking.remove(at);
            return None;
        }
        Some(self.back(at))
    }

    /// The messages of `channel` (`None`: any) to ask Slack for, once at a time. Those past the
    /// limit end here: nobody knows what became of them, so the stored copy stays.
    pub fn unsettled(&mut self, channel: Option<&str>, now: i64) -> Vec<Sent> {
        self.taking.retain(|t| {
            let u = t.unanswered.as_ref();
            u.is_none_or(|u| u.looking || !u.over(now))
        });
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

    /// Whether Slack still has message `ts`, told at `now`; `None` when it could not say. After
    /// the limit as in [`TakeBack::deleted`].
    pub fn looked(
        &mut self,
        channel: &str,
        ts: &str,
        there: Option<bool>,
        now: i64,
    ) -> Option<Over> {
        let at = self.unanswered(channel, ts)?;
        let u = self.taking[at].unanswered.as_mut()?;
        u.looking = false;
        let over = u.over(now);
        match there {
            Some(true) => Some(Over::Drop(self.taking.remove(at).row)),
            Some(false) if !over => Some(self.back(at)),
            _ => {
                if over {
                    self.taking.remove(at);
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
        assert_eq!(t.unsettled(Some("C2"), 4000), []);
        assert_eq!(t.unsettled(Some("C1"), 4000).len(), 1);
        assert_eq!(t.unsettled(None, 4000), [], "one look at a time");
        assert_eq!(t.looked("C1", "1.1", None, 4000), None);
        assert_eq!(t.unsettled(None, 4000).len(), 1);
        assert_eq!(t.looked("C1", "1.1", Some(true), 4000), Some(Over::Drop(7)));
        assert_eq!(t.deleted("C1", "1.1", 4000), None);

        let mut t = lost(true);
        assert!(back(t.looked("C1", "1.1", Some(false), 4000)));

        let mut t = lost(true);
        assert_eq!(t.end_message("C1", "1.1"), Some(7), "deleted by hand");
        assert_eq!(t.deleted("C1", "1.1", 4000), None);
    }

    /// Nothing gives the text back at `now`, and the entry is over.
    fn over(mut t: TakeBack, now: i64) {
        assert_eq!(t.unsettled(None, now), [], "no look");
        assert_eq!(t.deleted("C1", "1.1", now), None);
        assert!(t.taking.is_empty());
    }

    #[test]
    fn after_the_limit_nothing_gives_the_text_back() {
        let end = 3000 + LATE;
        over(lost(true), end + 1);
        // The deletion is told first.
        let mut t = lost(true);
        assert_eq!(t.deleted("C1", "1.1", end + 1), None);
        assert!(t.taking.is_empty());
        // A look from before the limit ends it, and only a message still there drops the copy.
        for (there, wanted) in [
            (None, None),
            (Some(false), None),
            (Some(true), Some(Over::Drop(7))),
        ] {
            let mut t = lost(true);
            assert_eq!(t.unsettled(None, end).len(), 1);
            assert_eq!(t.unsettled(None, end + 1), []);
            assert_eq!(t.looked("C1", "1.1", there, end + 1), wanted);
            assert!(t.taking.is_empty());
        }
    }

    #[test]
    fn the_limit_runs_while_connected() {
        // Never connected: all of it is left at the first connection.
        let mut t = lost(false);
        assert_eq!(t.unsettled(None, 8_000_000).len(), 1);
        assert_eq!(t.looked("C1", "1.1", None, 8_000_000), None);
        t.connected(9_000_000);
        t.connected(9_900_000);
        over(t, 9_000_001 + LATE);
        let mut t = lost(false);
        t.connected(9_000_000);
        assert!(back(t.deleted("C1", "1.1", 9_000_000 + LATE)));
        // Down after 10 s: 20 s are left at the next connection.
        for (after, ends) in [(LATE - 10_000, false), (LATE - 9_999, true)] {
            let mut t = lost(true);
            t.disconnected(13_000);
            t.disconnected(5_000_000);
            t.connected(9_000_000);
            if ends {
                over(t, 9_000_000 + after);
            } else {
                assert!(back(t.deleted("C1", "1.1", 9_000_000 + after)));
            }
        }
        // An hour asleep, noticed at wake: a new connection does not revive it.
        let mut t = lost(true);
        t.disconnected(3_600_000);
        t.connected(3_601_000);
        over(t, 3_601_000);
    }
}
