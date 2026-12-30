//! The bar over a conversation whose first unread message is above what you see: what it
//! counts, its text, when it shows and where a click goes.

use crate::day_chip::{day_chip_label, day_in};
use crate::display::HourClock;
use crate::left_off::LeftOff;
use crate::model::{Model, OpenConv};
use crate::read_state::ts_before;
use crate::source::SlackSource;
use crate::sync::Ctx;
use crate::view::{clock_label, ts_num, unread_of};
use chrono::{DateTime, NaiveDate};
use slack_store::MessageRecord;
use std::sync::Arc;

/// The unread messages of the open conversation, counted from its "New" divider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnreadBar {
    /// The first unread message; `None` when it is older than the loaded ones.
    pub first: Option<String>,
    /// Unread messages of others that are loaded; with `more`, at least this many.
    pub count: usize,
    pub more: bool,
    /// The ts the unread messages start at: the first one's, else the read cursor's.
    pub since: String,
}

/// The open conversation as the link went down: what follows `last` may be missed.
#[derive(Clone)]
pub(crate) struct Gap {
    pub channel: String,
    /// Its newest row.
    pub last: String,
    /// It was open as the link went down. One opened while down has its "New" line from the
    /// read cursor, as any opened conversation.
    pub lost: bool,
    /// The automatic marks since: the read cursor before them, and where they put it.
    pub marked: Option<(Option<String>, String)>,
}

/// Missed messages that wait for [`crate::Command::RowsShown`].
pub(crate) struct Missed {
    /// Where the unread stretch starts if the first of them is not on screen.
    pub cursor: String,
    pub ask: u64,
}

/// Where the first unread message is, seen from the rows on screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarSight {
    /// The list did not report its rows yet.
    Unknown,
    Above,
    /// On screen: the bar has done its work.
    Seen,
    Below,
}

impl UnreadBar {
    /// "3 new messages since 09:41", "50+ new messages since 09:41 yesterday".
    pub fn text(&self, today: NaiveDate, tz: chrono_tz::Tz, clock: HourClock) -> String {
        let plus = if self.more { "+" } else { "" };
        let noun = if self.count == 1 && !self.more {
            "message"
        } else {
            "messages"
        };
        let secs = ts_num(&self.since).0;
        let day = day_in(DateTime::from_timestamp(secs, 0).unwrap_or_default(), tz);
        let clock = clock_label(&self.since, tz, clock);
        let since = if day == today {
            clock
        } else if today.pred_opt() == Some(day) {
            format!("{clock} yesterday")
        } else {
            format!("{clock} on {}", day_chip_label(day, today))
        };
        format!("{}{plus} new {noun} since {since}", self.count)
    }

    /// Whether the first unread stays above the view with message `ts` at the top of the list.
    pub fn stays_above(&self, ts: &str) -> bool {
        self.first.as_deref().is_none_or(|f| ts_num(f) < ts_num(ts))
    }

    /// `shown`: the ts of the rows on screen; `loaded`: whether a ts is a row of this list (a
    /// report of the list before it is not).
    pub fn sight(&self, shown: &[String], loaded: impl Fn(&str) -> bool) -> BarSight {
        let mut shown = shown.iter().filter(|ts| loaded(ts)).peekable();
        if shown.peek().is_none() {
            return BarSight::Unknown;
        }
        let Some(first) = &self.first else {
            return BarSight::Above;
        };
        let first = ts_num(first);
        let (mut older, mut newer) = (false, false);
        for ts in shown {
            match ts_num(ts).cmp(&first) {
                std::cmp::Ordering::Less => older = true,
                std::cmp::Ordering::Equal => return BarSight::Seen,
                std::cmp::Ordering::Greater => newer = true,
            }
        }
        match (older, newer) {
            (false, true) => BarSight::Above,
            (true, false) => BarSight::Below,
            _ => BarSight::Seen,
        }
    }
}

