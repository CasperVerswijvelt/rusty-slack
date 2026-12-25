//! The bookmark lists: per channel what Slack listed last, with your own writes laid over it in
//! order. A write not taken yet is one entry, so a refusal takes back that change alone. One Slack
//! took stays until a list read after it: an older list landing late never brings back the old
//! state. The writes of a channel go out one at a time.

use super::{BookmarkRow, FOLDER, LINK, folder_of, rows};
use crate::arrange::{Side, moved};
use crate::custom_emoji::CustomTarget;
use crate::mrkdwn::emoji_code;
use slack_api::{Bookmark, BookmarkChange};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// The id prefix of a bookmark shown before Slack confirmed it.
const LOCAL: &str = "local-";
/// Sorts after every rank Slack gives.
const LAST_RANK: &str = "~";

/// What an edit changes; `None` leaves it, so taking back another edit still shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Patch {
    pub title: Option<String>,
    pub link: Option<String>,
    /// Empty clears it.
    pub emoji: Option<String>,
}

/// One write of yours.
#[derive(Debug, Clone)]
pub(crate) enum Change {
    /// A link or folder at the end of its list. `known`: the ids listed when it was sent, to
    /// tell it in a list that has it before Slack answered.
    Add {
        new: Bookmark,
        known: Option<Vec<String>>,
    },
    /// `was`: the title shown when edited, for a bookmark no longer listed.
    Edit {
        id: String,
        patch: Patch,
        was: String,
    },
    Remove {
        id: String,
    },
    /// Not sent yet: relative, so a refused move before it leaves no trace.
    Move {
        id: String,
        anchor: String,
        side: Side,
    },
    /// A sent move of `id`: its siblings' whole order, the same over a list that has it already.
    Order {
        id: String,
        ids: Vec<String>,
    },
}

impl Change {
    fn id(&self) -> &str {
        match self {
            Change::Add { new, .. } => &new.id,
            Change::Edit { id, .. }
            | Change::Remove { id }
            | Change::Move { id, .. }
            | Change::Order { id, .. } => id,
        }
    }

    /// Every id it names.
    fn ids_mut(&mut self) -> Vec<&mut String> {
        match self {
            Change::Add { new, .. } => std::iter::once(&mut new.id)
                .chain(&mut new.parent_id)
                .collect(),
            Change::Edit { id, .. } | Change::Remove { id } => vec![id],
            Change::Move { id, anchor, .. } => vec![id, anchor],
            Change::Order { id, ids } => std::iter::once(id).chain(ids).collect(),
        }
    }

    fn rename(&mut self, from: &str, to: &str) {
        for id in self.ids_mut().into_iter().filter(|id| *id == from) {
            *id = to.into();
        }
    }

    fn apply(&self, list: &mut Vec<Bookmark>) {
        match self {
            Change::Add { new, known } => {
                let arrived = |b: &Bookmark| {
                    known.as_ref().is_some_and(|k| !k.contains(&b.id))
                        && (&b.title, &b.link, &b.parent_id)
                            == (&new.title, &new.link, &new.parent_id)
                };
                let listed = list.iter().any(|b| b.id == new.id || arrived(b));
                if !listed {
                    list.push(new.clone());
                }
            }
            Change::Edit { id, patch, .. } => {
                let Some(b) = list.iter_mut().find(|b| b.id == *id) else {
                    return;
                };
                if let Some(title) = &patch.title {
                    b.title = title.clone();
                }
                if let Some(link) = &patch.link
                    && b.link.as_ref() != Some(link)
                {
                    b.link = Some(link.clone());
                    // The old site's.
                    b.icon_url = None;
                }
                if let Some(emoji) = &patch.emoji {
                    b.emoji = Some(emoji.clone()).filter(|e| !e.is_empty());
                }
            }
            Change::Remove { id } => {
                list.retain(|b| b.id != *id && b.parent_id.as_ref() != Some(id));
            }
            Change::Move { id, anchor, side } => {
                let ids = moved(&siblings(list, id), id, anchor, *side);
                reorder(list, &ids);
            }
            Change::Order { ids, .. } => reorder(list, ids),
        }
    }
}

/// The ids that share the bar, or the folder, with `id`, in order.
fn siblings(list: &[Bookmark], id: &str) -> Vec<String> {
    let Some(b) = list.iter().find(|b| b.id == id) else {
        return Vec::new();
    };
    let folder = folder_of(list, b);
    list.iter()
        .filter(|b| folder_of(list, b) == folder)
        .map(|b| b.id.clone())
        .collect()
}

/// The bookmarks `ids` trade places among themselves; the others stay where they are.
fn reorder(list: &mut [Bookmark], ids: &[String]) {
    let slots: Vec<usize> = (0..list.len())
        .filter(|i| ids.contains(&list[*i].id))
        .collect();
    let wanted: Vec<Bookmark> = ids
        .iter()
        .filter_map(|id| list.iter().find(|b| b.id == *id).cloned())
        .collect();
    for (slot, b) in slots.into_iter().zip(wanted) {
        list[slot] = b;
    }
}

