//! `Model` methods: a channel archived, opened again, made private or deleted. Reads that began
//! before such a change are told by the clock of [`Model::changes`], as joins and leaves are.

use super::*;
use crate::conversation_window::window_parts;
use slack_api::{ChannelInfo, Conversation};

/// What a change since the start made of a channel, each with the time
/// ([`LocalChanges::now`]) of that change: a read begun before it is older.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Settled {
    pub archived: Option<(u64, bool)>,
    /// `u64::MAX` while our change is unanswered.
    pub private: Option<(u64, bool)>,
    pub renamed: Option<u64>,
    /// No list has it any more ([`Model::forget_channel`]).
    pub gone: Option<u64>,
}

impl OpenConv {
    /// It stays open, without its row.
    fn visit(&mut self, row: ConversationRecord) {
        self.window.visiting = Some(ConversationRecord {
            unread: false,
            mentions: 0,
            ..row
        });
    }
}

impl Model {
    /// Whether `channel` is archived by a change newer than a read begun at `since`.
    pub(crate) fn archived_since(&self, channel: &str, since: u64) -> Option<bool> {
        let (at, archived) = self.details.settled.get(channel)?.archived?;
        (at > since).then_some(archived)
    }

    /// Whether `channel` is private by a change newer than a read begun at `since`.
    pub(crate) fn private_since(&self, channel: &str, since: u64) -> Option<bool> {
        let (at, private) = self.details.settled.get(channel)?.private?;
        (at > since).then_some(private)
    }

    /// Whether `channel` was renamed after a read begun at `since`.
    pub(crate) fn renamed_since(&self, channel: &str, since: u64) -> bool {
        let renamed = self.details.settled.get(channel).and_then(|s| s.renamed);
        renamed.is_some_and(|at| at > since)
    }

    /// A read begun at `since` says whether `channel` is archived and private: it replaces an
    /// older change kept here, also in the browser's lists. A newer change stands.
    pub(crate) fn settle_read(&mut self, channel: &str, archived: bool, private: bool, since: u64) {
        let Some(settled) = self.details.settled.get_mut(channel) else {
            return;
        };
        let reads = [
            (&mut settled.archived, archived),
            (&mut settled.private, private),
        ];
        let mut changed = false;
        for (known, read) in reads {
            if let Some((at, value)) = known
                && *at <= since
                && *value != read
            {
                (*at, *value) = (since, read);
                changed = true;
            }
        }
        if changed {
            self.list_channel(channel);
        }
    }

    /// Slack's answer on the rights was for the other state: it is asked again.
    pub(crate) fn settle_archived(&mut self, channel: &str, archived: bool) {
        let at = Some((self.changes.now(), archived));
        let settled = self.details.settled.entry(channel.into()).or_default();
        settled.archived = at;
        if let Some(f) = self.details.facts.get_mut(channel)
            && f.archived != archived
        {
            f.archived = archived;
            f.slack = None;
        }
        if !archived {
            self.details.archived_infos.remove(channel);
        }
        self.list_channel(channel);
    }

    /// Channel `id` as the lists know it: you are not in it, or it is archived.
    pub(crate) fn listed_channel(&self, id: &str) -> Option<&ChannelInfo> {
        let listed = self.channels.find(id);
        listed.or_else(|| self.details.archived_infos.get(id))
    }

    /// You joined `channel`, so it is there and not archived, whatever was known.
    pub(super) fn opened_by_join(&mut self, channel: &str) {
        let settled = self.details.settled.get_mut(channel);
        let archived = settled.is_some_and(|s| {
            s.gone = None;
            matches!(s.archived, Some((_, true)))
        });
        if archived
            || (self.details.facts.get(channel)).is_some_and(|f| f.archived)
            || self.channels.find(channel).is_some_and(|c| c.is_archived)
        {
            self.settle_archived(channel, false);
        }
    }

    /// `channel` was deleted, or it is a private one you are out of: no list has it.
    pub(crate) fn forget_channel(&mut self, channel: &str) {
        self.channels.forget(channel);
        self.details.archived_infos.remove(channel);
        let settled = Settled {
            gone: Some(self.changes.now()),
            ..Settled::default()
        };
        self.details.settled.insert(channel.into(), settled);
    }

    /// `channel` was archived: its row goes. Open in the main window, it stays readable as a
    /// visited one.
    pub(crate) fn archived(&mut self, channel: &str) {
        self.settle_archived(channel, true);
        if let Some(mut info) = self.channel_info(channel) {
            info.is_archived = true;
            self.details.archived_infos.insert(channel.into(), info);
        }
        let at = self.convs.iter().position(|c| c.id == channel);
        let row = at.map(|at| self.convs.remove(at));
        self.changes.heard_member(channel, false);
        self.drop_mark(channel);
        self.drop_windows_of(channel);
        if self.open.selected.as_deref() == Some(channel) {
            (self.details.facts.entry(channel.into()).or_default()).archived = true;
            if let Some(row) = row {
                self.open.visit(row);
            }
            return;
        }
        self.details.close_for(channel);
        if self
            .open
            .thread
            .as_ref()
            .is_some_and(|t| t.channel == channel)
        {
            self.open.thread = None;
        }
    }