/// The unread messages of `msgs` (oldest first) after `cursor`, not your own. `older`, `newer`:
/// messages exist before the first or after the last of `msgs`.
pub(crate) fn unread_bar(
    msgs: &[MessageRecord],
    cursor: &str,
    me: Option<&str>,
    older: bool,
    newer: bool,
) -> Option<UnreadBar> {
    let read = ts_num(cursor);
    let mut unread = unread_of(msgs, cursor, me);
    let first = unread.next()?;
    let count = 1 + unread.count();
    // Every loaded row is unread and more lie before them.
    let unloaded = older && msgs.first().is_some_and(|m| ts_num(&m.ts) > read);
    let since = match unloaded {
        // A never-read conversation has no cursor time.
        true if read.0 > 0 => cursor.to_string(),
        _ => first.ts.clone(),
    };
    Some(UnreadBar {
        first: (!unloaded).then(|| first.ts.clone()),
        count,
        more: unloaded || newer,
        since,
    })
}

impl OpenConv {
    /// Its bar; `None` once seen or marked read.
    fn unread_bar(&self, me: Option<&str>) -> Option<UnreadBar> {
        if self.bar_done {
            return None;
        }
        let cursor = self.divider_cursor.as_deref()?;
        unread_bar(
            &self.messages,
            cursor,
            me,
            self.has_older(),
            self.window.newer,
        )
    }

    /// The first loaded message after `cursor` that counts as unread.
    fn first_after<'a>(&'a self, cursor: &str, me: Option<&'a str>) -> Option<&'a str> {
        let first = unread_of(&self.messages, cursor, me).next()?;
        Some(&first.ts)
    }

    /// The bar and the "New" line start after `cursor`.
    pub(crate) fn start_unread(&mut self, cursor: String) {
        self.divider_cursor = Some(cursor);
        self.bar_done = false;
        self.missed = None;
    }

    /// It was read up to `ts`, not in this window: past its first unread, the bar leaves.
    fn read_outside(&mut self, ts: &str, me: Option<&str>) {
        let covers = |first: &str| ts_num(ts) >= ts_num(first);
        let missed = self.missed.as_ref();
        let missed = missed.and_then(|m| self.first_after(&m.cursor, me));
        if missed.is_some_and(covers) {
            self.missed = None;
        }
        let first = self.unread_bar(me).and_then(|b| b.first);
        self.bar_done |= first.as_deref().is_none_or(covers);
    }
}

impl Model {
    /// The bar of the open conversation.
    pub(crate) fn unread_bar(&self) -> Option<UnreadBar> {
        self.open.unread_bar(self.self_id.as_deref())
    }

    /// The bar of `channel` leaves, until it is opened again or a new stretch starts
    /// ([`Model::restart_unread`]). Returns whether it was there.
    pub(crate) fn dismiss_bar(&mut self, channel: &str) -> bool {
        if self.open.selected.as_deref() != Some(channel) || self.open.bar_done {
            return false;
        }
        self.open.bar_done = true;
        true
    }

    /// The user marked the conversations `of` read: no window has a bar for them.
    pub(crate) fn end_bars(&mut self, of: impl Fn(&str) -> bool) {
        for c in self.conversations_mut() {
            if c.selected.as_deref().is_some_and(&of) {
                c.bar_done = true;
                c.missed = None;
            }
        }
    }

    /// Slack is about to set the read cursor of `channel` to `ts`. Past ours and past the
    /// first unread of a window, it was read on another device: the bar leaves there.
    /// Call before the cursor moves, on every path that takes Slack's.
    pub(crate) fn read_elsewhere(&mut self, channel: &str, ts: Option<&str>) {
        // Only an open conversation has a bar: a full sync calls this for every one.
        if !self.conversations().any(|c| c.shows(channel)) {
            return;
        }
        let ours = self.convs.iter().find(|c| c.id == channel);
        let ours = ours.and_then(|c| c.last_read.as_deref());
        if let (Some(ts), Some(ours)) = (ts, ours)
            && ts_num(ts) > ts_num(ours)
        {
            self.bars_read(channel, ts, 0);
        }
    }

    /// `channel` was read up to `ts` outside the windows after the first `skip`: 1 is the one
    /// in place.
    pub(crate) fn bars_read(&mut self, channel: &str, ts: &str, skip: usize) {
        let me = self.self_id.take();
        for c in self.conversations_mut().skip(skip) {
            if c.shows(channel) {
                c.read_outside(ts, me.as_deref());
            }
        }
        self.self_id = me;
    }

