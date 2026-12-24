//! Channel bookmarks (D14): the bar's chips, a link check for adding one, and the per-channel
//! lists. Loaded with the channel's open, once per channel per run, and again on bookmark events.

use crate::custom_emoji::CustomTarget;
use crate::media::MediaKey;
use crate::mrkdwn::{EmojiRef, emoji_ref_with};
use crate::sync::ViewState;
use slack_api::Bookmark;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Whether bookmarks can be put in another order on a real account: Slack documents no call for
/// it, and `bookmarks.reorder` is web-only with guessed arguments. The request must be added to
/// `slack-api` from the probe before this is turned on.
pub const BOOKMARK_ORDER_AVAILABLE: bool = false;

/// What a chip shows before its title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BookmarkIcon {
    Emoji(EmojiRef),
    /// The site's icon, through the image proxy when its host is not a Slack one.
    Image(MediaKey),
}

/// One chip of the bookmarks bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookmarkRow {
    pub id: String,
    pub title: String,
    /// Opened in the browser; a bookmark without one (a file, a message) is not clickable.
    pub link: Option<String>,
    pub icon: Option<BookmarkIcon>,
}

/// The result of the last [`BookmarkCommand::Add`](crate::BookmarkCommand::Add): the form closes
/// when `seq` moves and `error` is `None`, and shows `error` otherwise.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookmarkAdd {
    pub seq: u64,
    pub error: Option<String>,
}

/// The id prefix of a bookmark shown before Slack confirmed it.
const LOCAL: &str = "local-";
/// Sorts after every rank Slack gives.
const LAST_RANK: &str = "~";

/// A chip's bookmark: its link and its title (the host when `title` is blank), or why the link
/// cannot be added. Only http and https links are accepted.
pub(crate) fn check_link(link: &str, title: Option<&str>) -> Result<(String, String), String> {
    let link = link.trim();
    let url = url::Url::parse(link)
        .ok()
        .filter(|u| matches!(u.scheme(), "http" | "https"))
        .filter(|u| u.host_str().is_some_and(|h| !h.is_empty()))
        .ok_or_else(|| "Enter a link that starts with http:// or https://".to_string())?;
    let title = title
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| url.host_str().unwrap_or_default().to_string());
    Ok((link.to_string(), title))
}

/// Top-level bookmarks in the order given (rank order); folder children stay out (D14).
fn rows(list: &[Bookmark], custom: &impl Fn(&str) -> Option<CustomTarget>) -> Vec<BookmarkRow> {
    list.iter()
        .filter(|b| b.parent_id.is_none())
        .map(|b| BookmarkRow {
            id: b.id.clone(),
            title: b.title.clone(),
            link: b.link.clone().filter(|l| !l.is_empty()),
            icon: icon(b, custom),
        })
        .collect()
}

fn icon(b: &Bookmark, custom: &impl Fn(&str) -> Option<CustomTarget>) -> Option<BookmarkIcon> {
    let name = b.emoji.as_deref().map(|e| e.trim_matches(':'));
    if let Some(name) = name.filter(|n| !n.is_empty()) {
        return Some(BookmarkIcon::Emoji(emoji_ref_with(name, |n| custom(n))));
    }
    let url = b.icon_url.as_deref().filter(|u| !u.is_empty())?;
    crate::rows::content::media_key(url).map(BookmarkIcon::Image)
}

#[derive(Default)]
struct Entry {
    list: Vec<Bookmark>,
    /// Built with this emoji generation.
    built: Option<(u64, Arc<Vec<BookmarkRow>>)>,
}

#[derive(Default)]
pub(crate) struct Bookmarks {
    map: HashMap<String, Entry>,
    requested: HashSet<String>,
    /// Channels with an event refetch waiting to run.
    refetch: HashSet<String>,
    next_local: u64,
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

    /// Replaces the list with Slack's; bookmarks still waiting for Slack's answer stay at the end.
    pub fn set(&mut self, channel: &str, mut list: Vec<Bookmark>) {
        let e = self.map.entry(channel.to_string()).or_default();
        let waiting = e
            .list
            .iter()
            .filter(|b| b.id.starts_with(LOCAL))
            .filter(|l| {
                // Slack's list already has it (the event came first).
                !list.iter().any(|b| b.link == l.link && b.title == l.title)
            });
        list.extend(waiting.cloned().collect::<Vec<_>>());
        e.list = list;
        e.built = None;
    }

