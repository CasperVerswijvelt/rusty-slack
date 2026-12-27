//! Your changes to one thing (a pin, a topic, a reaction), sent one call at a time: what Slack
//! last confirmed, the call on its way and your last wish. Whatever order answers and events come
//! in, the end is what Slack last took. The calls are made in `sync/in_turn.rs`.

use crate::custom_emoji::CustomEmoji;
use crate::pins::{Pin, set_pinned};
use crate::sync::{remove_attachment, spelled, toggle};
use slack_store::{AttachmentRecord, MessageRecord, ReactionRecord};
use std::collections::HashMap;
use std::hash::Hash;

/// A state you can wish for. One made of parts says how the parts of two changes go together.
pub(crate) trait Wish: Clone + PartialEq {
    /// `theirs` with your change from `base` to `mine`.
    fn merge(base: &Self, mine: &Self, theirs: &Self) -> Self {
        if mine == base { theirs } else { mine }.clone()
    }

    /// `wish` after an event from before your change replaced `old` by `new`.
    fn rebase(_old: &Self, wish: &Self, _new: &Self) -> Self {
        wish.clone()
    }

    /// What one call makes of `self` on the way to `wish`; `self` when no call helps.
    fn step(&self, wish: &Self) -> Self {
        wish.clone()
    }
}

impl Wish for bool {}

#[cfg_attr(test, derive(Clone))]
struct Sent<V> {
    from: V,
    to: V,
    /// An event showed it: Slack took it, and later events are newer.
    landed: bool,
}

#[cfg_attr(test, derive(Clone))]
struct Turn<V> {
    confirmed: V,
    wish: V,
    sent: Option<Sent<V>>,
}

/// How a call ended.
pub(crate) enum Answer<V> {
    Taken,
    Refused,
    /// The answer was lost; Slack was read after it.
    Read(V),
    /// The answer was lost and Slack could not be read: it counts as taken.
    Unknown,
}

#[derive(Debug, PartialEq)]
pub(crate) enum Next<V> {
    Call {
        from: V,
        to: V,
    },
    /// Slack has this, and nothing is left to send.
    Done(V),
}

#[cfg_attr(test, derive(Clone))]
pub(crate) struct InTurn<K, V>(HashMap<K, Turn<V>>);

impl<K, V> Default for InTurn<K, V> {
    fn default() -> Self {
        Self(HashMap::new())
    }
}

impl<K: Eq + Hash, V: Wish> InTurn<K, V> {
    /// You want `wish`; `before` is what showed. True when no sender runs for `key` yet.
    pub fn wish(&mut self, key: K, before: V, wish: V) -> bool {
        if let Some(turn) = self.0.get_mut(&key) {
            turn.wish = wish;
            return false;
        }
        let turn = Turn {
            confirmed: before,
            wish,
            sent: None,
        };
        self.0.insert(key, turn);
        true
    }

    pub fn wished(&self, key: &K) -> Option<&V> {
        self.0.get(key).map(|t| &t.wish)
    }

    /// An event showed the call on its way: Slack took it, whatever its answer.
    pub fn landed(&self, key: &K) -> bool {
        let sent = self.0.get(key).and_then(|t| t.sent.as_ref());
        sent.is_some_and(|s| s.landed)
    }

    /// Every last wish.
    pub fn wishes(&self) -> impl Iterator<Item = (&K, &V)> {
        self.0.iter().map(|(k, t)| (k, &t.wish))
    }

    /// The call to make now. `None` without a turn; its end forgets the turn.
    pub fn next(&mut self, key: &K) -> Option<Next<V>> {
        let turn = self.0.get_mut(key)?;
        let to = turn.confirmed.step(&turn.wish);
        if turn.wish == turn.confirmed || to == turn.confirmed {
            return self.0.remove(key).map(|t| Next::Done(t.confirmed));
        }
        let from = turn.confirmed.clone();
        turn.sent = Some(Sent {
            from: from.clone(),
            to: to.clone(),
            landed: false,
        });
        Some(Next::Call { from, to })
    }

    /// An event says `key` is `now`. False without a turn: the caller shows it. Events come in
    /// order, so until one shows the call on its way, that call is newer.
    pub fn heard(&mut self, key: &K, now: V) -> bool {
        let Some(turn) = self.0.get_mut(key) else {
            return false;
        };
        let landed = turn.sent.as_ref().is_some_and(|s| s.landed);
        let onto = if landed { V::merge } else { V::rebase };
        turn.wish = onto(&turn.confirmed, &turn.wish, &now);
        if let Some(sent) = &mut turn.sent {
            sent.landed |= now == sent.to;
        }
        turn.confirmed = now;
        true
    }

