//! Reminders of saved messages that fall due: which were told already, what the notification
//! says, and how many wait on the badge. The timer is in `sync/reminders.rs`.

use crate::model::{Model, Names};
use crate::mrkdwn::NameLookup;
use crate::notify::{Notification, NotifyKind, author, title, truncate};
use crate::notify_prefs::{Level, dnd_active};
use crate::notify_sound::Sound;
use crate::said::{attributed, is_me};
use crate::saved::{Entry, Saved};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};
use slack_store::{ConversationKind, MessageRecord};

/// How long a reminder told is remembered, and how late one may still be told while the app
/// runs. A run that starts later reaches back to the run before it.
const KEPT: i64 = 24 * 3600;
/// A clock that went back further than this was wrong before: what it told ahead is told again.
const CLOCK_SLIP: i64 = 3600;
/// `since` is written again once it moved this far.
const SAVE_EVERY: i64 = 3600;
/// A message of Slack's about a saved one this close to its time is the same reminder.
const SAME_REMINDER: i64 = 5 * 60;
/// Who posts Slack's own reminders: "Slack" since June 2026, Slackbot before.
const SLACK_USERS: [&str; 2] = ["USLACK", "USLACKBOT"];

/// What a notification of a due reminder is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reminder {
    /// Unix seconds.
    pub due: i64,
    /// The saved message is no longer there: a click opens Later.
    pub gone: bool,
}

/// The reminders told, by channel, ts and due time. Kept between runs; no text of a message.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Told {
    /// Only what falls due after this is told: a first run starts it at now.
    since: i64,
    done: Vec<(String, String, i64)>,
    /// `since` as last written; `None`: there is something to write.
    #[serde(skip)]
    saved: Option<i64>,
}

impl Told {
    /// What the last run kept; without that nothing due before `now` is told.
    pub fn load(kept: Option<&str>, now: i64) -> Told {
        match kept.and_then(|k| serde_json::from_str::<Told>(k).ok()) {
            Some(t) => Told {
                saved: Some(t.since),
                ..t
            },
            None => Told {
                since: now,
                ..Told::default()
            },
        }
    }

    /// What to write for the next run, when it changed.
    pub fn take_unsaved(&mut self) -> Option<String> {
        let still = |s: i64| (self.since - s).abs() < SAVE_EVERY;
        if self.saved.is_some_and(still) {
            return None;
        }
        self.saved = Some(self.since);
        serde_json::to_string(self).ok()
    }

    fn has(&self, e: &Entry, due: i64) -> bool {
        let mut done = self.done.iter();
        done.any(|(c, t, d)| *d == due && *c == e.channel && *t == e.ts)
    }

    fn mark(&mut self, e: &Entry, due: i64) {
        self.done.push((e.channel.clone(), e.ts.clone(), due));
        self.saved = None;
    }

    /// The open items that fell due and were not told yet, soonest first.
    pub fn waiting(&self, saved: &Saved, now: i64) -> Vec<Entry> {
        // A clock that was ahead must not hold back what falls due until then.
        let since = self.since.min(now);
        let mut due: Vec<(i64, &Entry)> = (saved.reminders())
            .filter(|(d, e)| *d > since && *d <= now && !self.has(e, *d))
            .collect();
        due.sort_by_key(|(d, _)| *d);
        due.into_iter().map(|(_, e)| e.clone()).collect()
    }

    /// [`Told::waiting`], which count as told from here.
    fn take(&mut self, saved: &Saved, now: i64) -> Vec<Entry> {
        let new = self.waiting(saved, now);
        for e in &new {
            self.mark(e, e.due.unwrap_or_default());
        }
        self.pass(now);
        new
    }

    /// Everything due until `now` was looked at: forgets what is too old to be told again.
    pub fn pass(&mut self, now: i64) {
        self.since = self.since.min(now).max(now - KEPT);
        let since = self.since;
        self.done
            .retain(|(_, _, d)| *d > since && *d <= now + CLOCK_SLIP);
    }
}

impl Model {
    /// The reminders to notify about at `now`, once each. What falls due while notifications
    /// are paused or off counts as told, so it does not come in a burst afterwards.
    pub(crate) fn take_reminders(&mut self, now: i64, tz: Tz) -> Vec<Entry> {
        let mut new = self.reminders.take(&self.views.saved, now);
        if self.notify.global == Level::Nothing || dnd_active(self, now, tz) {
            return Vec::new();
        }
        new.retain(|e| !e.due.is_some_and(|d| dnd_active(self, d, tz)));
        new
    }

    /// Slack itself posts about a saved message at the time of its reminder: one notification
    /// is enough. For a message of Slack's that would notify: returns whether ours was first,
    /// else ours counts as told.
    pub(crate) fn slack_reminds(&mut self, rec: &MessageRecord, now: i64) -> bool {
        if !(rec.user.as_deref()).is_some_and(|u| SLACK_USERS.contains(&u)) {
            return false;
        }
        let about = |e: &Entry| {
            let link = format!("/archives/{}/p{}", e.channel, e.ts.replace('.', ""));
            rec.text.contains(&link)
        };
        let same = (self.views.saved.reminders())
            .find(|(d, e)| (d - now).abs() <= SAME_REMINDER && about(e))
            .map(|(d, e)| (d, e.clone()));
        let Some((due, e)) = same else { return false };
        if self.reminders.has(&e, due) {
            return true;
        }
        self.reminders.mark(&e, due);
        false
    }

