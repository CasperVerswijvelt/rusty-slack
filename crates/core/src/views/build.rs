//! Building the shown view from the model.

use super::state::{BuildKey, DmKey};
use super::{
    DmList, DmRow, DraftsTab, LaterTab, ThreadItem, ThreadList, TopItem, UnreadGroup, UnreadList,
    ViewBody, ViewData, ViewKind, ViewStatus,
};
use crate::display::HourClock;
use crate::model::{Model, Names, OpenConv};
use crate::mrkdwn::NameLookup;
use crate::nav::{NavTarget, Place};
use crate::notify::{plain, truncate};
use crate::rows::RowKey;
use crate::said::{attributed, is_me, sender};
use crate::stand_in::{StandIn, stand_in};
use crate::view::{ChannelKind, RowContext, title, ts_num};
use crate::view_sidebar::channel_row;
use slack_api::Presence;
use slack_store::{ConversationKind, MessageRecord};
use std::sync::Arc;

/// Ids of the conversations that exist, and whether a search page does.
pub(crate) struct Known(std::collections::HashSet<String>, bool);

impl Known {
    /// Whether `t` can still be opened: a view always, a conversation while it exists.
    pub(crate) fn exists(&self, t: &NavTarget) -> bool {
        match t {
            NavTarget::Conversation(id) => self.has(id),
            NavTarget::View(_) => true,
            NavTarget::Search => self.1,
        }
    }

    /// Whether conversation `id` can still be opened.
    pub(crate) fn has(&self, id: &str) -> bool {
        self.0.contains(id)
    }

    pub(crate) fn into_ids(self) -> std::collections::HashSet<String> {
        self.0
    }
}

impl Model {
    /// The conversation whose messages show: none while a pane view or its "Files and links" tab
    /// covers them, so nothing auto-marks or
    /// skips a notification for it. A side list leaves it shown (D21).
    pub fn shown_conversation(&self) -> Option<&str> {
        self.shown_in(&self.open)
    }

