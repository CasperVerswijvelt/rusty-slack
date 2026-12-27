//! The Activity view (D8): mentions, thread replies and reactions from `activity.feed`, with
//! bodies from `messages.list`. In memory only. Fetching lives in `sync/activity.rs`.

use crate::media::MediaKey;
use crate::model::{Model, Names};
use crate::mrkdwn::NameLookup;
use crate::notify::truncate;
use crate::rows::EntryRows;
use crate::said::UNKNOWN_CONVERSATION;
use crate::stand_in::line;
use crate::view::{MessageRow, RowContext, title, ts_num};
use crate::view_sidebar::channel_row;
use crate::views::{ActivityFilter, ActivityKinds, SideChoices, ViewStatus};
use crate::vip::Vips;
use chrono::TimeZone;
use slack_store::MessageRecord;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

/// Items per `activity.feed` page.
pub(crate) const ACTIVITY_PAGE: u32 = 30;

/// While a filter hides items, older pages load by themselves until this many are in sight...
const ENOUGH_IN_SIGHT: usize = 10;
/// ...but at most this many pages per opening, choice change or
/// [`crate::Command::LoadMoreActivity`].
pub(crate) const PAGES_IN_A_ROW: u8 = 3;

/// Least time between two badge reloads on live events (#32).
pub(crate) const ACTIVITY_REFRESH: Duration = Duration::from_secs(10);

/// A live event waits this long before its badge reload, so Slack's feed has the item.
pub(crate) const ACTIVITY_SETTLE: Duration = Duration::from_secs(2);

/// What an Activity item is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ActivityKind {
    /// You, a group of yours, the channel or a keyword was mentioned.
    Mention,
    /// New replies in a thread you follow.
    Thread,
    /// Someone reacted to your message.
    Reaction,
}

impl ActivityKind {
    pub const ALL: [ActivityKind; 3] = [Self::Mention, Self::Thread, Self::Reaction];

    /// Its name in the cached choice.
    pub(crate) fn pref(self) -> &'static str {
        match self {
            Self::Mention => "mentions",
            Self::Thread => "threads",
            Self::Reaction => "reactions",
        }
    }
}

/// One item of the Activity view, ready to draw.
#[derive(Debug, Clone, PartialEq)]
pub struct ActivityItem {
    /// Slack's key: [`crate::Command::ActivityMarkRead`] and the others name the item by it.
    pub key: String,
    pub kind: ActivityKind,
    pub unread: bool,
    /// A choice leaves it out ([`ActivityList::visible`]).
    pub out_of_sight: bool,
    /// Who acted: the author, or for a reaction who reacted.
    pub actor: Option<String>,
    /// The actor is a VIP.
    pub by_vip: bool,
    /// Their name; empty while unknown.
    pub actor_name: String,
    pub actor_avatar: Option<MediaKey>,
    pub channel: String,
    /// `#name`, the person, or the group's people.
    pub title: String,
    /// The message: for a thread its newest reply.
    pub ts: String,
    pub thread_ts: Option<String>,
    /// When it happened, such as "Dec 14th at 16:28".
    pub time_label: String,
    /// The tooltip of the row's time.
    pub full_time: String,
    /// When it happened, short as in the DMs list: "16:28", "Yesterday", "Dec 14".
    pub time_short: String,
    /// `None` while Slack did not give the body.
    pub message: Option<Arc<MessageRow>>,
    /// The message as one plain line; empty while unknown.
    pub preview: String,
    /// The emoji name, for a reaction.
    pub reaction: Option<String>,
    /// Unread replies, for a thread.
    pub unread_replies: u32,
}

/// An item's headline in three parts: `name` is drawn bold, a reaction's emoji goes between
/// `before` and `after` ("Ann", "reacted", "to your message in #dev").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Headline {
    pub name: String,
    pub before: String,
    pub after: String,
}