    /// `at` is `u64::MAX` for a change Slack has not taken yet.
    pub(crate) fn settle_private(&mut self, channel: &str, private: bool, at: u64) {
        let settled = self.details.settled.entry(channel.into()).or_default();
        settled.private = Some((at, private));
        if let Some(f) = self.details.facts.get_mut(channel) {
            f.private = private;
        }
        for c in self.convs.iter_mut().filter(|c| c.id == channel) {
            c.is_private = private;
        }
        for v in self.visited_mut(channel) {
            v.is_private = private;
        }
        self.list_channel(channel);
    }

    /// Puts `channel` where it belongs in the browser's loaded lists.
    pub(crate) fn list_channel(&mut self, channel: &str) {
        let known = self.channels.find(channel).cloned();
        let Some(mut info) = known.or_else(|| self.channel_info(channel)) else {
            return;
        };
        let settled = self.details.settled.get(channel);
        let settled = settled.copied().unwrap_or_default();
        if let Some((_, archived)) = settled.archived {
            info.is_archived = archived;
        }
        if let Some((_, private)) = settled.private {
            info.is_private = private;
        }
        self.channels.place(info);
    }

    /// The lists as loaded since `since`, with the changes made meanwhile.
    pub(crate) fn relist(&mut self, since: u64) {
        let newer = |s: &Settled| {
            [s.archived, s.private]
                .iter()
                .flatten()
                .any(|c| c.0 > since)
        };
        let gone = |s: &Settled| s.gone.is_some_and(|at| at > since);
        let settled = self.details.settled.iter();
        let changed: Vec<(String, bool)> = settled
            .filter(|(_, s)| newer(s) || gone(s))
            .map(|(id, s)| (id.clone(), gone(s)))
            .collect();
        for (id, gone) in changed {
            match gone {
                true => self.channels.forget(&id),
                false => self.list_channel(&id),
            }
        }
    }

    /// Channel `id` as the browser lists it, from its record and what is known of it.
    pub(crate) fn channel_info(&self, id: &str) -> Option<ChannelInfo> {
        let c = self.details_conv(id)?;
        if c.kind != ConversationKind::Channel {
            return None;
        }
        let f = self.details.facts.get(id);
        let text = |s: &String| Some(s.clone()).filter(|s| !s.is_empty());
        Some(ChannelInfo {
            id: id.into(),
            name: c.name.clone(),
            is_private: c.is_private,
            is_archived: f.is_some_and(|f| f.archived),
            is_member: self.convs.iter().any(|c| c.id == id),
            num_members: f.map(|f| f.count).filter(|n| *n > 0),
            topic: f.and_then(|f| text(&f.topic)),
            purpose: f.and_then(|f| text(&f.purpose)),
            created: f.and_then(|f| f.created),
        })
    }

    /// A sync begun at `since` read `boot` and will show `convs`: what is archived now, and an
    /// open channel that loses its row stays open: that one's id. Called before `convs` is applied.
    pub(crate) fn take_archived(
        &mut self,
        convs: &[ConversationRecord],
        boot: &[Conversation],
        since: u64,
    ) -> Option<String> {
        for c in boot {
            // Joined since: not archived any more, also when no archive was known here.
            let joined = self.changes.member_since(&c.id, since) == Some(true);
            let read = c.is_archived && !joined;
            self.settle_read(&c.id, read, c.is_private, since);
            let archived = self.archived_since(&c.id, since).unwrap_or(read);
            if let Some(f) = self.details.facts.get_mut(&c.id)
                && f.archived != archived
            {
                f.archived = archived;
                f.slack = None;
            }
            if archived {
                let info = ChannelInfo {
                    id: c.id.clone(),
                    name: c.name.clone(),
                    is_private: c.is_private,
                    is_archived: true,
                    is_member: c.is_member,
                    num_members: None,
                    topic: None,
                    purpose: None,
                    created: None,
                };
                self.details.archived_infos.insert(c.id.clone(), info);
            } else {
                self.details.archived_infos.remove(&c.id);
            }
        }
        // The window of a channel closes with its row. That of a DM stays: it was only closed on
        // another device, or opened here since the sync began.
        let lost = |c: &&ConversationRecord| {
            let windowed = self.extra.keys().any(|key| window_parts(key).0 == c.id);
            windowed && !convs.iter().any(|new| new.id == c.id)
        };
        let lost: Vec<_> = self.convs.iter().filter(lost).cloned().collect();
        for row in lost {
            if row.kind == ConversationKind::Channel {
                self.drop_windows_of(&row.id);
            } else {
                for (key, conv) in &mut self.extra {
                    if window_parts(key).0 == row.id {
                        conv.visit(row.clone());
                    }
                }
            }
        }
        let open = self.open.selected.clone()?;
        let row = self.convs.iter().find(|c| c.id == open);
        let row = row.filter(|c| c.kind == ConversationKind::Channel)?.clone();
        if convs.iter().any(|c| c.id == open) {
            return None;
        }
        self.open.visit(row);
        let read = boot.iter().any(|c| c.id == open && c.is_archived);
        let archived = self.archived_since(&open, since).unwrap_or(read);
        let f = self.details.facts.entry(open.clone()).or_default();
        match archived {
            true => f.archived = true,
            // Left or gone: asked again.
            false => f.member = None,
        }
        Some(open)
    }
}