    /// Shows a link at the end, or in folder `parent`, at once; returns its temporary id.
    pub fn add_local(
        &mut self,
        channel: &str,
        title: &str,
        link: &str,
        emoji: Option<String>,
        parent: Option<String>,
    ) -> String {
        self.next_local += 1;
        let id = format!("{LOCAL}{}", self.next_local);
        let e = self.map.entry(channel.to_string()).or_default();
        e.list.push(Bookmark {
            id: id.clone(),
            title: title.into(),
            link: Some(link.into()),
            emoji,
            icon_url: None,
            kind: "link".into(),
            rank: LAST_RANK.into(),
            parent_id: parent,
        });
        e.built = None;
        id
    }

    /// Slack confirmed `local`: it becomes Slack's bookmark, or stays as it was without one.
    pub fn confirm(&mut self, channel: &str, local: &str, real: Option<Bookmark>) {
        let Some(e) = self.map.get_mut(channel) else {
            return;
        };
        let Some(real) = real else { return };
        if e.list.iter().any(|b| b.id == real.id) {
            // A refetch brought it already.
            e.list.retain(|b| b.id != local);
        } else if let Some(b) = e.list.iter_mut().find(|b| b.id == local) {
            *b = Bookmark {
                rank: LAST_RANK.into(),
                ..real
            };
        }
        e.built = None;
    }

    /// Slack refused `local`: it goes.
    pub fn drop_local(&mut self, channel: &str, local: &str) {
        if let Some(e) = self.map.get_mut(channel) {
            e.list.retain(|b| b.id != local);
            e.built = None;
        }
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
                let built = Arc::new(rows(&e.list, &custom));
                e.built = Some((emoji_gen, built.clone()));
                built
            }
        }
    }
}

/// The bar came (`Some(true)`) or went (`Some(false)`) in the conversation already open, over
/// message rows that must hold their place. `None` otherwise: opening another conversation, or
/// one still loading, has nothing to hold.
pub fn bar_change(before: &ViewState, after: &ViewState) -> Option<bool> {
    change(
        before.selected == after.selected && !before.messages.is_empty(),
        !before.bookmarks.is_empty(),
        !after.bookmarks.is_empty(),
    )
}

fn change(same_rows: bool, had: bool, has: bool) -> Option<bool> {
    (same_rows && had != has).then_some(has)
}

/// How many chips of `widths` (each with its trailing gap) show in `avail`. All of them when they
/// fit; else as many as fit beside the "More" chip of width `more_w`.
pub fn split_visible(widths: &[f32], avail: f32, more_w: f32) -> usize {
    if widths.iter().sum::<f32>() <= avail {
        return widths.len();
    }
    let room = avail - more_w;
    let mut used = 0.0;
    widths
        .iter()
        .take_while(|w| {
            used += **w;
            used <= room
        })
        .count()
}

#[cfg(test)]
mod tests {
    use super::{change, split_visible};

    #[test]
    fn the_bar_changes_only_over_the_rows_already_open() {
        assert_eq!(change(true, false, true), Some(true));
        assert_eq!(change(true, true, false), Some(false));
        assert_eq!(change(true, true, true), None);
        assert_eq!(change(true, false, false), None);
        assert_eq!(change(false, false, true), None);
    }

    #[test]
    fn all_fit_shows_all() {
        assert_eq!(split_visible(&[40.0, 50.0], 100.0, 30.0), 2);
        assert_eq!(split_visible(&[], 0.0, 30.0), 0);
    }

    #[test]
    fn exact_fit_shows_all_without_more() {
        assert_eq!(split_visible(&[40.0, 60.0], 100.0, 30.0), 2);
    }

    #[test]
    fn none_fit() {
        assert_eq!(split_visible(&[80.0, 50.0], 100.0, 30.0), 0);
        assert_eq!(split_visible(&[200.0], 100.0, 30.0), 0);
    }

    #[test]
    fn one_too_many_reserves_more() {
        // 40+40+40 > 100; with More (30) only 70 is left: two chips would be 80.
        assert_eq!(split_visible(&[40.0, 40.0, 40.0], 100.0, 30.0), 1);
        assert_eq!(split_visible(&[30.0, 30.0, 50.0], 100.0, 30.0), 2);
    }
}
