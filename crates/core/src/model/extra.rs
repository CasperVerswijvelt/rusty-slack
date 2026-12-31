//! The conversations open beside the main one, one per channel and thread root, each for a
//! window of its own.
//! The code that works on [`Model::open`] works on them too: while something for such a window
//! holds the lock, its conversation is swapped in there ([`crate::sync::ModelHandle`]).

use super::{Model, OpenConv};
use crate::conversation_window::window_parts;
use crate::sync::{Status, Win};
use slack_store::ConversationRecord;

/// The window the user looks at, if any: only what it shows counts as seen.
#[derive(Debug, PartialEq)]
pub(crate) struct Front(pub Option<Win>);

/// The main one, until the app says otherwise.
impl Default for Front {
    fn default() -> Self {
        Front(Some(Win::Main))
    }
}

/// The window of an extra conversation. `opening` tells it from a later one of its channel.
#[derive(Clone, Debug)]
pub(crate) struct Slot {
    pub channel: String,
    opening: u64,
}

/// The main conversation while an extra one is in its place.
pub(crate) struct Parked {
    main: OpenConv,
    /// Where the extra one goes back; `None` when its window closed.
    back: Option<String>,
}

impl Model {
    /// Opens a conversation for window `key` beside the main one, with nothing in it yet.
    /// `None` when it is there.
    pub fn open_extra(&mut self, key: &str) -> Option<Slot> {
        if self.extra.contains_key(key) {
            return None;
        }
        let opening = self.seqs.next();
        let conv = OpenConv {
            opening,
            only_thread: window_parts(key).1.map(String::from),
            ..OpenConv::default()
        };
        self.extra.insert(key.into(), conv);
        Some(Slot {
            channel: key.into(),
            opening,
        })
    }

    /// The window of `channel` as it is now; one that matches nothing when it is closed.
    pub fn slot_of(&self, channel: &str) -> Slot {
        Slot {
            channel: channel.into(),
            opening: self.extra.get(channel).map_or(0, |c| c.opening),
        }
    }

    /// The extra conversation of `channel` closes. What still runs for it changes nothing shown.
    pub fn drop_extra(&mut self, channel: &str) -> bool {
        let window = |w: &mut Win| matches!(w, Win::Conv(c) if c == channel);
        self.front.0.take_if(window);
        if let Some(parked) = &mut self.parked
            && parked.back.take_if(|c| c == channel).is_some()
        {
            self.open = closed(self.open.opening);
            return true;
        }
        self.extra.remove(channel).is_some()
    }

    /// Drops every window of `channel`, those of its threads too.
    pub fn drop_windows_of(&mut self, channel: &str) -> bool {
        let parked = self.parked.iter().filter_map(|p| p.back.as_ref());
        let keys: Vec<String> = (self.extra.keys().chain(parked))
            .filter(|key| window_parts(key).0 == channel)
            .cloned()
            .collect();
        let mut dropped = false;
        for key in keys {
            dropped |= self.drop_extra(&key);
        }
        dropped
    }

    /// [`crate::ViewState::reopen_window`]. `exists`: the conversation can still be opened.
    /// Signed out, nothing is offered.
    pub(crate) fn reopen_window(&self, exists: impl Fn(&str) -> bool) -> Option<String> {
        if matches!(self.status, Status::SignedOut { .. } | Status::NoSession) {
            return None;
        }
        let open = |c: &str| self.extra.contains_key(c);
        let last = (self.closed_windows).last(open, |key| exists(window_parts(key).0));
        last.map(str::to_string)
    }

    /// Puts the conversation of `slot` in place of the main one until [`Model::leave`]; an empty
    /// one when its window closed, so a late answer finds nothing to change.
    pub fn enter(&mut self, slot: &Slot) {
        let there = (self.extra.get(&slot.channel)).is_some_and(|c| c.opening == slot.opening);
        let conv = there.then(|| self.extra.remove_entry(&slot.channel));
        let (back, conv) = match conv.flatten() {
            Some((channel, conv)) => (Some(channel), conv),
            None => (None, closed(slot.opening.max(1))),
        };
        let main = std::mem::replace(&mut self.open, conv);
        self.parked = Some(Parked { main, back });
    }

    /// Puts the main conversation back, if another is in its place.
    pub fn leave(&mut self) {
        if let Some(Parked { main, back }) = self.parked.take() {
            let conv = std::mem::replace(&mut self.open, main);
            if let Some(channel) = back {
                self.extra.insert(channel, conv);
            }
        }
    }