impl ActivityItem {
    /// "Ann mentioned you in #dev", "3 new replies in #dev", "Ann reacted :tada: to your message
    /// in #dev".
    pub fn headline(&self) -> Headline {
        let who = if self.actor_name.is_empty() {
            "Someone".to_string()
        } else {
            self.actor_name.clone()
        };
        let (name, before, after) = match self.kind {
            ActivityKind::Mention => (
                who,
                format!("mentioned you in {}", self.title),
                String::new(),
            ),
            ActivityKind::Reaction => (
                who,
                "reacted".to_string(),
                format!("to your message in {}", self.title),
            ),
            ActivityKind::Thread => {
                let replies = match self.unread_replies {
                    0 => "Replies".to_string(),
                    1 => "1 new reply".to_string(),
                    n => format!("{n} new replies"),
                };
                (replies, format!("in {}", self.title), String::new())
            }
        };
        Headline {
            name,
            before,
            after,
        }
    }
}

/// The Activity view's list, newest first. Items a choice leaves out are flagged, never dropped.
#[derive(Debug, Clone, PartialEq)]
pub struct ActivityList {
    pub filter: ActivityFilter,
    /// The Unreads switch.
    pub unreads: bool,
    /// What the kinds menu of the All tab has ticked.
    pub kinds: ActivityKinds,
    /// The "VIP" check of that menu.
    pub vip_only: bool,
    pub items: Vec<ActivityItem>,
    /// [`crate::Command::LoadMoreActivity`] has a page to load.
    pub has_more: bool,
    pub loading_more: bool,
}

impl ActivityFilter {
    /// The wire item types the filter asks `activity.feed` for.
    pub(crate) fn types(self) -> &'static [&'static str] {
        const MENTIONS: &[&str] = &[
            "at_user",
            "at_user_group",
            "at_channel",
            "at_everyone",
            "keyword",
        ];
        match self {
            ActivityFilter::All => &[
                "at_user",
                "at_user_group",
                "at_channel",
                "at_everyone",
                "keyword",
                "thread_v2",
                "message_reaction",
            ],
            ActivityFilter::Mentions => MENTIONS,
            ActivityFilter::Threads => &["thread_v2"],
            ActivityFilter::Reactions => &["message_reaction"],
        }
    }
}

/// The kind this view draws; `None` for item types it does not know.
pub(crate) fn kind_of(k: &slack_api::ActivityKind) -> Option<ActivityKind> {
    match k {
        slack_api::ActivityKind::Mention => Some(ActivityKind::Mention),
        slack_api::ActivityKind::Thread => Some(ActivityKind::Thread),
        slack_api::ActivityKind::Reaction => Some(ActivityKind::Reaction),
        slack_api::ActivityKind::Other(_) => None,
    }
}

/// Activity state in the model: the last loaded items of each filter.
#[derive(Default)]
pub(crate) struct Activity {
    pub feeds: HashMap<ActivityFilter, Feed>,
    /// Keys cleared this run (D8): never shown again until restart.
    pub hidden: HashSet<String>,
    /// The badge's load after the first sync was started.
    pub badge_started: bool,
    /// Read states set here, by key.
    marks: HashMap<String, Mark>,
    /// Counts what happens to `marks`; a load remembers where it was when it asked Slack.
    pub mark_seq: u64,
    /// A badge reload waits or runs; triggers meanwhile set `refresh_again`.
    pub refresh_running: bool,
    /// A trigger came after the running reload started: one more after it.
    pub refresh_again: bool,
    /// When the last badge reload started.
    pub refresh_last: Option<tokio::time::Instant>,
}

/// The read state set here for an item.
struct Mark {
    unread: bool,
    /// Requests on their way to Slack.
    pending: u32,
    /// [`Activity::mark_seq`] when it was set or last answered.
    at: u64,
}

#[derive(Default)]
pub(crate) struct Feed {
    pub state: ViewStatus,
    pub entries: Vec<Entry>,
    /// The next page's cursor; `None` when none is left.
    pub cursor: Option<String>,
    pub loading_more: bool,
    /// The first page is on its way: older ones wait for it.
    pub loading_first: bool,
    /// [`crate::Command::LoadMoreActivity`] asked for the next page.
    pub wanted: bool,
    /// Pages that may still load by themselves while a filter hides items.
    pub budget: u8,
    /// Numbers first-page loads: a page for an older one is dropped.
    pub seq: u64,
    /// The rows of the items, kept between publishes.
    pub rows: EntryRows<String>,
}

