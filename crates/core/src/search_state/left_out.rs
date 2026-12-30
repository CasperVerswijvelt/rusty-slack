//! Channels left out of search results, a choice kept on this computer per workspace: what it
//! hides of the loaded messages and files, what the results say about it, and the channels
//! Preferences offers to leave out. The Channels and People tabs are untouched.

use crate::autocomplete::{AcChannel, score};
use crate::files::Entry;
use crate::search::Filter;
use crate::search_tabs::{SearchStatus, SearchTab, SearchView};
use std::collections::HashSet;

/// [`crate::Command::LeftOut`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LeftOutCommand {
    /// The channels this workspace leaves out of search results, kept by the app on this
    /// computer. Also while signed out; results on screen follow.
    Channels(Vec<String>),
    /// Shows or hides their results in the open search, for its query.
    Show(bool),
}

/// The channels left out, and a count of the changes.
#[derive(Debug, Default)]
pub(crate) struct Excluded {
    ids: HashSet<String>,
    pub(crate) generation: u64,
}

impl Excluded {
    /// Returns whether anything changed.
    pub(crate) fn set(&mut self, ids: Vec<String>) -> bool {
        let ids: HashSet<String> = ids.into_iter().collect();
        if ids == self.ids {
            return false;
        }
        self.ids = ids;
        self.generation += 1;
        true
    }

    /// Those left out of a search for `query`: a channel an `in:` names (case ignored, `-in:`
    /// not counted) shows. `name` is what a channel is called.
    pub(crate) fn hidden_for(
        &self,
        query: &str,
        name: impl Fn(&str) -> Option<String>,
    ) -> HashSet<&str> {
        if self.ids.is_empty() {
            return HashSet::new();
        }
        let asked: Vec<String> = crate::search::parse(query)
            .filters
            .into_iter()
            .filter_map(|f| match f {
                Filter::In {
                    name,
                    negate: false,
                } => Some(name.to_lowercase()),
                _ => None,
            })
            .collect();
        self.ids
            .iter()
            .map(String::as_str)
            .filter(|id| !name(id).is_some_and(|n| asked.contains(&n.to_lowercase())))
            .collect()
    }
}

/// Whether every place `file` is known to be shared in is left out. One with no known place
/// shows.
pub(crate) fn hides_file(out: &HashSet<&str>, file: &Entry) -> bool {
    !file.places.is_empty() && file.places.iter().all(|p| out.contains(p.as_str()))
}

/// What one tab has of left out channels.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Hidden {
    /// Loaded results from left out channels, hidden or shown.
    pub count: u32,
    /// The last page added no result that shows: the next one is asked by a press only.
    pub stalled: bool,
}

/// What the open search does about the channels left out.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LeftOut {
    pub messages: Hidden,
    pub files: Hidden,
    /// "Show" was pressed for this query.
    pub shown: bool,
    /// Channels are left out, and a listed file has no known place: it may be from one.
    pub unplaced: bool,
    /// Counts the changes of the list.
    pub revision: u64,
}

impl LeftOut {
    /// Another value: the rows may differ, and paging starts again.
    pub fn key(&self) -> (u64, bool) {
        (self.revision, self.shown)
    }
}

impl SearchView {
    /// What the shown tab has of left out channels.
    pub fn hidden(&self) -> Hidden {
        match self.tab {
            SearchTab::Messages => self.left_out.messages,
            SearchTab::Files => self.left_out.files,
            SearchTab::Channels | SearchTab::People => Hidden::default(),
        }
    }

    /// The line above the results, also said to a screen reader; `None` with nothing to say.
    pub fn left_out_line(&self) -> Option<String> {
        let how = if self.left_out.shown {
            "included"
        } else {
            "hidden"
        };
        let counted = match self.hidden().count {
            0 => None,
            1 => Some(format!(
                "1 loaded result from channels you left out is {how}"
            )),
            n => Some(format!(
                "{} loaded results from channels you left out are {how}",
                crate::search_tabs::grouped(n)
            )),
        };
        let unplaced = (self.tab == SearchTab::Files && self.left_out.unplaced).then(|| {
            "Slack does not say where these files were shared, \
             so some may be from channels you left out"
                .to_string()
        });
        match (counted, unplaced) {
            (Some(counted), Some(unplaced)) => Some(format!("{counted}. {unplaced}")),
            (counted, unplaced) => counted.or(unplaced),
        }
    }

    /// Every loaded result is hidden: the tab is not empty, it shows nothing.
    pub fn all_hidden(&self) -> bool {
        let rows = match self.tab {
            SearchTab::Messages => self.tabs.messages.rows.len(),
            SearchTab::Files => self.tabs.files.rows.len(),
            SearchTab::Channels | SearchTab::People => return false,
        };
        rows == 0 && !self.left_out.shown && self.hidden().count > 0
    }

    /// [`crate::TabState::wants_more`], but never by itself after a page that showed nothing.
    pub fn wants_more(&self, at_end: bool, asked: Option<u64>) -> bool {
        !self.hidden().stalled && self.current().wants_more(at_end, asked)
    }

    /// The next page waits for a press.
    pub fn offers_load_more(&self) -> bool {
        let state = self.current();
        self.hidden().stalled && state.has_more && state.status == SearchStatus::Done
    }
}

/// A channel of Preferences > Advanced: one left out, or one offered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeftOutChannel {
    pub id: String,
    /// "#name", or "Unknown channel".
    pub label: String,
}

/// What is offered at most for the typed text.
const MATCHES: usize = 8;

fn choice(c: &AcChannel) -> LeftOutChannel {
    LeftOutChannel {
        id: c.id.clone(),
        label: format!("#{}", c.name),
    }
}

/// The channels `left` out, in the order added.
pub fn left_out_channels(channels: &[AcChannel], left: &[String]) -> Vec<LeftOutChannel> {
    left.iter()
        .map(|id| {
            channels.iter().find(|c| c.id == *id).map_or_else(
                || LeftOutChannel {
                    id: id.clone(),
                    label: "Unknown channel".into(),
                },
                choice,
            )
        })
        .collect()
}

/// The joined channels, public and private, whose name holds `query` and that are not `left`
/// out: ranked as the composer's channel list ranks them. A blank `query` offers none.
pub fn left_out_matches(
    channels: &[AcChannel],
    left: &[String],
    query: &str,
) -> Vec<LeftOutChannel> {
    let query = query.trim().trim_start_matches('#').to_lowercase();
    if query.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<(u8, String, &AcChannel)> = channels
        .iter()
        .filter(|c| c.member && !left.contains(&c.id))
        .filter_map(|c| {
            let rank = score(&query, &[&c.name], true)?;
            Some((rank, c.name.to_lowercase(), c))
        })
        .collect();
    found.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    found
        .into_iter()
        .take(MATCHES)
        .map(|(_, _, c)| choice(c))
        .collect()
}

/// What is said when a channel is left out or taken back.
pub fn left_out_said(label: &str, left: bool) -> String {
    match left {
        true => format!("{label} left out of search results"),
        false => format!("{label} back in search results"),
    }
}

#[cfg(test)]
#[path = "left_out_tests.rs"]
mod tests;