    /// Message `ts` of someone else reaches the open `channel`. Unless it is seen as it comes
    /// (`seen`: in another window), or an unread stretch still shows, or you marked one, the bar
    /// and the "New" line start at it. Call before the message joins the rows.
    pub(crate) fn restart_unread(&mut self, channel: &str, ts: &str, seen: bool) {
        if !self.shows_latest(channel) || self.auto_read_held(channel) {
            return;
        }
        if !self.in_front(&self.open) {
            if seen {
                self.hold_line(ts);
            } else if self.unread_bar().is_none() {
                self.open.start_unread(ts_before(ts));
            }
        } else {
            // Whether older ones were missed is still open: the line waits for that.
            let lost = |g: &Gap| g.lost && g.channel == channel;
            if self.open.missed.is_some() || self.open.gap.as_ref().is_some_and(lost) {
                self.hold_line(ts);
            }
        }
    }

    /// Without a "New" line among the rows, messages up to `ts` get none as they join.
    fn hold_line(&mut self, ts: &str) {
        let me = self.self_id.as_deref();
        let line = self.open.divider_cursor.as_deref();
        if line.is_some_and(|c| self.open.first_after(c, me).is_none()) {
            self.open.divider_cursor = Some(ts.to_string());
        }
    }

    /// Missed messages still waiting count as not seen: another window came to the front, or their
    /// rows go. Returns whether there were any.
    pub(crate) fn start_missed(&mut self) -> bool {
        let missed = self.open.missed.take();
        let any = missed.is_some();
        if let Some(m) = missed {
            self.open.start_unread(m.cursor);
        }
        any
    }

    /// [`crate::Command::RowsShown`]: unless the first missed message is among `shown`, the
    /// bar and the "New" line start at it. Returns whether this was what `ask` waited for.
    pub(crate) fn rows_shown(&mut self, ask: u64, shown: &[String]) -> bool {
        let Some(m) = self.open.missed.take_if(|m| m.ask == ask) else {
            return false;
        };
        let first = (self.open).first_after(&m.cursor, self.self_id.as_deref());
        if first.is_some_and(|f| !shown.iter().any(|s| s == f)) {
            self.open.start_unread(m.cursor);
        }
        true
    }

    /// The viewing delay is over and `channel` is about to be marked read up to `ts`: that
    /// says nothing about messages missed before it, in any window.
    pub(crate) fn auto_marking(&mut self, channel: &str, ts: &str) {
        let conv = self.convs.iter().find(|c| c.id == channel);
        let cursor = conv.and_then(|c| c.last_read.clone());
        let gaps = self.conversations_mut().filter_map(|c| c.gap.as_mut());
        for gap in gaps.filter(|g| g.channel == channel) {
            let before = gap.marked.take().map_or(cursor.clone(), |m| m.0);
            gap.marked = Some((before, ts.to_string()));
        }
    }

    /// Notes the newest row of the open conversation as the link goes down (or as it opens
    /// while down): what follows it may be missed, also when live messages join first.
    /// `lost`: see [`Gap::lost`].
    pub(crate) fn note_gap(&mut self, lost: bool) {
        let shown = self
            .open
            .selected
            .as_deref()
            .filter(|c| self.shows_latest(c));
        self.open.gap = shown.zip(self.open.messages.last()).map(|(c, m)| Gap {
            channel: c.to_string(),
            last: m.ts.clone(),
            lost,
            marked: None,
        });
    }

