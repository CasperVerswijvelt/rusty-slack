//! "Recently viewed" of the Files view: the files looked at in this app (ids and times in the
//! store), newest first. Records stay in memory for the run; fetching lives in
//! `sync/files_recent.rs`.

use crate::files::Entry;
use crate::views::ViewStatus;
use std::collections::{HashMap, HashSet};

/// The list the Files view shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum FilesTab {
    #[default]
    All,
    Recent,
}

/// Records asked per step: about what the list shows.
const BATCH: usize = 15;

#[derive(Default)]
pub(crate) struct Recent {
    pub tab: FilesTab,
    /// The list as it stood when opened: a later view does not move rows under the pointer.
    ids: Vec<String>,
    known: HashMap<String, Entry>,
    /// How many of `ids` the rows cover.
    asked: usize,
    /// Numbers openings: an answer for an older one is dropped.
    pub seq: u64,
    pub busy: bool,
    pub state: ViewStatus,
    /// The next step failed: what Slack said.
    pub more_error: Option<String>,
    /// Counts the steps that ended.
    pub answered: u64,
}

impl Recent {
    /// Starts over on `ids`: the number of the load to run.
    pub fn open(&mut self, ids: Vec<String>) -> u64 {
        self.ids = ids;
        self.asked = 0;
        self.seq += 1;
        self.busy = true;
        self.more_error = None;
        self.state = match self.ids.is_empty() {
            true => ViewStatus::Ready,
            false => ViewStatus::Loading,
        };
        self.seq
    }

    /// The ids of the next step.
    pub fn next_batch(&self) -> Vec<String> {
        let rest = self.ids.iter().skip(self.asked);
        rest.take(BATCH).cloned().collect()
    }

    pub fn has_more(&self) -> bool {
        self.asked < self.ids.len()
    }

    /// The rows now cover the ids before `id`, or with `None` also the whole step `batch`.
    pub fn cover(&mut self, batch: &[String], id: Option<&str>) {
        let end = id.map_or_else(|| batch.last().map(String::as_str), Some);
        let at = end.and_then(|end| self.ids.iter().position(|i| i == end));
        if let Some(at) = at {
            self.asked = self.asked.max(at + usize::from(id.is_none()));
        }
    }

    pub fn rows(&self) -> impl Iterator<Item = &Entry> {
        let asked = self.ids.iter().take(self.asked);
        asked.filter_map(|id| self.known.get(id))
    }

    pub fn entry(&self, id: &str) -> Option<&Entry> {
        self.known.get(id)
    }

    pub fn keep(&mut self, e: Entry) {
        self.known.insert(e.file.id.clone(), e);
    }

    /// Takes `out` off the shown list.
    pub fn drop_ids(&mut self, out: &HashSet<String>) {
        let before = self.ids.iter().take(self.asked);
        self.asked -= before.filter(|i| out.contains(*i)).count();
        self.ids.retain(|i| !out.contains(i));
    }

    /// File `id` was deleted.
    pub fn gone(&mut self, id: &str) {
        self.drop_ids(&HashSet::from([id.to_string()]));
        self.known.remove(id);
    }
}