pub(crate) struct Entry {
    pub item: slack_api::ActivityItem,
    pub kind: ActivityKind,
    pub msg: Option<MessageRecord>,
}

impl Entry {
    /// The conversation and timestamp of its message. An entry without is not listed.
    pub fn place(&self) -> Option<(&str, &str)> {
        let body = self.msg.as_ref().map(|m| &m.ts);
        Some((self.item.channel.as_ref()?, self.item.ts.as_ref().or(body)?))
    }

    /// Who acted: the author, or for a reaction who reacted.
    pub fn actor(&self) -> Option<&str> {
        match self.kind {
            ActivityKind::Reaction => self.item.reactor.as_deref(),
            _ => (self.item.author.as_deref())
                .or_else(|| self.msg.as_ref().and_then(|m| m.user.as_deref())),
        }
    }
}

impl Feed {
    /// Takes the next page to load: one that was asked for, or while `choices` hide items and
    /// few are in sight. Returns its cursor.
    pub fn take_next(
        &mut self,
        filter: ActivityFilter,
        choices: SideChoices,
        cleared: &HashSet<String>,
        vips: &Vips,
    ) -> Option<String> {
        if self.loading_more || self.loading_first || self.state != ViewStatus::Ready {
            return None;
        }
        let cursor = self.cursor.clone()?;
        let listed = self.entries.iter();
        let listed = listed.filter(|e| e.place().is_some() && !cleared.contains(&e.item.key));
        let (hidden, in_sight): (Vec<_>, Vec<_>) = listed.partition(|e| {
            let by_vip = e.actor().is_some_and(|a| vips.has(a));
            choices.hides(filter, e.kind, e.item.is_unread, by_vip)
        });
        let short = !hidden.is_empty() && in_sight.len() < ENOUGH_IN_SIGHT;
        if !self.wanted && (self.budget == 0 || !short) {
            return None;
        }
        self.wanted = false;
        self.budget = self.budget.saturating_sub(1);
        self.loading_more = true;
        Some(cursor)
    }

    /// Adds a page, one entry per key.
    pub fn add(&mut self, page: Vec<Entry>) {
        for e in page {
            self.entries.retain(|o| o.item.key != e.item.key);
            self.entries.push(e);
        }
    }

    /// A fresh page 1 on top (#32): its entries replace theirs by key, older entries, the
    /// cursor and paging stay. An entry without a body keeps the loaded one. A feed not loaded
    /// yet takes the page as its first.
    pub fn refresh_first(&mut self, page: Vec<Entry>, next: Option<String>) {
        let mut old = std::mem::take(&mut self.entries);
        for mut e in page {
            if let Some(at) = old.iter().position(|o| o.item.key == e.item.key) {
                let o = old.remove(at);
                if e.msg.is_none() {
                    e.msg = o.msg;
                }
            }
            self.add(vec![e]);
        }
        self.entries.extend(old);
        if self.state != ViewStatus::Ready {
            self.cursor = next;
            self.state = ViewStatus::Ready;
        }
    }
}

impl Activity {
    /// Unread items of the All feed that are not cleared: the rail badge.
    pub fn unread(&self) -> u32 {
        self.feeds.get(&ActivityFilter::All).map_or(0, |f| {
            f.entries
                .iter()
                .filter(|e| e.item.is_unread && !self.hidden.contains(&e.item.key))
                .count() as u32
        })
    }

    /// Item `key` from any feed.
    pub fn entry(&self, key: &str) -> Option<&Entry> {
        self.feeds
            .values()
            .flat_map(|f| &f.entries)
            .find(|e| e.item.key == key)
    }

