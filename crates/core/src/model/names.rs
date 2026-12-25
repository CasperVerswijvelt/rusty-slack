//! Name lookup from the model.

use super::Users;
use crate::custom_emoji::{CustomEmoji, CustomTarget};
use crate::display::{Display, HourClock, NameForm};
use crate::mrkdwn::{ANY_USER, NameLookup, UserMark, user_mark};
use crate::pins::Pins;
use slack_store::{ConversationKind, ConversationRecord, UserRecord};
use std::cell::RefCell;
use std::collections::HashMap;

/// Names from cached users and conversations. A user shows by [`NameForm`]; `None` when
/// nothing is known.
pub(crate) struct Names<'a> {
    users: &'a Users,
    convs: &'a [ConversationRecord],
    groups: &'a [slack_api::UserGroup],
    channels: HashMap<&'a str, &'a str>,
    emoji: &'a CustomEmoji,
    me: Option<&'a str>,
    pins: Option<&'a Pins>,
    display: Display,
    /// Who was asked about since [`NameLookup::noting`] began; `None` outside it.
    asked: RefCell<Option<Vec<UserMark>>>,
}

impl<'a> Names<'a> {
    /// The status of `u`, loaded or not, as you see it now: only its end depends on your zone.
    pub(crate) fn status_of(&self, u: &UserRecord) -> Option<crate::StatusChip> {
        let fallback = self.users.tz.unwrap_or(chrono_tz::Tz::UTC);
        let ends = u.status_expiration.is_some_and(|e| e > 0);
        let me = self.me.filter(|_| ends).and_then(|me| self.get(me));
        let tz = me.map_or(fallback, |me| crate::status::user_tz(me, fallback));
        let now = crate::saved::now_secs();
        crate::status::chip(u, now, tz, self.display.clock, |n| self.emoji.resolve(n))
    }

    pub fn new(
        users: &'a Users,
        convs: &'a [ConversationRecord],
        groups: &'a [slack_api::UserGroup],
        emoji: &'a CustomEmoji,
        me: Option<&'a str>,
        display: Display,
    ) -> Self {
        let channels = convs
            .iter()
            .filter(|c| !c.name.is_empty())
            .map(|c| (c.id.as_str(), c.name.as_str()))
            .collect();
        Self {
            users,
            convs,
            groups,
            channels,
            emoji,
            me,
            pins: None,
            display,
            asked: RefCell::default(),
        }
    }

    /// User `id`. Every answer about a user comes through here, so what shows them is known.
    fn get(&self, id: &str) -> Option<&'a UserRecord> {
        self.note(user_mark(id));
        self.users.get(id)
    }

    fn note(&self, mark: UserMark) {
        if let Some(asked) = &mut *self.asked.borrow_mut() {
            asked.push(mark);
        }
    }

    /// Which name people are called by.
    pub fn form(&self) -> NameForm {
        self.display.names
    }

    /// Rows then say who pinned a message.
    pub fn with_pins(mut self, pins: &'a Pins) -> Self {
        self.pins = Some(pins);
        self
    }
}

impl NameLookup for Names<'_> {
    fn noting<R>(&self, build: impl FnOnce() -> R) -> (R, Option<Box<[UserMark]>>) {
        self.asked.replace(Some(Vec::new()));
        let built = build();
        let mut asked = self.asked.take().unwrap_or_default();
        asked.sort_unstable();
        asked.dedup();
        (built, Some(asked.into()))
    }
    fn changed_since(&self, generation: u64) -> Option<Vec<UserMark>> {
        let ids = self.users.changed_since(generation)?;
        Some(ids.into_iter().map(user_mark).chain([ANY_USER]).collect())
    }
    fn clock(&self) -> HourClock {
        self.display.clock
    }
    fn group(&self, id: &str) -> Option<(String, bool)> {
        let g = self
            .groups
            .iter()
            .find(|g| g.id == id && !g.handle.is_empty())?;
        let mine = self.me.is_some_and(|me| g.users.iter().any(|u| u == me));
        Some((g.handle.clone(), mine))
    }
    fn me(&self) -> Option<&str> {
        self.me
    }
    fn user(&self, id: &str) -> Option<String> {
        let name = self.display.names.of(self.get(id)?);
        Some(name.to_string()).filter(|s| !s.is_empty())
    }
    fn channel(&self, id: &str) -> Option<String> {
        self.channels.get(id).map(|s| s.to_string())
    }
    fn conversation(&self, id: &str) -> Option<String> {
        let c = self.convs.iter().find(|c| c.id == id);
        let peers = |c: &ConversationRecord| c.dm_peer.is_some() || !c.mpim_members.is_empty();
        if c.is_none_or(|c| c.kind != ConversationKind::Channel && !peers(c)) {
            // Whose it is can come later, with a user not known by now.
            self.note(ANY_USER);
        }
        Some(crate::view::conversation_name(c?, self)).filter(|n| !n.is_empty())
    }
    fn second_name(&self, id: &str) -> Option<String> {
        let u = self.get(id)?;
        let second = crate::display::second_name(u, self.display.names.of(u));
        Some(second.to_string()).filter(|s| !s.is_empty())
    }
    fn search_name(&self, id: &str) -> Option<String> {
        // Another user taking the name changes it too.
        self.note(ANY_USER);
        self.users.search_name(id, self.display.names)
    }
    fn aliases(&self, id: &str) -> Vec<String> {
        let Some(u) = self.get(id) else {
            return Vec::new();
        };
        let shown = self.display.names.of(u);
        [&u.display_name, &u.real_name, &u.name]
            .into_iter()
            .filter(|n| !n.is_empty() && *n != shown)
            .cloned()
            .collect()
    }
    fn avatar(&self, id: &str) -> Option<String> {
        self.get(id)?.avatar_url.clone()
    }
    fn is_bot(&self, id: &str) -> bool {
        self.get(id).is_some_and(|u| u.is_bot)
    }
    fn status(&self, id: &str) -> Option<crate::StatusChip> {
        self.status_of(self.get(id)?)
    }
    fn custom_emoji(&self, name: &str) -> Option<CustomTarget> {
        self.emoji.resolve(name)
    }
    fn pinner(&self, channel: &str, ts: &str) -> Option<String> {
        self.pins?.pinner(channel, ts).map(str::to_string)
    }
}