    /// [`Model::shown_conversation`] of `conv`. No view covers an extra one.
    pub(crate) fn shown_in<'a>(&self, conv: &'a OpenConv) -> Option<&'a str> {
        let covered = self.views.shown.is_some() && !conv.is_extra();
        let messages = conv.channel_files.tab == crate::ChannelTab::Messages;
        conv.selected.as_deref().filter(|_| messages && !covered)
    }

    /// The conversations history can still open, to skip the rest.
    pub(crate) fn known_conversations(&self) -> Known {
        let visiting =
            (self.conversations()).filter_map(|c| Some(c.window.visiting.as_ref()?.id.clone()));
        Known(
            self.convs
                .iter()
                .map(|c| c.id.clone())
                .chain(visiting)
                .collect(),
            // A search page exists while one is open or was closed last.
            self.search.is_some() || self.search_closed.is_some(),
        )
    }

    /// Records an open of `target`, beside the side list shown (D21). An open search page is
    /// itself the current entry, so Back from `target` returns to it. The conversation a side
    /// list already shows beside it is no step.
    pub(crate) fn record(&mut self, target: NavTarget) {
        let place = self.place(target, self.views.side);
        self.history.push_place(place);
    }

    /// The history entry of `target` beside `side`; a side list keeps the conversation beside it.
    pub(crate) fn place(&self, target: NavTarget, side: Option<ViewKind>) -> Place {
        let mut place = Place::new(target, side);
        if place.is_list() {
            place.beside = self.open.selected.clone();
        }
        place
    }

    /// The place the screen shows with no search over it, for history.
    pub(crate) fn shown_place(&self) -> Place {
        let side = self.views.side;
        let target = match (self.views.shown, &self.open.selected) {
            (Some(kind), _) => NavTarget::View(kind),
            (None, Some(id)) => NavTarget::Conversation(id.clone()),
            (None, None) => NavTarget::View(side.unwrap_or(ViewKind::Home)),
        };
        self.place(target, side)
    }

    /// Whether Back and Forward can go to `place`: it still exists and would change the screen.
    /// A side list whose conversation is gone keeps the one selected now.
    pub(crate) fn reaches(&self, known: &Known, place: &Place) -> bool {
        // A preview you left can be opened again.
        let previewed = matches!(&place.target,
            NavTarget::Conversation(id) if self.previewed.contains(id));
        if !previewed && !known.exists(&place.target) {
            return false;
        }
        let screen = match self.search {
            Some(_) => Place::new(NavTarget::Search, self.views.side),
            None => self.shown_place(),
        };
        let mut place = place.clone();
        if place.beside.as_ref().is_some_and(|id| !known.has(id)) {
            place.beside = self.open.selected.clone();
        }
        !place.looks_like(&screen)
    }

    /// A message arrived live: a DM's preview follows it.
    pub(crate) fn preview_arrived(&mut self, rec: &MessageRecord) {
        let dm = self
            .convs
            .iter()
            .any(|c| c.id == rec.channel && c.kind != ConversationKind::Channel);
        self.views.message_arrived(rec, dm);
    }

    /// Unread for the sidebar: unread and not muted, or mentioned. A closed DM never is.
    pub(crate) fn draws_unread(&self, c: &slack_store::ConversationRecord) -> bool {
        crate::view_sidebar::draws_unread(c.unread, self.is_muted(&c.id), c.mentions)
            && !self.closed_away(&c.id)
    }

    /// The sidebar's top group.
    pub(crate) fn top_items(&self) -> Vec<TopItem> {
        let unread = self.convs.iter().any(|c| self.draws_unread(c));
        let t = self.views.thread_counts;
        let mut items = vec![
            TopItem {
                kind: ViewKind::Unreads,
                title: crate::TopSlot::Unreads.label().into(),
                bold: unread,
                count: 0,
                plain: 0,
            },
            TopItem {
                kind: ViewKind::Threads,
                title: crate::TopSlot::Threads.label().into(),
                bold: t.has_unreads,
                count: t.mention_count,
                plain: 0,
            },
            TopItem {
                kind: ViewKind::Later(LaterTab::InProgress),
                title: crate::TopSlot::Later.label().into(),
                bold: false,
                count: 0,
                plain: 0,
            },
        ];
        let tab = self.views.drafts_tab;
        items.push(TopItem {
            kind: tab.unwrap_or(ViewKind::Drafts(DraftsTab::Drafts)),
            title: crate::TopSlot::Drafts.label().into(),
            bold: false,
            count: 0,
            plain: self.draft_count(),
        });
        items.push(TopItem {
            kind: ViewKind::People,
            title: crate::TopSlot::People.label().into(),
            bold: false,
            count: 0,
            plain: 0,
        });
        items
    }

    /// The shown pane view, built again only when its inputs changed.
    pub(crate) fn view_data(&mut self, tz: chrono_tz::Tz) -> Option<Arc<ViewData>> {
        self.cached_view(0, self.views.shown, tz)
    }

    /// The shown side list, built again only when its inputs changed.
    pub(crate) fn side_data(&mut self, tz: chrono_tz::Tz) -> Option<Arc<ViewData>> {
        self.cached_view(1, self.views.side, tz)
    }

    fn cached_view(
        &mut self,
        slot: usize,
        kind: Option<ViewKind>,
        tz: chrono_tz::Tz,
    ) -> Option<Arc<ViewData>> {
        let Some(kind) = kind else {
            self.views.built[slot] = None;
            return None;
        };
        let dms = if kind == ViewKind::Dms {
            self.dm_keys()
        } else {
            Vec::new()
        };
        let now = crate::saved::now_secs();
        let unread = if kind == ViewKind::Unreads {
            self.unread_group_ids()
        } else {
            Vec::new()
        };
        let unread_empty = (kind == ViewKind::Unreads)
            .then(|| self.unread_empty(&unread))
            .flatten();
        let key = BuildKey {
            generation: self.views.generation,
            kind,
            names: (self.users.generation, self.channel_names.1),
            emoji: self.emoji_gen,
            groups: self.groups_gen,
            self_id: self.self_id.clone(),
            tz,
            dms,
            open: (kind == ViewKind::Dms && self.side_choices.dms_unreads)
                .then(|| self.open.selected.clone())
                .flatten(),
            choices: self.side_choices,
            drafts: if kind == ViewKind::Drafts(DraftsTab::Drafts) {
                self.drafts_key()
            } else {
                Default::default()
            },
            minute: if kind.is_side_list() || kind.is_drafts() {
                now / 60
            } else {
                0
            },
            saved: self.views.saved.generation,
            status: self.status_key(tz),
            display: self.display_gen,
            presence: if kind == ViewKind::People {
                self.presence_gen
            } else {
                0
            },
            unread,
            unread_empty,
        };
        if let Some((k, data)) = &self.views.built[slot]
            && *k == key
        {
            return Some(data.clone());
        }
        let data = Arc::new(self.build_view(kind, now, tz));
        self.views.built[slot] = Some((key, data.clone()));
        Some(data)
    }

    /// The DMs the view lists, newest first.
    fn dm_list(&self) -> Vec<&slack_store::ConversationRecord> {
        let mut dms: Vec<_> = self
            .convs
            .iter()
            .filter(|c| c.kind != ConversationKind::Channel && !self.closed.contains(&c.id))
            .collect();
        dms.sort_by_key(|c| std::cmp::Reverse(c.latest_ts.as_deref().map(ts_num)));
        dms
    }

    fn dm_keys(&self) -> Vec<DmKey> {
        self.dm_list()
            .into_iter()
            .map(|c| {
                (
                    c.id.clone(),
                    self.draws_unread(c),
                    c.mentions,
                    c.latest_ts.clone(),
                    self.peer_presence(c),
                )
            })
            .collect()
    }

    fn peer_presence(&self, c: &slack_store::ConversationRecord) -> Option<Presence> {
        let peer = c
            .dm_peer
            .as_deref()
            .filter(|_| c.kind == ConversationKind::Im)?;
        self.presence.get(peer).copied()
    }

    fn build_view(&mut self, kind: ViewKind, now: i64, tz: chrono_tz::Tz) -> ViewData {
        let (state, body) = match kind {
            ViewKind::Unreads => {
                let groups = self.unread_rows(tz);
                let shown: Vec<String> = groups.iter().map(|g| g.channel.clone()).collect();
                let list = UnreadList {
                    empty: self.unread_empty(&shown),
                    sort: self.side_choices.unread_sort,
                    filter: self.side_choices.unread_filter,
                    groups,
                };
                (ViewStatus::Ready, ViewBody::Unreads(list))
            }
            ViewKind::Threads => (
                self.views.threads.state.clone(),
                ViewBody::Threads(self.thread_rows(tz)),
            ),
            ViewKind::Dms => (ViewStatus::Ready, ViewBody::Dms(self.dm_rows(now, tz))),
            ViewKind::Activity(f) => (
                self.activity_state(f),
                ViewBody::Activity(self.activity_rows(f, now, tz)),
            ),
            ViewKind::Later(tab) => (
                self.views.saved.tab(tab).state.clone(),
                ViewBody::Later(self.later_rows(tab, now, tz)),
            ),
            ViewKind::Files => (
                self.views.files.state.clone(),
                ViewBody::Files(self.file_rows(tz)),
            ),
            ViewKind::Scheduled => {
                let v = self.scheduled_view(now, tz);
                (v.status.clone(), ViewBody::Scheduled(v))
            }
            ViewKind::People => {
                let (status, v) = self.people_view();
                (status, ViewBody::People(v))
            }
            ViewKind::Drafts(DraftsTab::Drafts) => (
                ViewStatus::Ready,
                ViewBody::Drafts(self.draft_rows(now, tz)),
            ),
            ViewKind::Drafts(DraftsTab::Sent) => (
                self.views.sent.state.clone(),
                ViewBody::Sent(self.sent_list(tz)),
            ),
            ViewKind::Home => (ViewStatus::Loading, ViewBody::None),
        };
        ViewData { kind, state, body }
    }

    /// The Unreads groups whose conversation is still unread, in order. One read since (mark
    /// read here or elsewhere, leave, mute) leaves; an undo brings it back.
    fn unread_group_ids(&self) -> Vec<String> {
        let unread: std::collections::HashSet<&str> = self
            .convs
            .iter()
            .filter(|c| self.draws_unread(c))
            .map(|c| c.id.as_str())
            .collect();
        self.views
            .unreads
            .iter()
            .filter(|g| unread.contains(g.channel.as_str()))
            .map(|g| g.channel.clone())
            .collect()
    }

    pub(crate) fn row_parts(&self, tz: chrono_tz::Tz) -> RowKey {
        RowKey {
            names: (self.users.generation, self.channel_names.1),
            emoji: self.emoji_gen,
            groups: self.groups_gen,
            self_id: self.self_id.clone(),
            tz,
            saved: self.views.saved.generation,
            status: self.status_key(tz),
            pins: self.pins.generation,
            keywords: self.notify.keywords.clone(),
            display: self.display_gen,
            hidden_files: self.hidden_files.generation,
        }
    }

    fn unread_rows(&mut self, tz: chrono_tz::Tz) -> Vec<UnreadGroup> {
        let key = self.row_parts(tz);
        let names = Names::new(
            &self.users,
            &self.convs,
            &self.groups,
            &self.emoji,
            self.self_id.as_deref(),
            self.display,
        );
        let ctx = RowContext {
            self_id: self.self_id.as_deref(),
            read_cursor: None,
            saved: Some(self.views.saved.open()),
            uses: None,
            texts: None,
            hidden_files: Some(&self.hidden_files),
        };
        let unread: std::collections::HashSet<String> =
            self.unread_group_ids().into_iter().collect();
        self.views
            .unreads
            .iter_mut()
            .filter(|g| unread.contains(&g.channel))
            .filter_map(|g| {
                let conv = self.convs.iter().find(|c| c.id == g.channel)?;
                let row = channel_row(conv, &names);
                Some(UnreadGroup {
                    channel: g.channel.clone(),
                    title: title(&row),
                    kind: g.kind,
                    avatar: row.avatar,
                    mentions: g.mentions,
                    state: g.state.clone(),
                    more: g.more,
                    rows: g.msgs.rows(&[], &names, key.clone(), ctx),
                })
            })
            .collect()
    }

    fn thread_rows(&mut self, tz: chrono_tz::Tz) -> ThreadList {
        let key = self.row_parts(tz);
        let names = Names::new(
            &self.users,
            &self.convs,
            &self.groups,
            &self.emoji,
            self.self_id.as_deref(),
            self.display,
        );
        let ctx = RowContext {
            self_id: self.self_id.as_deref(),
            read_cursor: None,
            saved: Some(self.views.saved.open()),
            uses: None,
            texts: None,
            hidden_files: Some(&self.hidden_files),
        };
        let convs = &self.convs;
        let t = &mut self.views.threads;
        let items = t
            .items
            .iter_mut()
            .filter_map(|e| {
                let mut rows = e.msgs.rows(&[], &names, key.clone(), ctx).into_iter();
                let root = rows.next()?;
                let row = convs
                    .iter()
                    .find(|c| c.id == e.channel)
                    .map(|c| channel_row(c, &names));
                let title = row.as_ref().map(title).unwrap_or_default();
                Some(ThreadItem {
                    channel: e.channel.clone(),
                    thread_ts: e.root_ts.clone(),
                    title,
                    kind: row.as_ref().map_or(ChannelKind::Channel, |r| r.kind),
                    avatar: row.and_then(|r| r.avatar),
                    root,
                    replies: rows.collect(),
                    unread: e.unread,
                })
            })
            .collect();
        ThreadList {
            items,
            has_more: t.has_more,
            loading_more: t.loading_more,
        }
    }

    fn dm_rows(&self, now: i64, tz: chrono_tz::Tz) -> DmList {
        let names = Names::new(
            &self.users,
            &self.convs,
            &self.groups,
            &self.emoji,
            self.self_id.as_deref(),
            self.display,
        );
        let me = self.self_id.as_deref();
        let unreads = self.side_choices.dms_unreads;
        let rows = self
            .dm_list()
            .into_iter()
            .map(|c| {
                let row = channel_row(c, &names);
                let preview = self
                    .views
                    .previews
                    .get(&c.id)
                    .map_or_else(String::new, |m| {
                        let yours = me.is_some() && m.user.as_deref() == me;
                        let text = plain(&m.text, &names);
                        if !text.is_empty() {
                            // A `/me` names its sender, you too.
                            let subtype = m.subtype.as_deref();
                            if is_me(subtype) {
                                return truncate(&attributed(&sender(m, &names), &text, subtype));
                            }
                            let text = truncate(&text);
                            return match yours {
                                true => format!("You: {text}"),
                                false => text,
                            };
                        }
                        let stands = stand_in(m, &names, &self.hidden_files.deleted);
                        truncate(&stands.map_or_else(String::new, |s| match yours {
                            true => StandIn::yours(s),
                            false => s.line(),
                        }))
                    });
                let mut known = vec![row.name.clone()];
                for id in c.dm_peer.iter().chain(&c.mpim_members) {
                    known.extend(names.user(id));
                    known.extend(names.aliases(id));
                }
                DmRow {
                    id: c.id.clone(),
                    names: known,
                    out_of_sight: unreads
                        && !self.draws_unread(c)
                        && self.open.selected.as_deref() != Some(&c.id),
                    name: row.name,
                    kind: row.kind,
                    avatar: row.avatar,
                    member_count: row.member_count,
                    presence: self.peer_presence(c),
                    status: row.status,
                    unread: c.unread && !self.is_muted(&c.id),
                    mentions: c.mentions,
                    preview,
                    time_label: c.latest_ts.as_deref().map_or_else(String::new, |ts| {
                        dm_time_label(ts, now, tz, self.display.clock)
                    }),
                    latest_ts: c.latest_ts.clone(),
                }
            })
            .collect();
        DmList { rows, unreads }
    }
}