    /// [`Model::restart_unread`] for a fetched latest `page` (oldest first), before it is
    /// merged: at the first message of others after the rows from before that is unread,
    /// unless a stretch that began among those rows still shows. A page that does not reach
    /// them replaces the rows, and the stretch starts where they ended. In the window in front
    /// only what a lost link kept away counts, and the app first says which rows are on screen
    /// ([`Model::rows_shown`]). An `old` page, asked before the link came back, ends no gap.
    pub(crate) fn caught_up(
        &mut self,
        channel: &str,
        page: &[MessageRecord],
        has_more: bool,
        old: bool,
    ) {
        if !self.shows_latest(channel) {
            return;
        }
        let gap = self.open.gap.as_ref().filter(|g| g.channel == channel);
        let gap = gap.cloned();
        // Down again, or an old page: it may be older than the gap.
        if self.connected && !old {
            self.open.gap = None;
        }
        let newest = self.open.messages.last().map(|m| m.ts.clone());
        let Some(last) = gap.as_ref().map(|g| g.last.clone()).or(newest.clone()) else {
            return;
        };
        let lost = gap.as_ref().is_some_and(|g| g.lost);
        let marked = gap.and_then(|g| g.marked);
        let me = self.self_id.as_deref();
        let cursor = self
            .open
            .divider_cursor
            .as_deref()
            .filter(|_| !self.open.bar_done);
        let showing = cursor
            .and_then(|c| unread_of(&self.open.messages, c, me).next())
            .is_some_and(|m| ts_num(&m.ts) <= ts_num(&last));
        let reaches = !has_more || page.first().is_none_or(|m| ts_num(&m.ts) <= ts_num(&last));
        let conv = self.convs.iter().find(|c| c.id == channel);
        let mut read = conv.and_then(|c| c.last_read.clone());
        if let Some((before, to)) = marked
            && read.as_deref().is_some_and(|r| ts_num(r) <= ts_num(&to))
        {
            read = before;
        }
        let after = match read {
            Some(r) if ts_num(&r) > ts_num(&last) => r,
            _ => last,
        };
        let first = unread_of(page, &after, me).next().map(|m| m.ts.clone());
        let front = self.in_front(&self.open);
        let hold = lost && front && !self.auto_read_held(channel) && first.is_some();
        let newest = newest.into_iter().chain(page.last().map(|m| m.ts.clone()));
        if let Some(newest) = newest.max_by_key(|ts| ts_num(ts)).filter(|_| hold) {
            self.hold_line(&newest);
            // Down again, the next catch-up starts after what this one brings.
            if let Some(g) = &mut self.open.gap {
                (g.last, g.marked) = (newest, None);
            }
        }
        if !reaches {
            // Rows that joined live would leave a hole before them.
            self.open.messages.set(Vec::new());
        }
        let Some(first) = first else {
            return;
        };
        if showing || (front && !lost) || self.auto_read_held(channel) {
            return;
        }
        // The first missed message is a row now, so it can be on screen.
        let loaded = reaches
            || page
                .first()
                .is_some_and(|m| ts_num(&m.ts) <= ts_num(&after));
        let mut cursor = if reaches { ts_before(&first) } else { after };
        // An earlier catch-up still waits: it began before this one.
        if let Some(m) = self.open.missed.take() {
            cursor = m.cursor;
        }
        if !front || !loaded {
            return self.open.start_unread(cursor);
        }
        self.open.missed = Some(Missed {
            cursor,
            ask: self.seqs.next(),
        });
    }
}