    /// The call ended. True when your wish was given up for it.
    pub fn answered(&mut self, key: &K, answer: Answer<V>) -> bool {
        let Some(turn) = self.0.get_mut(key) else {
            return false;
        };
        let Some(sent) = turn.sent.take().filter(|s| !s.landed) else {
            return false;
        };
        match answer {
            Answer::Taken | Answer::Unknown => {
                turn.confirmed = V::merge(&sent.from, &sent.to, &turn.confirmed);
                return false;
            }
            Answer::Refused => {}
            Answer::Read(now) => turn.confirmed = now,
        }
        let wish = V::merge(&sent.to, &turn.wish, &turn.confirmed);
        let taken = V::merge(&sent.from, &sent.to, &turn.confirmed) == turn.confirmed;
        let given_up = !taken && wish != turn.wish;
        turn.wish = wish;
        given_up
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct PinOf {
    pub channel: String,
    pub ts: String,
}

/// Your reaction `name`, as Slack is sent it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct ReactionOf {
    pub channel: String,
    pub ts: String,
    pub name: String,
}

/// The link previews of a message: one turn for all, as hiding one renumbers the rest.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct PreviewsOf {
    pub channel: String,
    pub ts: String,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Previews(pub Vec<AttachmentRecord>);

impl Previews {
    /// The links of `self` that `wish` no longer has.
    pub fn gone(&self, wish: &Self) -> Vec<&AttachmentRecord> {
        let mut kept: Vec<_> = wish.0.iter().map(|a| &a.from_url).collect();
        let mut gone = Vec::new();
        for a in &self.0 {
            match kept.iter().position(|url| *url == &a.from_url) {
                Some(at) => drop(kept.swap_remove(at)),
                None => gone.push(a),
            }
        }
        gone
    }

    fn without(&self, a: &AttachmentRecord) -> Self {
        let mut list = self.0.clone();
        let same = list.iter().find(|x| x.from_url == a.from_url);
        if let Some(id) = same.and_then(|x| x.id) {
            remove_attachment(&mut list, id);
        }
        Self(list)
    }
}

impl Wish for Previews {
    fn merge(base: &Self, mine: &Self, theirs: &Self) -> Self {
        let gone = base.gone(mine).into_iter();
        gone.fold(theirs.clone(), |list, a| list.without(a))
    }

    fn rebase(old: &Self, wish: &Self, new: &Self) -> Self {
        Self::merge(old, wish, new)
    }

    fn step(&self, wish: &Self) -> Self {
        let first = self.gone(wish).into_iter().next();
        first.map_or_else(|| self.clone(), |a| self.without(a))
    }
}

/// Whether `me` is on reaction `name`.
pub(crate) fn is_mine(list: &[ReactionRecord], name: &str, me: &str, emoji: &CustomEmoji) -> bool {
    let local = spelled(list, name, me, emoji);
    let mut same = list.iter().filter(|r| r.name == local);
    same.any(|r| r.users.iter().any(|u| u == me))
}

/// Puts `me` on reaction `name`, or takes them off.
pub(crate) fn set_mine(
    list: &mut Vec<ReactionRecord>,
    name: &str,
    me: &str,
    emoji: &CustomEmoji,
    mine: bool,
) {
    if is_mine(list, name, me, emoji) != mine {
        let local = spelled(list, name, me, emoji);
        toggle(list, &local, me, mine);
    }
}

/// The changes on their way that a message row shows.
#[derive(Default)]
pub(crate) struct MessageTurns {
    pub pins: InTurn<PinOf, Pin>,
    pub reactions: InTurn<ReactionOf, bool>,
    pub previews: InTurn<PreviewsOf, Previews>,
}

impl MessageTurns {
    /// Slack sent the message as `new`; `previews`: with its attachments.
    pub fn heard(&mut self, new: &MessageRecord, previews: bool, me: &str, emoji: &CustomEmoji) {
        if previews {
            let of = PreviewsOf {
                channel: new.channel.clone(),
                ts: new.ts.clone(),
            };
            (self.previews).heard(&of, Previews(new.attachments.clone()));
        }
        // A version without reactions says nothing of them.
        if new.reactions.is_empty() {
            return;
        }
        let of = |k: &&ReactionOf| k.channel == new.channel && k.ts == new.ts;
        let keys: Vec<_> = self.reactions.0.keys().filter(of).cloned().collect();
        for key in keys {
            let mine = is_mine(&new.reactions, &key.name, me, emoji);
            self.reactions.heard(&key, mine);
        }
    }

    /// The messages with a change on its way, as (channel, ts).
    pub fn messages(&self) -> Vec<(String, String)> {
        let pins = self.pins.0.keys().map(|k| (&k.channel, &k.ts));
        let reactions = self.reactions.0.keys().map(|k| (&k.channel, &k.ts));
        let previews = self.previews.0.keys().map(|k| (&k.channel, &k.ts));
        let all = pins.chain(reactions).chain(previews);
        all.map(|(c, ts)| (c.clone(), ts.clone())).collect()
    }

    /// Puts your wishes on `row`, or (`confirmed`) what Slack has instead of them.
    pub fn put(&self, row: &mut MessageRecord, confirmed: bool, me: &str, emoji: &CustomEmoji) {
        fn pick<V>(t: &Turn<V>, confirmed: bool) -> &V {
            if confirmed { &t.confirmed } else { &t.wish }
        }
        for (k, t) in &self.pins.0 {
            if k.channel == row.channel && k.ts == row.ts {
                set_pinned(row, &k.channel, pick(t, confirmed).pinned);
            }
        }
        for (k, t) in &self.reactions.0 {
            if k.channel == row.channel && k.ts == row.ts {
                let mine = *pick(t, confirmed);
                set_mine(&mut row.reactions, &k.name, me, emoji, mine);
            }
        }
        for (k, t) in &self.previews.0 {
            if k.channel == row.channel && k.ts == row.ts {
                row.attachments = pick(t, confirmed).0.clone();
            }
        }
    }
}

#[cfg(test)]
mod tests;