/// The DMs view's time of a message at `ts`, seen at `now` (unix seconds) in `tz`.
pub(crate) fn dm_time_label(ts: &str, now: i64, tz: chrono_tz::Tz, clock: HourClock) -> String {
    use chrono::{TimeZone, Timelike};
    let at = |secs: i64| tz.timestamp_opt(secs, 0).single();
    let (Some(then), Some(today)) = (at(ts_num(ts).0), at(now)) else {
        return String::new();
    };
    match (today.date_naive() - then.date_naive()).num_days() {
        ..=0 => clock.padded(then.hour(), then.minute()),
        1 => "Yesterday".to_string(),
        2..=6 => then.format("%A").to_string(),
        _ => crate::day_chip::short_date_from(then.date_naive(), today.date_naive()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dm_time_label_cases() {
        let tz = chrono_tz::Tz::UTC;
        // Saturday 19 Dec 2026, 12:00.
        let now = 1_797_681_600;
        let ago = |secs: i64| format!("{}.000100", now - secs);
        assert_eq!(
            dm_time_label(&ago(90 * 60), now, tz, HourClock::TwentyFour),
            "10:30"
        );
        assert_eq!(
            dm_time_label(&ago(13 * 3600), now, tz, HourClock::TwentyFour),
            "Yesterday"
        );
        assert_eq!(
            dm_time_label(&ago(3 * 86_400), now, tz, HourClock::TwentyFour),
            "Wednesday"
        );
        assert_eq!(
            dm_time_label(&ago(20 * 86_400), now, tz, HourClock::TwentyFour),
            "Nov 29"
        );
        assert_eq!(
            dm_time_label(&ago(400 * 86_400), now, tz, HourClock::TwentyFour),
            "Nov 14, 2025"
        );
        assert_eq!(
            dm_time_label(&ago(90 * 60), now, tz, HourClock::Twelve),
            "10:30 AM"
        );
    }
}