/// [`crate::Command::JumpToUnread`]: scrolls to the first unread message of `channel`, loading
/// a window around the read cursor when it is not among the rows.
pub(crate) fn jump<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, channel: String) {
    let (cursor, loaded) = {
        let mut m = ctx.model.lock().unwrap();
        if m.open.selected.as_deref() != Some(channel.as_str()) {
            return;
        }
        m.show_messages();
        let Some(cursor) = m.open.divider_cursor.clone() else {
            drop(m);
            return ctx.publish();
        };
        (cursor, m.unread_bar().and_then(|b| b.first))
    };
    match loaded {
        Some(ts) => {
            ctx.model.lock().unwrap().scroll_to_row(ts);
            ctx.publish();
        }
        None => crate::window::jump_after(ctx, channel, cursor, LeftOff::None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-12-18 09:41 UTC.
    const AT: i64 = 1_797_586_860;

    fn rec(secs: i64, user: &str) -> MessageRecord {
        crate::sync::records(
            "C1",
            vec![slack_api::Message {
                ts: format!("{secs}.000100"),
                user: Some(user.into()),
                ..Default::default()
            }],
        )
        .remove(0)
    }

    fn ts(secs: i64) -> String {
        format!("{secs}.000100")
    }

    fn bar(msgs: &[MessageRecord], cursor: i64, older: bool) -> Option<UnreadBar> {
        unread_bar(msgs, &ts(cursor), Some("U0"), older, false)
    }

    #[test]
    fn counts_the_unread_of_others_from_the_cursor() {
        let msgs = [
            rec(AT - 60, "U1"),
            rec(AT, "U1"),
            rec(AT + 60, "U0"),
            rec(AT + 120, "U2"),
        ];
        let got = bar(&msgs, AT - 60, true).unwrap();
        assert_eq!((got.count, got.more), (2, false));
        assert_eq!(got.first, Some(ts(AT)));
        assert_eq!(got.since, ts(AT));
        assert_eq!(bar(&msgs, AT + 120, true), None);
        // Only your own after the cursor: nothing new.
        assert_eq!(bar(&msgs[..3], AT, false), None);
        // All loaded are unread, and nothing older exists: the first is known.
        assert_eq!(
            bar(&msgs, AT - 600, false).unwrap().first,
            Some(ts(AT - 60))
        );
    }

    #[test]
    fn more_unread_than_loaded_say_so() {
        let msgs = [rec(AT, "U1"), rec(AT + 60, "U1")];
        let got = bar(&msgs, AT - 600, true).unwrap();
        assert_eq!((got.first.clone(), got.count, got.more), (None, 2, true));
        assert_eq!(got.since, ts(AT - 600), "since the cursor");
        // A never-read conversation: since the oldest loaded.
        let never = unread_bar(&msgs, "0000000000.000000", None, true, false).unwrap();
        assert_eq!(never.since, ts(AT));
        // A jumped window has newer ones.
        let jumped = unread_bar(&msgs, &ts(AT), None, false, true).unwrap();
        assert!(jumped.more);
    }

    #[test]
    fn the_text_names_the_day_once_it_is_not_today() {
        let tz = chrono_tz::Tz::UTC;
        let day = |d| NaiveDate::from_ymd_opt(2026, 12, d).unwrap();
        let mut got = bar(&[rec(AT, "U1")], AT - 60, false).unwrap();
        assert_eq!(
            got.text(day(18), tz, HourClock::TwentyFour),
            "1 new message since 09:41"
        );
        got.count = 3;
        assert_eq!(
            got.text(day(19), tz, HourClock::TwentyFour),
            "3 new messages since 09:41 yesterday"
        );
        got.count = 50;
        got.more = true;
        assert_eq!(
            got.text(day(21), tz, HourClock::TwentyFour),
            "50+ new messages since 09:41 on Friday, 18 December"
        );
        assert_eq!(
            got.text(day(18), tz, HourClock::Twelve),
            "50+ new messages since 9:41 AM"
        );
    }

    #[test]
    fn only_the_open_conversations_cursor_takes_its_bar() {
        let conv = |id: &str| slack_store::ConversationRecord {
            id: id.into(),
            name: id.into(),
            kind: slack_store::ConversationKind::Channel,
            is_private: false,
            unread: true,
            mentions: 0,
            latest_ts: Some(ts(AT)),
            dm_peer: None,
            mpim_members: Vec::new(),
            last_read: Some(ts(AT - 60)),
        };
        let mut m = Model {
            convs: vec![conv("C1"), conv("C2")],
            ..Model::default()
        };
        m.open("C1".into(), vec![rec(AT, "U1")], false);
        assert!(m.unread_bar().is_some());
        m.read_elsewhere("C2", Some(&ts(AT)));
        assert!(m.unread_bar().is_some());
        m.read_elsewhere("C1", Some(&ts(AT)));
        assert!(m.unread_bar().is_none());
    }

    #[test]
    fn it_shows_only_while_the_first_unread_is_above() {
        let got = bar(&[rec(AT, "U1")], AT - 60, false).unwrap();
        let sight = |b: &UnreadBar, shown: &[i64]| {
            let shown: Vec<String> = shown.iter().map(|s| ts(*s)).collect();
            b.sight(&shown, |t| t != ts(1))
        };
        assert_eq!(sight(&got, &[]), BarSight::Unknown);
        assert_eq!(sight(&got, &[1]), BarSight::Unknown, "another list's rows");
        assert_eq!(sight(&got, &[AT + 60]), BarSight::Above);
        assert_eq!(sight(&got, &[AT - 60, AT]), BarSight::Seen);
        assert_eq!(sight(&got, &[AT - 60]), BarSight::Below);
        let unloaded = UnreadBar { first: None, ..got };
        assert_eq!(sight(&unloaded, &[AT]), BarSight::Above);
    }
}