fn laid_over(server: &[Bookmark], writes: &[Write]) -> Vec<Bookmark> {
    let mut list = server.to_vec();
    for w in writes {
        w.change.apply(&mut list);
    }
    list
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Waiting,
    Sent,
    /// Slack took it at this tick.
    Done(u64),
}

struct Write {
    seq: u64,
    change: Change,
    stage: Stage,
    /// It is about a folder, for the words of a refusal.
    folder: bool,
}

/// What to ask Slack for.
#[derive(Debug, Clone)]
pub(crate) enum Call {
    /// A folder when it has no link.
    Add(Bookmark),
    Edit(String, BookmarkChange),
    Remove(String),
    Order(Vec<String>),
}

/// The next write of a channel; ends with [`Bookmarks::taken`] or [`Bookmarks::refused`].
pub(crate) struct Job {
    seq: u64,
    pub call: Call,
    pub folder: bool,
}

#[derive(Default)]
struct Entry {
    server: Vec<Bookmark>,
    /// The tick the read behind `server` began at.
    read: u64,
    writes: Vec<Write>,
    /// A task is sending `writes`.
    sending: bool,
    /// Temporary id to Slack's, for a form or menu opened before Slack answered.
    renamed: Vec<(String, String)>,
    /// `server` with `writes` laid over it.
    shown: Vec<Bookmark>,
    /// Built with this emoji generation.
    built: Option<(u64, Arc<Vec<BookmarkRow>>)>,
}

impl Entry {
    fn refresh(&mut self) {
        self.shown = laid_over(&self.server, &self.writes);
        self.built = None;
    }

    fn real_id<'a>(&'a self, id: &'a str) -> &'a str {
        let found = self.renamed.iter().find(|(local, _)| local == id);
        found.map_or(id, |(_, real)| real)
    }
}

#[derive(Default)]
pub(crate) struct Bookmarks {
    map: HashMap<String, Entry>,
    requested: HashSet<String>,
    /// Channels with an event refetch waiting to run.
    refetch: HashSet<String>,
    /// Orders reads and writes; also the last write's `seq` and temporary id.
    ticks: u64,
}

impl Bookmarks {
    /// First call per channel (until [`Bookmarks::unrequest`]) is true: the open loads the list.
    pub fn request(&mut self, channel: &str) -> bool {
        self.requested.insert(channel.to_string())
    }

    pub fn unrequest(&mut self, channel: &str) {
        self.requested.remove(channel);
    }

    /// A list was asked for or is loaded: an event refetches it.
    pub fn known(&self, channel: &str) -> bool {
        self.requested.contains(channel) || self.map.contains_key(channel)
    }

    /// An event for `channel`: true when its list is known and no refetch is waiting yet, so
    /// the caller schedules one. Later events join it until [`Bookmarks::refetch_due`].
    pub fn want_refetch(&mut self, channel: &str) -> bool {
        self.known(channel) && self.refetch.insert(channel.to_string())
    }

    /// The waiting refetch runs now: the next event schedules a new one.
    pub fn refetch_due(&mut self, channel: &str) {
        self.refetch.remove(channel);
    }

    fn tick(&mut self) -> u64 {
        self.ticks += 1;
        self.ticks
    }

    /// A list read begins; its result goes to [`Bookmarks::set`] with this tick.
    pub fn begin_read(&mut self) -> u64 {
        self.tick()
    }

    /// Slack's list, from a read begun at `read`. Writes Slack took before that are in it.
    pub fn set(&mut self, channel: &str, read: u64, list: Vec<Bookmark>) {
        let e = self.map.entry(channel.to_string()).or_default();
        if read < e.read {
            return;
        }
        e.read = read;
        e.server = list;
        e.writes
            .retain(|w| !matches!(w.stage, Stage::Done(at) if at < read));
        e.refresh();
    }

    /// The bookmark `id` as shown; also by the temporary id it had.
    pub fn find(&self, channel: &str, id: &str) -> Option<&Bookmark> {
        let e = self.map.get(channel)?;
        let id = e.real_id(id);
        e.shown.iter().find(|b| b.id == id)
    }

    /// Moving `id` next to `anchor` changes the order: both are on the bar, or in one folder.
    pub fn moves(&self, channel: &str, id: &str, anchor: &str, side: Side) -> bool {
        self.map.get(channel).is_some_and(|e| {
            let (id, anchor) = (e.real_id(id).to_string(), e.real_id(anchor).to_string());
            let now = siblings(&e.shown, &id);
            moved(&now, &id, &anchor, side) != now
        })
    }

    /// A new link, or a folder without `link`, with a temporary id.
    pub fn draft(
        &mut self,
        title: String,
        link: Option<String>,
        emoji: Option<String>,
        parent_id: Option<String>,
    ) -> Change {
        let kind = if link.is_some() { LINK } else { FOLDER };
        let new = Bookmark {
            id: format!("{LOCAL}{}", self.tick()),
            title,
            link,
            emoji: emoji.map(|e| emoji_code(&e)).filter(|e| !e.is_empty()),
            icon_url: None,
            kind: kind.into(),
            rank: LAST_RANK.into(),
            parent_id,
        };
        Change::Add { new, known: None }
    }

