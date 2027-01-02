//! The view of one open conversation, in the steps the borrows allow: what changes the model
//! ([`Model::conv_first`]), then its names, its rows, and the rest beside them.

use super::*;
use crate::autocomplete::AcData;
use crate::view::{MessageRow, SidebarSection};
use crate::{ChannelFilesView, ConvView};

/// What the view of every open conversation is built from.
pub(super) struct Shared<'a> {
    pub names: &'a Names<'a>,
    pub sections: &'a [SidebarSection],
    /// The other person of each DM, by conversation.
    pub peers: &'a HashMap<&'a str, &'a str>,
    pub now: i64,
    pub tz: chrono_tz::Tz,
    pub self_tz: chrono_tz::Tz,
}

/// What the rows of every open conversation are built from.
pub(super) struct RowParts<'a> {
    pub names: &'a Names<'a>,
    pub local: &'a [Local],
    pub pins: &'a Pins,
    pub key: RowKey,
    /// Without a read cursor.
    pub ctx: RowContext<'a>,
    pub tz: chrono_tz::Tz,
}

pub(super) struct First {
    files: Option<Arc<ChannelFilesView>>,
    autocomplete: Arc<AcData>,
    bookmarks: Arc<Vec<crate::bookmarks::BookmarkRow>>,
}

/// How an open conversation and its thread are named.
pub(super) struct Head {
    title: String,
    thread_title: String,
    broadcast: (String, Option<String>),
    thread_bar: Option<crate::ComposerBar>,
}

pub(super) struct Rows {
    messages: Vec<Arc<MessageRow>>,
    last_own_ts: Option<String>,
    thread: Option<ThreadView>,
    pins: Option<PinsView>,
}

impl Head {
    /// Builds only the rows that changed since the last call.
    pub fn rows(&self, open: &mut OpenConv, p: &RowParts) -> Rows {
        let selected = open.selected.as_deref();
        // A window that misses the latest messages has no newest message of yours to edit.
        let last_own_ts = (!open.window.newer)
            .then(|| last_own(&open.messages, p.ctx.self_id))
            .flatten();
        let local = selected.map_or_else(Vec::new, |id| local_rows(p.local, id, None));
        let ctx = RowContext {
            read_cursor: open.divider_cursor.as_deref(),
            ..p.ctx
        };
        let messages =
            (open.messages).channel_rows(&local, p.names, p.key.clone(), ctx, &self.title);
        let thread = open.thread.as_mut().map(|t| {
            let local = local_rows(p.local, &t.channel, Some(&t.root_ts));
            ThreadView {
                composer_bar: self.thread_bar.clone(),
                channel: t.channel.clone(),
                root_ts: t.root_ts.clone(),
                title: self.thread_title.clone(),
                // No "New" divider in a thread.
                rows: t.messages.rows(&local, p.names, p.key.clone(), p.ctx),
                broadcast_label: self.broadcast.0.clone(),
                broadcast_target: self.broadcast.1.clone(),
                last_own_ts: last_own(&t.messages, p.ctx.self_id),
                latest_ts: t.complete.then(|| newest_said(&t.messages)).flatten(),
                pill: t.counted.publish(None, false),
            }
        });
        let pins = selected.filter(|c| p.pins.shown(c)).map(|c| {
            let ctx = RowContext {
                uses: None,
                texts: None,
                ..p.ctx
            };
            open.pin_rows.start(&p.key, p.names);
            let rows = (p.pins.items(c).iter())
                .filter_map(|item| {
                    // The loaded copy is the newest.
                    let loaded = open.messages.iter().find(|m| m.ts == item.ts);
                    let rec = loaded.or(item.rec.as_ref())?;
                    let id = (c.to_string(), item.ts.clone());
                    Some(open.pin_rows.row(id, rec, p.names, p.tz, ctx))
                })
                .collect();
            open.pin_rows.finish();
            PinsView {
                channel: c.to_string(),
                rows,
                status: p.pins.status(c),
            }
        });
        Rows {
            messages,
            last_own_ts,
            thread,
            pins,
        }
    }
}

impl Model {
    pub(super) fn conv_first(&mut self, tz: chrono_tz::Tz) -> First {
        First {
            files: self.channel_files_view(tz),
            autocomplete: self.ac_data(),
            bookmarks: match self.open.selected.as_deref() {
                Some(c) => (self.bookmarks).rows(c, self.emoji_gen, |n| self.emoji.resolve(n)),
                None => Arc::default(),
            },
        }
    }