    /// Runs `f` with each extra conversation in place of the main one, by channel.
    pub fn each_extra<T>(&mut self, mut f: impl FnMut(&mut Self) -> T) -> Vec<T> {
        let mut extra = std::mem::take(&mut self.extra);
        let run = |conv: &mut OpenConv| {
            std::mem::swap(&mut self.open, conv);
            let r = f(self);
            std::mem::swap(&mut self.open, conv);
            r
        };
        let all = extra.values_mut().map(run).collect();
        self.extra = extra;
        all
    }

    /// Runs `f` with the main conversation in place, then with each extra one.
    pub fn each_conversation<T>(&mut self, mut f: impl FnMut(&mut Self) -> T) -> Vec<T> {
        let mut all = vec![f(self)];
        all.extend(self.each_extra(f));
        all
    }

    /// `conv` is in the window in front.
    pub fn in_front(&self, conv: &OpenConv) -> bool {
        match &self.front.0 {
            None => false,
            Some(Win::Main) => !conv.is_extra(),
            Some(Win::Conv(key)) => {
                let shows = (conv.selected.as_deref(), conv.only_thread.as_deref());
                let (channel, thread) = window_parts(key);
                conv.is_extra() && shows == (Some(channel), thread)
            }
        }
    }

    /// The conversation of the window in front; `None` when there is no such window.
    pub fn front_conv(&self) -> Option<&OpenConv> {
        self.conversations().find(|c| self.in_front(c))
    }

    /// [`crate::Command::WindowFocus`]. `None`: it was in front already; else whether an unread
    /// bar started in the one that no longer is.
    pub fn set_front(&mut self, front: Option<Win>) -> Option<bool> {
        if self.front.0 == front {
            return None;
        }
        let started = self.each_conversation(|m| m.in_front(&m.open) && m.leave_front());
        self.front.0 = front;
        Some(started.contains(&true))
    }

    /// Every open conversation, the one in place first.
    pub fn conversations(&self) -> impl Iterator<Item = &OpenConv> {
        let main = self.parked.iter().map(|p| &p.main);
        std::iter::once(&self.open)
            .chain(main)
            .chain(self.extra.values())
    }

    /// What [`Model::conversations`] gives, to change.
    pub fn conversations_mut(&mut self) -> impl Iterator<Item = &mut OpenConv> {
        let main = self.parked.iter_mut().map(|p| &mut p.main);
        std::iter::once(&mut self.open)
            .chain(main)
            .chain(self.extra.values_mut())
    }

    /// The conversations some window shows, each once.
    pub fn open_channels(&self) -> Vec<String> {
        let mut ids: Vec<String> = Vec::new();
        for id in self.conversations().filter_map(|c| c.selected.as_ref()) {
            if !ids.contains(id) {
                ids.push(id.clone());
            }
        }
        ids
    }

    /// The threads some window shows, each once: (channel, parent).
    pub fn open_threads(&self) -> Vec<(String, String)> {
        let mut threads: Vec<(String, String)> = Vec::new();
        for t in self.conversations().filter_map(|c| c.thread.as_ref()) {
            if !threads.iter().any(|(c, root)| t.is(c, root)) {
                threads.push((t.channel.clone(), t.root_ts.clone()));
            }
        }
        threads
    }

    /// What some window shows of conversation `id`, which the sidebar lacks.
    pub fn visited(&self, id: &str) -> Option<&ConversationRecord> {
        let mut visited = self
            .conversations()
            .filter_map(|c| c.window.visiting.as_ref());
        visited.find(|v| v.id == id)
    }

    /// Changes the records [`Model::visited`] reads.
    pub fn visited_mut(&mut self, id: &str) -> impl Iterator<Item = &mut ConversationRecord> {
        self.conversations_mut()
            .filter_map(|c| c.window.visiting.as_mut())
            .filter(move |v| v.id == id)
    }

    /// The message box of `channel`, or of its thread `root`, is on screen in some window
    /// after the first `skip` (1 is the one in place), or in an item of the Threads view.
    pub fn box_shown(&self, channel: &str, root: Option<&str>, skip: usize) -> bool {
        self.conversations().skip(skip).any(|c| match root {
            None => self.shown_in(c) == Some(channel),
            Some(root) => c.thread.as_ref().is_some_and(|t| t.is(channel, root)),
        }) || root.is_some_and(|root| self.views.card() == Some((channel, root)))
    }
}

/// What stands in for the conversation of a closed window.
fn closed(opening: u64) -> OpenConv {
    OpenConv {
        opening,
        ..OpenConv::default()
    }
}