    /// Shows `change` at once and queues it. True when the caller starts the task that sends the
    /// channel's writes.
    pub fn push(&mut self, channel: &str, mut change: Change) -> bool {
        let seq = self.tick();
        let e = self.map.entry(channel.to_string()).or_default();
        for (local, real) in &e.renamed {
            change.rename(local, real);
        }
        let folder = match &change {
            Change::Add { new, .. } => new.kind == FOLDER,
            other => e
                .shown
                .iter()
                .any(|b| b.id == other.id() && b.kind == FOLDER),
        };
        e.writes.push(Write {
            seq,
            change,
            stage: Stage::Waiting,
            folder,
        });
        e.refresh();
        !std::mem::replace(&mut e.sending, true)
    }

    /// The channel's next write, now sent; `None` ends the sending task. A move that no longer
    /// changes anything is left out.
    pub fn next(&mut self, channel: &str) -> Option<Job> {
        let e = self.map.get_mut(channel)?;
        loop {
            let Some(at) = e.writes.iter().position(|w| w.stage == Stage::Waiting) else {
                e.sending = false;
                e.refresh();
                return None;
            };
            let before = laid_over(&e.server, &e.writes[..at]);
            let w = &mut e.writes[at];
            let call = match &mut w.change {
                Change::Add { new, known } => {
                    *known = Some(before.into_iter().map(|b| b.id).collect());
                    Call::Add(new.clone())
                }
                Change::Edit { id, patch, was } => {
                    let now = before.into_iter().find(|b| b.id == *id);
                    let title = patch.title.clone().or(now.map(|b| b.title));
                    let change = BookmarkChange {
                        title: title.unwrap_or_else(|| was.clone()),
                        link: patch.link.clone(),
                        emoji: patch.emoji.clone(),
                    };
                    Call::Edit(id.clone(), change)
                }
                Change::Remove { id } => Call::Remove(id.clone()),
                Change::Move { id, anchor, side } => {
                    let now = siblings(&before, id);
                    let ids = moved(&now, id, anchor, *side);
                    if ids == now {
                        e.writes.remove(at);
                        continue;
                    }
                    let id = id.clone();
                    w.change = Change::Order {
                        id,
                        ids: ids.clone(),
                    };
                    Call::Order(ids)
                }
                // Only a sent move is one.
                Change::Order { ids, .. } => Call::Order(ids.clone()),
            };
            w.stage = Stage::Sent;
            return Some(Job {
                seq: w.seq,
                call,
                folder: w.folder,
            });
        }
    }

    /// Slack took `job`. A new bookmark becomes `real`, also in the writes that wait on it.
    pub fn taken(&mut self, channel: &str, job: &Job, real: Option<Bookmark>) {
        let at = self.tick();
        let Some(e) = self.map.get_mut(channel) else {
            return;
        };
        let Some(w) = e.writes.iter_mut().find(|w| w.seq == job.seq) else {
            return;
        };
        w.stage = Stage::Done(at);
        if let (Change::Add { new, .. }, Some(real)) = (&mut w.change, real) {
            let local = std::mem::replace(
                new,
                Bookmark {
                    parent_id: real.parent_id.clone().or(new.parent_id.clone()),
                    ..real
                },
            );
            let id = new.id.clone();
            for w in &mut e.writes {
                w.change.rename(&local.id, &id);
            }
            e.renamed.push((local.id, id));
        }
        e.refresh();
    }

    /// Slack refused `job`: its change goes, and with a new bookmark what was done to it. A folder
    /// takes its new links along, and what was done to those.
    pub fn refused(&mut self, channel: &str, job: &Job) {
        let Some(e) = self.map.get_mut(channel) else {
            return;
        };
        e.writes.retain(|w| w.seq != job.seq);
        if let Call::Add(new) = &job.call {
            let mut gone = vec![new.id.clone()];
            e.writes.retain_mut(|w| {
                let drop = (w.change.ids_mut().iter()).any(|id| gone.contains(id));
                if drop && let Change::Add { new, .. } = &w.change {
                    gone.push(new.id.clone());
                }
                !drop
            });
        }
        e.refresh();
    }

    /// The chips of `channel`, shared until the list or the custom emoji change.
    pub fn rows(
        &mut self,
        channel: &str,
        emoji_gen: u64,
        custom: impl Fn(&str) -> Option<CustomTarget>,
    ) -> Arc<Vec<BookmarkRow>> {
        let Some(e) = self.map.get_mut(channel) else {
            return Arc::default();
        };
        match &e.built {
            Some((g, rows)) if *g == emoji_gen => rows.clone(),
            _ => {
                let built = Arc::new(rows(&e.shown, &custom));
                e.built = Some((emoji_gen, built.clone()));
                built
            }
        }
    }
}