    /// Sets the unread state of `key` in every feed, for a request that is about to go out.
    /// Returns its entry for Slack; `None` when no feed has it or it already is so.
    pub fn mark(&mut self, key: &str, unread: bool) -> Option<slack_api::ActivityEntry> {
        // One feed may be older than another: any that differs counts.
        let mut items = self
            .feeds
            .values()
            .flat_map(|f| &f.entries)
            .map(|e| &e.item);
        let item = items.find(|i| i.key == key && i.is_unread != unread)?;
        let entry = item.entry();
        self.mark_seq += 1;
        let at = self.mark_seq;
        let mark = self.marks.entry(key.to_string()).or_insert(Mark {
            unread,
            pending: 0,
            at,
        });
        (mark.unread, mark.at) = (unread, at);
        mark.pending += 1;
        self.show_unread(key, unread);
        Some(entry)
    }

    /// Slack answered a request of [`Self::mark`]; a refused one puts back `undo`.
    pub fn marked(&mut self, key: &str, undo: Option<bool>) {
        self.mark_seq += 1;
        if let Some(mark) = self.marks.get_mut(key) {
            mark.pending = mark.pending.saturating_sub(1);
            mark.at = self.mark_seq;
            mark.unread = undo.unwrap_or(mark.unread);
        }
        if let Some(unread) = undo {
            self.show_unread(key, unread);
        }
    }

    fn show_unread(&mut self, key: &str, unread: bool) {
        let entries = self.feeds.values_mut().flat_map(|f| &mut f.entries);
        for e in entries.filter(|e| e.item.key == key) {
            e.item.is_unread = unread;
        }
    }

    /// Keeps the read states set here in a page asked for when [`Self::mark_seq`] was `since`:
    /// Slack may not have known them yet.
    pub fn keep_marks(&self, page: &mut [Entry], since: u64) {
        for e in page {
            if let Some(m) = self.marks.get(&e.item.key)
                && (m.pending > 0 || m.at > since)
            {
                e.item.is_unread = m.unread;
            }
        }
    }
}

impl Model {
    /// The Activity view's list for `filter`.
    /// The items of `filter`, seen at `now` (unix seconds).
    pub(crate) fn activity_rows(
        &mut self,
        filter: ActivityFilter,
        now: i64,
        tz: chrono_tz::Tz,
    ) -> ActivityList {
        let SideChoices {
            activity_unreads: unreads,
            kinds,
            vip_only,
            ..
        } = self.side_choices;
        let key = self.row_parts(tz);
        let mut cache = self
            .views
            .activity
            .feeds
            .get_mut(&filter)
            .map(|f| std::mem::take(&mut f.rows))
            .unwrap_or_default();
        let names = Names::new(
            &self.users,
            &self.convs,
            &self.groups,
            &self.emoji,
            self.self_id.as_deref(),
            self.display,
        );
        cache.start(&key, &names);
        let ctx = RowContext {
            self_id: self.self_id.as_deref(),
            read_cursor: None,
            saved: Some(self.views.saved.open()),
            uses: None,
            texts: None,
            hidden_files: Some(&self.hidden_files),
        };
        let a = &self.views.activity;
        let Some(feed) = a.feeds.get(&filter) else {
            return ActivityList {
                filter,
                unreads,
                kinds,
                vip_only,
                items: Vec::new(),
                has_more: false,
                loading_more: false,
            };
        };
        let items = feed
            .entries
            .iter()
            .filter(|e| !a.hidden.contains(&e.item.key))
            .filter_map(|e| {
                let mut item = self.activity_item(e, &names, ctx, (now, tz), &mut cache)?;
                item.out_of_sight =
                    self.side_choices
                        .hides(filter, item.kind, item.unread, item.by_vip);
                Some(item)
            })
            .collect();
        cache.finish();
        let (has_more, loading_more) = (feed.cursor.is_some(), feed.loading_more);
        if let Some(f) = self.views.activity.feeds.get_mut(&filter) {
            f.rows = cache;
        }
        ActivityList {
            filter,
            unreads,
            kinds,
            vip_only,
            items,
            has_more,
            loading_more,
        }
    }