    pub(super) fn conv_head(&self, s: &Shared) -> Head {
        // The open conversation when the sidebar lacks it.
        let visiting = self.open.window.visiting.as_ref().map(|v| {
            let mut r = channel_row(v, s.names);
            self.mark_general(&mut r);
            r
        });
        let row = |id: &str| -> Option<&ChannelRow> {
            let listed = s.sections.iter().flat_map(|s| &s.rows);
            listed.chain(&visiting).find(|r| r.id == id)
        };
        // A window of its own shows what the sidebar hides (a closed DM) too.
        let hidden = (self.open.selected.as_ref())
            .filter(|id| self.open.is_extra() && row(id).is_none())
            .and_then(|id| self.convs.iter().find(|c| c.id == *id))
            .map(|c| channel_row(c, s.names));
        let row = |id: &str| row(id).or(hidden.as_ref().filter(|r| r.id == id));
        let selected = self.open.selected.as_deref().and_then(row);
        let thread = self.open.thread.as_ref();
        let thread_row = thread.and_then(|t| row(&t.channel));
        Head {
            title: selected.map(title).unwrap_or_default(),
            thread_title: thread_row.map(title).unwrap_or_default(),
            broadcast: thread_row.map(broadcast_label).unwrap_or_default(),
            thread_bar: thread.and_then(|t| self.composer_bar(&t.channel)),
        }
    }

    pub(super) fn conv_view(&self, s: &Shared, head: Head, rows: Rows, first: First) -> ConvView {
        let open = &self.open;
        let selected = open.selected.as_deref();
        let listed = selected.and_then(|id| self.convs.iter().find(|c| c.id == id));
        let cursor = listed.or(open.window.visiting.as_ref());
        let cursor = cursor.and_then(|c| c.last_read.as_deref());
        let title = head.title;
        let facts = selected.and_then(|c| self.details.facts.get(c));
        let peer = selected.and_then(|id| s.peers.get(id).copied());
        ConvView {
            channel_tab: open.channel_files.tab,
            tabs: (selected.and_then(|c| self.tab_layouts.get(c)))
                .copied()
                .unwrap_or_default(),
            absent_invite: open.invite.clone(),
            channel_files: first.files,
            selected: open.selected.clone(),
            messages: rows.messages,
            has_older: self.has_older(),
            older: crate::PageState {
                loading: open.older.loading,
                failed: open.older.failed,
                answered: open.older.answered,
            },
            last_own_ts: rows.last_own_ts,
            latest_known: open.window.latest_known,
            // Offline or after an error nothing may ever answer, so there is no wait to show.
            history_pending: self.status == Status::Ready
                && selected.is_some()
                && !open.window.latest_known
                && !open.window.history_failed
                && !(open.window.active && !open.window.loading),
            latest_ts: (open.window.latest_known)
                .then(|| newest_said(&open.messages))
                .flatten(),
            composer_placeholder: match title.as_str() {
                "" => String::new(),
                title => format!("Message {title}"),
            },
            pane_label: match title.as_str() {
                "" => "Messages".into(),
                title => title.into(),
            },
            channel_title: title,
            thread: rows.thread,
            thread_window: open.only_thread.is_some(),
            selected_peer: peer.map(str::to_string),
            selected_presence: peer.and_then(|p| self.presence.get(p)).copied(),
            has_newer: open.window.newer,
            pill: open.counted.publish(cursor, open.window.newer),
            newer: crate::PageState {
                loading: open.window.newer && open.window.loading,
                failed: open.window.newer_failed,
                answered: open.window.newer_answered,
            },
            highlight: open.window.highlight.clone(),
            thread_highlight: open.window.thread_highlight.clone(),
            highlight_seq: open.jump_seq,
            day_scroll: open.window.scroll.clone(),
            unread_bar: self.unread_bar(),
            rows_asked: open.missed.as_ref().map(|m| m.ask),
            channel_created: facts.and_then(|f| f.created),
            composer_bar: selected.and_then(|c| self.composer_bar(c)),
            pins: rows.pins,
            bookmarks: first.bookmarks,
            autocomplete: first.autocomplete,
            scheduled_in_channel: selected.map_or(0, |c| self.scheduled_in(c)),
            // The selected conversation's, and those of the thread with a card's box.
            ephemerals: (self.slash.rows.iter())
                .filter(|r| {
                    let in_card = |(channel, root): (&str, &str)| {
                        r.rec.channel == channel && r.rec.thread_ts.as_deref() == Some(root)
                    };
                    selected == Some(r.rec.channel.as_str())
                        || self.views.card().is_some_and(in_card)
                })
                .map(|r| r.row(&self.slash.bots, s.names, s.tz))
                .collect(),
            channel_topic: self.channel_topic(),
            selected_kind: self.selected_kind(),
            header_people: self.header_people(),
            bell: selected.map(|c| self.bell(c, s.now, s.tz)),
            dm_notice: self.dm_notice(s.names, s.now, s.self_tz),
        }
    }
}
