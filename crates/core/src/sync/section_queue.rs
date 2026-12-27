//! Section writes go to Slack one after another, in the order given, while the sidebar shows
//! them at once. Until a conversation's last move is answered, [`Held`] keeps where Slack has it,
//! and [`HeldName`] keeps a section's name until its last rename or delete is.

use super::Ctx;
use super::reread::Write;
use super::section_list::{listing, restore, settle_pending};
use crate::model::Model;
use crate::source::SlackSource;
use slack_store::SectionRecord;
use std::collections::HashMap;
use tokio::sync::oneshot;

/// Where Slack has a conversation that moved here.
#[derive(Debug)]
pub(crate) struct Held {
    /// The sections that list it at Slack.
    pub sections: Vec<String>,
    /// Its moves Slack has not answered, a delete of its section too.
    pub moves: usize,
}

pub(crate) type HeldMap = HashMap<String, Held>;

/// `channel` is about to move in `list`.
pub(super) fn hold(held: &mut HeldMap, list: &[SectionRecord], channel: &str) {
    let new = || Held {
        sections: listing(list, channel),
        moves: 0,
    };
    held.entry(channel.to_owned()).or_insert_with(new).moves += 1;
}

/// A move of `channel` is answered. After the last one the sidebar shows what Slack has.
pub(super) fn settle(m: &mut Model, channel: &str) {
    let Some(h) = m.held.get_mut(channel) else {
        return;
    };
    h.moves -= 1;
    if h.moves == 0
        && let Some(h) = m.held.remove(channel)
        && let Some(list) = m.layout.sections.as_mut()
    {
        restore(list, channel, &h.sections);
    }
}

/// Slack says `section` lists `channel`. True when a move of it is on its way: the sidebar
/// keeps that. The event can be an older one, so nothing is taken out of what Slack holds.
pub(crate) fn heard(held: &mut HeldMap, channel: &str, section: &str) -> bool {
    let Some(h) = held.get_mut(channel) else {
        return false;
    };
    if !h.sections.iter().any(|s| s == section) {
        h.sections.push(section.to_owned());
    }
    true
}

/// Slack has no section `id` any more.
pub(crate) fn section_gone(held: &mut HeldMap, id: &str) {
    for h in held.values_mut() {
        h.sections.retain(|s| s != id);
    }
}

/// The name and emoji Slack has for a section renamed or deleted here.
#[derive(Debug)]
pub(crate) struct HeldName {
    name: String,
    emoji: String,
    /// Its renames and deletes Slack has not answered.
    writes: usize,
    /// The rename Slack is asked for now, until its own event is heard. What comes after
    /// that event is newer than our answer.
    sent: Option<(String, String)>,
}

pub(crate) type HeldNames = HashMap<String, HeldName>;

/// `s` is about to be renamed or deleted.
pub(super) fn hold_name(held: &mut HeldNames, s: &SectionRecord) {
    let new = || HeldName {
        name: s.name.clone(),
        emoji: s.emoji.clone(),
        writes: 0,
        sent: None,
    };
    held.entry(s.id.clone()).or_insert_with(new).writes += 1;
}

/// The rename of section `id` to this name and emoji goes to Slack now.
pub(super) fn name_sent(held: &mut HeldNames, id: &str, new: (String, String)) {
    if let Some(h) = held.get_mut(id) {
        h.sent = Some(new);
    }
}

/// A rename (`taken`: Slack took it) or a refused delete of section `id` is answered. After
/// the last one the sidebar shows what Slack has.
pub(super) fn settle_name(m: &mut Model, id: &str, taken: bool) {
    let Some(h) = m.held_names.get_mut(id) else {
        return;
    };
    if let Some(sent) = h.sent.take()
        && taken
    {
        (h.name, h.emoji) = sent;
    }
    h.writes -= 1;
    if h.writes == 0
        && let Some(h) = m.held_names.remove(id)
        && let Some(s) = m.layout.sections.iter_mut().flatten().find(|s| s.id == id)
    {
        (s.name, s.emoji) = (h.name, h.emoji);
    }
}