    pub(crate) fn activity_state(&self, filter: ActivityFilter) -> ViewStatus {
        let feed = self.views.activity.feeds.get(&filter);
        feed.map_or(ViewStatus::Loading, |f| f.state.clone())
    }

    fn activity_item(
        &self,
        e: &Entry,
        names: &Names,
        ctx: RowContext,
        (now, tz): (i64, chrono_tz::Tz),
        cache: &mut EntryRows<String>,
    ) -> Option<ActivityItem> {
        let i = &e.item;
        let (channel, ts) = e.place()?;
        let (channel, ts) = (channel.to_string(), ts.to_string());
        let actor = e.actor().map(str::to_string);
        let title = match self.convs.iter().find(|c| c.id == channel) {
            Some(c) => title(&channel_row(c, names)),
            None => names
                .channel(&channel)
                .map_or_else(|| UNKNOWN_CONVERSATION.into(), |n| format!("#{n}")),
        };
        let when = ts_num(&i.feed_ts).0;
        let local = tz
            .timestamp_opt(when, 0)
            .single()
            .unwrap_or_else(|| tz.timestamp_opt(0, 0).unwrap());
        Some(ActivityItem {
            key: i.key.clone(),
            kind: e.kind,
            unread: i.is_unread,
            out_of_sight: false,
            by_vip: actor.as_deref().is_some_and(|a| self.vip.has(a)),
            actor_name: actor
                .as_deref()
                .map(|a| names.user(a).unwrap_or_default())
                .unwrap_or_default(),
            actor_avatar: actor.as_deref().and_then(|a| names.avatar(a)).map(MediaKey),
            actor,
            channel,
            title,
            thread_ts: i
                .thread_ts
                .clone()
                .or_else(|| e.msg.as_ref().and_then(|m| m.thread_ts.clone())),
            ts,
            time_label: crate::search_state::stamp(&local, names.clock()),
            full_time: crate::search_state::full_stamp(&local, names.clock()),
            time_short: crate::views::dm_time_label(&i.feed_ts, now, tz, names.clock()),
            preview: e.msg.as_ref().map_or_else(String::new, |m| {
                truncate(&line(m, names, &self.hidden_files.deleted))
            }),
            message: e
                .msg
                .as_ref()
                .map(|m| cache.row(i.key.clone(), m, names, tz, ctx)),
            reaction: i.reaction.clone(),
            unread_replies: i.unread_replies,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(kind: ActivityKind, actor: &str, replies: u32) -> ActivityItem {
        ActivityItem {
            key: "k".into(),
            kind,
            unread: true,
            out_of_sight: false,
            actor: None,
            by_vip: false,
            actor_name: actor.into(),
            actor_avatar: None,
            channel: "C1".into(),
            title: "#dev".into(),
            ts: "1.0".into(),
            thread_ts: None,
            time_label: String::new(),
            full_time: String::new(),
            time_short: String::new(),
            message: None,
            preview: String::new(),
            reaction: None,
            unread_replies: replies,
        }
    }

    #[test]
    fn headline_per_kind() {
        let h = |k, a: &str, n| item(k, a, n).headline();
        let line = |h: Headline| format!("{}|{}|{}", h.name, h.before, h.after);
        assert_eq!(
            line(h(ActivityKind::Mention, "Ann", 0)),
            "Ann|mentioned you in #dev|"
        );
        assert_eq!(
            line(h(ActivityKind::Reaction, "Ann", 0)),
            "Ann|reacted|to your message in #dev"
        );
        assert_eq!(
            line(h(ActivityKind::Thread, "", 3)),
            "3 new replies|in #dev|"
        );
        assert_eq!(line(h(ActivityKind::Thread, "", 1)), "1 new reply|in #dev|");
        assert_eq!(line(h(ActivityKind::Thread, "", 0)), "Replies|in #dev|");
        assert!(line(h(ActivityKind::Mention, "", 0)).starts_with("Someone|"));
    }
}
