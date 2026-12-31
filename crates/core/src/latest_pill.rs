//! The pill over a message list you read back in: what is new below the view, when it shows,
//! what it says and where a press goes.
//!
//! New is what someone else wrote above the newest ts seen ([`SeenTo`]), the newest known as
//! the list was opened and, in a channel, its read cursor. In a window jumped into history
//! the new messages are not rows: the core remembers their ts until they are.

use crate::model::{Model, OpenConv, chat};
use crate::view::{MessageRow, ts_num};
use slack_store::MessageRecord;
use std::sync::Arc;

/// A ts as numbers.
type Stamp = (i64, u32);

/// What the pill of one list counts from, published with the list.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PillList {
    /// Another number when another list shows: another conversation or thread, or a jump.
    list: u64,
    /// The newest message known as it was opened.
    since: Stamp,
    /// The channel's read cursor; a thread has none.
    cursor: Stamp,
    /// The list ends before the newest messages.
    has_newer: bool,
    /// New messages that are not rows of the list, oldest first.
    arrived: Arc<Vec<String>>,
}

/// The newest message that was in view in one pane. It only rises while the list stays.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SeenTo {
    list: u64,
    at: Stamp,
}

impl SeenTo {
    /// The pane shows `list` down to message `newest_visible_ts`. Returns whether it rose.
    pub fn shown(&mut self, list: &PillList, newest_visible_ts: &str) -> bool {
        let at = ts_num(newest_visible_ts);
        let rose = self.list != list.list || at > self.at;
        if rose {
            *self = SeenTo {
                list: list.list,
                at,
            };
        }
        rose
    }
}

/// Where the list is scrolled.
#[derive(Debug, Clone, Copy)]
pub struct PillPlace {
    /// At the end of the loaded rows.
    pub at_bottom: bool,
    /// How far that end is, and how high the view is, in the same unit.
    pub from_end: f32,
    pub view_h: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LatestPill {
    /// This many new messages lie below the view.
    New(u32),
    /// Nothing new, but the newest message is far.
    Latest,
}

impl LatestPill {
    pub fn text(self) -> String {
        match self {
            LatestPill::New(1) => "1 new message".into(),
            LatestPill::New(n) => format!("{} new messages", count_label(n)),
            LatestPill::Latest => "Latest messages".into(),
        }
    }

    /// The accessible name.
    pub fn name(self) -> String {
        match self {
            LatestPill::New(1) => "1 new message below, go to it".into(),
            LatestPill::New(_) => format!("{} below, go to them", self.text()),
            LatestPill::Latest => "Latest messages, go to them".into(),
        }
    }
}

fn count_label(n: u32) -> String {
    match n {
        0..=99 => n.to_string(),
        _ => "99+".into(),
    }
}

/// What is new lies above this.
fn floor(list: &PillList, seen: SeenTo) -> Stamp {
    let seen = if seen.list == list.list {
        seen.at
    } else {
        Stamp::default()
    };
    list.since.max(list.cursor).max(seen)
}

/// The index of the first of `arrived` above `floor`.
fn above(arrived: &[String], floor: Stamp) -> usize {
    arrived.partition_point(|ts| ts_num(ts) <= floor)
}

/// The pill over `rows` (oldest first) scrolled to `place`. It reads only the rows newer than
/// what was seen and allocates nothing.
pub fn pill(
    rows: &[Arc<MessageRow>],
    list: &PillList,
    seen: SeenTo,
    place: PillPlace,
) -> Option<LatestPill> {
    if place.at_bottom && !list.has_newer {
        return None;
    }
    let floor = floor(list, seen);
    let newer = rows.iter().rev().take_while(|r| ts_num(&r.ts) > floor);
    let loaded = newer.filter(|r| r.countable).count();
    let count = loaded + list.arrived.len() - above(&list.arrived, floor);
    if count > 0 {
        Some(LatestPill::New(u32::try_from(count).unwrap_or(u32::MAX)))
    } else {
        (list.has_newer || place.from_end > place.view_h).then_some(LatestPill::Latest)
    }
}

/// The ts of the first new message: where a press on [`LatestPill::New`] goes.
pub fn first_new<'a>(
    rows: &'a [Arc<MessageRow>],
    list: &'a PillList,
    seen: SeenTo,
) -> Option<&'a str> {
    let floor = floor(list, seen);
    let newer = rows.iter().rev().take_while(|r| ts_num(&r.ts) > floor);
    let loaded = newer.filter(|r| r.countable).last().map(|r| r.ts.as_str());
    let arrived = list
        .arrived
        .get(above(&list.arrived, floor))
        .map(String::as_str);
    loaded
        .into_iter()
        .chain(arrived)
        .min_by_key(|ts| ts_num(ts))
}