/// Slack says section `id` has this name or emoji. True when a rename or delete of it is on
/// its way: the sidebar keeps that.
pub(crate) fn name_heard(
    held: &mut HeldNames,
    id: &str,
    name: Option<&str>,
    emoji: Option<&str>,
) -> bool {
    let Some(h) = held.get_mut(id) else {
        return false;
    };
    if let Some(name) = name {
        h.name = name.to_owned();
    }
    if let Some(emoji) = emoji {
        h.emoji = emoji.to_owned();
    }
    h.sent
        .take_if(|(name, emoji)| (&*name, &*emoji) == (&h.name, &h.emoji));
    true
}

/// Our creates and deletes the gateway may speak of before Slack answers them.
#[derive(Debug, Default)]
pub(crate) struct InFlight {
    /// The create Slack is asked for now. There is one at most: the writes take turns.
    create: Option<Creating>,
    /// The sections being deleted; true once one was deleted elsewhere.
    deletes: HashMap<String, bool>,
}

#[derive(Debug)]
struct Creating {
    pending: String,
    name: String,
    emoji: String,
    /// The section an event made of the pending one.
    heard: Option<String>,
}

impl InFlight {
    pub(super) fn creating(&mut self, pending: &str, name: &str, emoji: &str) {
        self.create = Some(Creating {
            pending: pending.to_owned(),
            name: name.to_owned(),
            emoji: emoji.to_owned(),
            heard: None,
        });
    }

    /// The section an event already took for the one being created.
    pub(super) fn created_as(&self) -> Option<String> {
        self.create.as_ref()?.heard.clone()
    }

    /// Slack answered the create. The section an event already took for it.
    pub(super) fn created(&mut self) -> Option<String> {
        self.create.take().and_then(|c| c.heard)
    }

    /// An event names section `id`. A new one with the name and emoji being created is the
    /// pending section, which takes its id. True when it did.
    pub(crate) fn heard(
        &mut self,
        list: &mut Vec<SectionRecord>,
        id: &str,
        name: Option<&str>,
        emoji: Option<&str>,
    ) -> bool {
        let new = !list.iter().any(|s| s.id == id);
        let Some(c) = self.create.as_mut().filter(|c| {
            new && c.heard.is_none()
                && name == Some(c.name.as_str())
                && emoji.unwrap_or_default() == c.emoji
        }) else {
            return false;
        };
        c.heard = Some(id.to_owned());
        settle_pending(list, &c.pending, id);
        true
    }

    pub(super) fn deleting(&mut self, id: &str) {
        self.deletes.insert(id.to_owned(), false);
    }

    pub(crate) fn deleted_elsewhere(&mut self, id: &str) {
        if let Some(gone) = self.deletes.get_mut(id) {
            *gone = true;
        }
    }

    /// Slack answered the delete of `id`. True when it was deleted elsewhere meanwhile.
    pub(super) fn deleted(&mut self, id: &str) -> bool {
        self.deletes.remove(id) == Some(true)
    }
}

/// A write's place in the queue, held until it ends however it ends. While one is held, no
/// section or star list read before its end is applied.
pub(super) struct Turn {
    before: Option<oneshot::Receiver<()>>,
    _done: oneshot::Sender<()>,
    _writes: [Write; 2],
}

/// The next place. Taken under the model lock that shows the change, and always
/// [`Turn::run`]: dropped unused it would let the next write pass those before it.
pub(super) fn turn<S>(ctx: &Ctx<S>) -> Turn {
    let (done, next) = oneshot::channel();
    Turn {
        before: ctx.section_queue.lock().unwrap().replace(next),
        _done: done,
        _writes: [ctx.rereads.stars.write(), ctx.rereads.sections.write()],
    }
}

impl Turn {
    /// Runs `write` once the writes before it ended. Sign-out drops it.
    pub fn run<S: SlackSource + 'static>(
        self,
        ctx: &Ctx<S>,
        write: impl Future<Output = ()> + Send + 'static,
    ) {
        let mut stop = ctx.stop.subscribe();
        tokio::spawn(async move {
            // All of it, not only the field used below.
            let mut turn = self;
            let run = async {
                if let Some(before) = turn.before.take() {
                    // An error too: the one before is gone.
                    let _ = before.await;
                }
                write.await;
            };
            tokio::select! {
                biased;
                _ = stop.wait_for(|s| *s) => {}
                _ = run => {}
            }
        });
    }
}
