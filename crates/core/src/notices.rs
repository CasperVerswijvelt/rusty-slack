//! The notifications raised in this run: which wait to be posted, and which posted ones the
//! app must take back because their message was read or is gone.

use crate::notify::Notification;
use crate::view::ts_num;
use std::collections::VecDeque;

/// The most posted notifications remembered; an older one stays in the system's list.
const KEPT: usize = 256;

/// What a notification is about. It holds no text of the message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Notice {
    pub channel: String,
    pub ts: String,
    /// The thread's root on a reply.
    pub root: Option<String>,
    /// It shows in the channel, so the channel's read mark reads it.
    pub in_channel: bool,
    /// The time of a due reminder of the saved message; reading that message leaves it.
    pub due: Option<i64>,
}

/// The id of the notification about `notice` in workspace `team`, the same in every run.
pub(crate) fn id(team: &str, n: &Notice) -> String {
    if let Some(due) = n.due {
        return format!("due|{team}|{}|{}|{due}", n.channel, n.ts);
    }
    let base = format!("msg|{team}|{}|{}", n.channel, n.ts);
    match &n.root {
        Some(root) if n.in_channel => format!("{base}|{root}|c"),
        Some(root) => format!("{base}|{root}"),
        None => base,
    }
}

/// [`id`] read back: the team and what it is about. `None` for any other id.
fn parse(id: &str) -> Option<(&str, Notice)> {
    let mut parts = id.split('|');
    let kind = parts.next()?;
    let team = parts.next()?;
    let (channel, ts) = (parts.next()?, parts.next()?);
    if kind == "due" {
        let notice = Notice {
            channel: channel.into(),
            ts: ts.into(),
            root: None,
            in_channel: false,
            due: Some(parts.next()?.parse().ok()?),
        };
        return Some((team, notice));
    }
    if kind != "msg" {
        return None;
    }
    let root = parts.next();
    let in_channel = root.is_none() || parts.next() == Some("c");
    let notice = Notice {
        channel: channel.into(),
        ts: ts.into(),
        root: root.map(Into::into),
        in_channel,
        due: None,
    };
    Some((team, notice))
}

#[derive(Default)]
pub(crate) struct Notices {
    waiting: Vec<Notification>,
    posted: VecDeque<(String, Notice)>,
    withdrawn: Vec<String>,
}

impl Notices {
    pub fn push(&mut self, n: Notification) {
        self.waiting.push(n);
    }

    /// Nothing to take back: no work to do.
    pub fn is_empty(&self) -> bool {
        self.waiting.is_empty() && self.posted.is_empty()
    }

    /// The notifications to post, which count as posted from here.
    pub fn take(&mut self) -> Vec<Notification> {
        let notes = std::mem::take(&mut self.waiting);
        // A quiet one is never posted, so there is nothing to take back.
        for n in notes.iter().filter(|n| !n.quiet) {
            self.remember(n.id(), n.notice());
        }
        notes
    }

    /// Takes over the ids of workspace `team` among those an earlier run left delivered.
    pub fn adopt(&mut self, team: &str, ids: &[String]) {
        for id in ids {
            if let Some((t, notice)) = parse(id)
                && t == team
            {
                self.remember(id.clone(), notice);
            }
        }
    }

    fn remember(&mut self, id: String, notice: Notice) {
        if self.posted.iter().any(|(i, _)| *i == id) {
            return;
        }
        if self.posted.len() >= KEPT {
            self.posted.pop_front();
        }
        self.posted.push_back((id, notice));
    }

    /// Drops what `gone` picks: a waiting one is never posted, a posted one is taken back.
    /// Returns whether there is one to take back.
    fn withdraw(&mut self, gone: impl Fn(&Notice) -> bool) -> bool {
        // The conversation on screen is read at once: its sound still plays.
        self.waiting.retain(|n| n.quiet || !gone(&n.notice()));
        let before = self.withdrawn.len();
        self.posted.retain(|(id, n)| {
            let go = gone(n);
            if go {
                self.withdrawn.push(id.clone());
            }
            !go
        });
        self.withdrawn.len() > before
    }

    /// The channels' read marks: `cursor` gives the one of a channel.
    pub fn read<'a>(&mut self, cursor: impl Fn(&str) -> Option<&'a str>) -> bool {
        self.withdraw(|n| {
            n.in_channel && cursor(&n.channel).is_some_and(|c| ts_num(&n.ts) <= ts_num(c))
        })
    }

    /// The thread of `root` was marked read up to `last_read`; `None`: all of it.
    pub fn thread_read(&mut self, channel: &str, root: &str, last_read: Option<&str>) -> bool {
        self.withdraw(|n| {
            n.channel == channel
                && n.root.as_deref() == Some(root)
                && last_read.is_none_or(|r| ts_num(&n.ts) <= ts_num(r))
        })
    }

    pub fn deleted(&mut self, channel: &str, ts: &str) -> bool {
        self.withdraw(|n| n.channel == channel && n.ts == ts)
    }

    /// The saved items changed: `open` says whether one still has a reminder at that time.
    pub fn reminders(&mut self, open: impl Fn(&str, &str, i64) -> bool) -> bool {
        self.withdraw(|n| n.due.is_some_and(|d| !open(&n.channel, &n.ts, d)))
    }

    pub fn all(&mut self) -> bool {
        self.withdraw(|_| true)
    }

    /// The ids to remove from the system since the last call.
    pub fn take_withdrawn(&mut self) -> Vec<String> {
        std::mem::take(&mut self.withdrawn)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notice(ts: &str, root: Option<&str>, in_channel: bool) -> Notice {
        Notice {
            channel: "C1".into(),
            ts: ts.into(),
            root: root.map(Into::into),
            in_channel,
            due: None,
        }
    }

    #[test]
    fn an_id_reads_back() {
        for n in [
            notice("2.0", None, true),
            notice("2.0", Some("1.0"), false),
            notice("2.0", Some("1.0"), true),
            Notice {
                due: Some(1_800_000_000),
                ..notice("2.0", None, false)
            },
        ] {
            assert_eq!(parse(&id("T1", &n)), Some(("T1", n)));
        }
        assert_eq!(parse("msg-4"), None);
    }

    #[test]
    fn a_sound_only_note_survives_the_read_mark_and_is_not_posted() {
        let mut all = Notices::default();
        all.push(Notification {
            title: "Ann".into(),
            body: "Ann: hi".into(),
            channel: "C1".into(),
            ts: "1.0".into(),
            in_channel: true,
            thread_ts: None,
            team_id: "T1".into(),
            subtitle: None,
            kind: crate::NotifyKind::Direct,
            sound: crate::Sound::Ping,
            reminder: None,
            quiet: true,
        });
        // The conversation is on screen, so it is read before the app takes it.
        all.read(|_| Some("9.0"));
        assert_eq!(all.take().len(), 1);
        assert!(all.is_empty());
    }

    #[test]
    fn adopted_ids_of_this_team_are_read_like_posted_ones_and_stay_bounded() {
        let mut all = Notices::default();
        let ids: Vec<String> = (0..KEPT + 2)
            .map(|i| id("T1", &notice(&format!("{i}.0"), None, true)))
            .collect();
        all.adopt("T2", &ids);
        assert!(all.is_empty());
        all.adopt("T1", &ids);
        all.adopt("T1", &ids[KEPT..]);
        assert!(all.read(|_| Some("9999.0")));
        // The two oldest fell out.
        assert_eq!(all.take_withdrawn(), ids[2..]);
    }
}