/// Whether a message of this subtype by `user` counts: a person or an app wrote it, not you.
pub(crate) fn countable(subtype: Option<&str>, user: Option<&str>, me: Option<&str>) -> bool {
    chat(subtype) && (me.is_none() || user != me)
}

/// What the core keeps for the pill of one list.
#[derive(Debug, Default)]
pub(crate) struct Counted {
    list: u64,
    since: Stamp,
    arrived: Arc<Vec<String>>,
}

impl Counted {
    /// List number `list`, opened with `known` as its newest message.
    pub fn opened<'a>(list: u64, known: impl IntoIterator<Item = &'a str>) -> Self {
        let mut c = Counted {
            list,
            ..Counted::default()
        };
        known.into_iter().for_each(|ts| c.raise(ts));
        c
    }

    /// `ts` was there before the list was first loaded.
    pub fn raise(&mut self, ts: &str) {
        self.since = self.since.max(ts_num(ts));
    }

    fn remember(&mut self, ts: &str) {
        let key = ts_num(ts);
        let at = self.arrived.partition_point(|t| ts_num(t) < key);
        if self.arrived.get(at).is_none_or(|t| t != ts) {
            Arc::make_mut(&mut self.arrived).insert(at, ts.into());
        }
    }

    /// Returns whether one went.
    fn keep(&mut self, keep: impl Fn(&str) -> bool) -> bool {
        let goes = !self.arrived.iter().all(|ts| keep(ts));
        if goes {
            Arc::make_mut(&mut self.arrived).retain(|ts| keep(ts));
        }
        goes
    }

    pub fn publish(&self, cursor: Option<&str>, has_newer: bool) -> PillList {
        PillList {
            list: self.list,
            since: self.since,
            cursor: cursor.map_or_else(Stamp::default, ts_num),
            has_newer,
            arrived: self.arrived.clone(),
        }
    }
}

impl OpenConv {
    /// `rec` was posted to its conversation: a window that ends before it remembers it.
    pub(crate) fn note_arrival(&mut self, rec: &MessageRecord, me: Option<&str>) {
        let counts = countable(rec.subtype.as_deref(), rec.user.as_deref(), me);
        if counts && self.window.newer && !self.messages.iter().rev().any(|m| m.ts == rec.ts) {
            self.counted.remember(&rec.ts);
        }
    }

    /// Its rows are about to become `next`, which ends before the newest messages when
    /// `newer`: the new ones after `next` stay counted.
    pub(crate) fn keep_counted(&mut self, next: &[MessageRecord], newer: bool, me: Option<&str>) {
        if !newer {
            return;
        }
        let end = next.last().map_or_else(Stamp::default, |m| ts_num(&m.ts));
        let from = end.max(self.counted.since);
        for m in self.messages.iter().rev() {
            if ts_num(&m.ts) <= from {
                break;
            }
            if countable(m.subtype.as_deref(), m.user.as_deref(), me) {
                self.counted.remember(&m.ts);
            }
        }
    }

    /// Rows were loaded: what is one now is not remembered beside them, and a list that
    /// reaches the newest message remembers none.
    pub(crate) fn settle_counted(&mut self) {
        let (newer, rows) = (self.window.newer, &self.messages);
        self.counted
            .keep(|ts| newer && !rows.iter().any(|m| m.ts == ts));
    }
}

impl Model {
    /// Message `ts` of `channel` is gone: no window counts it. Returns whether one did.
    pub(crate) fn forget_arrival(&mut self, channel: &str, ts: &str) -> bool {
        let mut any = false;
        for c in self.conversations_mut() {
            if c.shows(channel) {
                any |= c.counted.keep(|t| t != ts);
            }
        }
        any
    }
}