    /// The notification of due item `e`. `body` is its message, when known; `gone`: Slack has
    /// it no longer.
    pub(crate) fn reminder_note(
        &self,
        e: &Entry,
        body: Option<&MessageRecord>,
        gone: bool,
    ) -> Notification {
        let me = self.self_id.as_deref();
        let names = Names::new(
            &self.users,
            &self.convs,
            &self.groups,
            &self.emoji,
            me,
            self.display,
        );
        let conv = self.convs.iter().find(|c| c.id == e.channel);
        let place = match conv {
            Some(c) => Some(title(c, &names)),
            None => names.channel(&e.channel).map(|n| format!("#{n}")),
        };
        let direct = conv.is_some_and(|c| c.kind == ConversationKind::Im);
        let own = body.is_some_and(|b| me.is_some() && b.user.as_deref() == me);
        let who = body.map(|b| if own { "You".into() } else { author(b, &names) });
        // The other person's own message says where it is by itself.
        let place = place.filter(|_| who.is_none() || own || !direct);
        let at = match (place, direct) {
            (None, _) => String::new(),
            (Some(p), true) if own => format!(" to {p}"),
            (Some(p), true) => format!(" with {p}"),
            (Some(p), false) => format!(" in {p}"),
        };
        let local = &self.choices.notifications;
        let text = body.filter(|_| local.show_text).map(|b| {
            let deleted = &self.hidden_files.deleted;
            crate::stand_in::line(b, &names, deleted)
        });
        let body_line = match (&who, text.filter(|t| t != crate::said::NOTHING)) {
            // A `/me` is a sentence, so where it was said goes in front.
            (_, Some(text))
                if let Some(b) = body
                    && is_me(b.subtype.as_deref()) =>
            {
                let line = attributed(&author(b, &names), &text, b.subtype.as_deref());
                let at = at.trim_start();
                match at.split_at_checked(1) {
                    Some((first, rest)) => format!("{}{rest}: {line}", first.to_uppercase()),
                    None => line,
                }
            }
            (Some(who), Some(text)) => format!("{who}{at}: {text}"),
            (Some(_), None) if own => format!("Your message{at}"),
            (Some(who), None) => format!("A message from {who}{at}"),
            (None, _) => format!("A message{at}"),
        };
        Notification {
            title: "Reminder".into(),
            body: truncate(&body_line),
            channel: e.channel.clone(),
            ts: e.ts.clone(),
            in_channel: false,
            thread_ts: body
                .and_then(|b| b.thread_ts.clone())
                .filter(|t| *t != e.ts),
            team_id: self.team_key(),
            subtitle: None,
            kind: NotifyKind::Direct,
            quiet: false,
            sound: match self.notify.sound() {
                true => local.sounds.of(NotifyKind::Direct),
                false => Sound::None,
            },
            reminder: Some(Reminder {
                due: e.due.unwrap_or_default(),
                gone,
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LaterTab;
    use crate::saved::new_entry;

    const NOW: i64 = 1_800_000_000;

    fn saved(dues: &[(&str, i64)]) -> Saved {
        let items = dues.iter();
        let items = items.map(|(ts, due)| new_entry("C1", ts, 0, Some(*due)));
        let mut s = Saved::default();
        s.set_all(LaterTab::InProgress, items.collect(), false);
        s
    }

    fn taken(t: &mut Told, s: &Saved, now: i64) -> Vec<String> {
        t.take(s, now).into_iter().map(|e| e.ts).collect()
    }

    /// `t` as the next run finds it.
    fn restarted(t: &mut Told, now: i64) -> Told {
        t.saved = None;
        Told::load(t.take_unsaved().as_deref(), now)
    }

    #[test]
    fn a_first_run_is_silent_about_what_was_overdue() {
        let s = saved(&[("1.0", NOW - 60), ("2.0", NOW + 60)]);
        for kept in [None, Some("not json")] {
            let mut t = Told::load(kept, NOW);
            assert!(taken(&mut t, &s, NOW).is_empty());
            assert_eq!(taken(&mut t, &s, NOW + 60), ["2.0"]);
            assert!(taken(&mut t, &s, NOW + 60).is_empty());
        }
    }

    #[test]
    fn a_restart_tells_only_what_fell_due_meanwhile() {
        let day = 24 * 3600;
        let mut t = Told::load(None, NOW);
        let s = saved(&[("1.0", NOW + 10), ("2.0", NOW + 5 * day)]);
        assert_eq!(taken(&mut t, &s, NOW + 10), ["1.0"]);
        let mut t = restarted(&mut t, NOW + 20);
        assert!(taken(&mut t, &s, NOW + 20).is_empty());
        // Closed for a week.
        let mut t = restarted(&mut t, NOW + 7 * day);
        assert_eq!(taken(&mut t, &s, NOW + 7 * day), ["2.0"]);
        let mut t = restarted(&mut t, NOW + 7 * day);
        assert!(taken(&mut t, &s, NOW + 9 * day).is_empty());
        assert_eq!(t.done, [], "it does not grow");
    }

    #[test]
    fn a_wrong_clock_does_no_harm() {
        let year = 365 * 24 * 3600;
        let s = saved(&[("1.0", NOW + 100), ("2.0", NOW + 200)]);
        // Back by a moment: not told twice.
        let mut t = Told::load(None, NOW);
        assert_eq!(taken(&mut t, &s, NOW + 100), ["1.0"]);
        assert!(taken(&mut t, &s, NOW + 98).is_empty());
        assert!(taken(&mut t, &s, NOW + 101).is_empty());
        // A year ahead and set right again: both still come at their time.
        let mut t = Told::load(None, NOW + year);
        assert!(taken(&mut t, &s, NOW + year).is_empty());
        assert!(taken(&mut t, &s, NOW).is_empty());
        assert_eq!(taken(&mut t, &s, NOW + 200), ["1.0", "2.0"]);
    }
}
