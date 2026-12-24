//! Channel bookmarks (D14): the bar's chips with their folders, the checks of the forms, and the
//! per-channel lists (`lists.rs`). Loaded with the channel's open, once per channel per run, and
//! again on bookmark events.

mod lists;

pub(crate) use lists::{Bookmarks, Call, Change, Job, Patch};

use crate::arrange::{Side, stepped};
use crate::custom_emoji::CustomTarget;
use crate::media::MediaKey;
use crate::mrkdwn::{EmojiRef, emoji_ref_with};
use crate::sync::ViewState;
use slack_api::{Bookmark, BookmarkChange};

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BookmarkKind {
    Link,
    /// Opens a menu of its [`BookmarkRow::children`].
    Folder,
    /// A file, a message and the like: removed and moved, never edited.
    Other,
}

/// One chip of the bookmarks bar, or one bookmark in a folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookmarkRow {
    pub id: String,
    pub title: String,
    /// Opened in the browser; a bookmark without one (a file, a message) is not clickable.
    pub link: Option<String>,
    pub icon: Option<BookmarkIcon>,
    pub kind: BookmarkKind,
    /// What a folder holds, in order; empty for the rest.
    pub children: Vec<BookmarkRow>,
    /// Takes [`BookmarkCommand::Edit`](crate::BookmarkCommand::Edit): a folder its name only.
    pub editable: bool,
    /// A change to it waits for Slack's answer.
    pub pending: bool,
}

/// The result of the last add, add folder or edit ([`BookmarkCommand`](crate::BookmarkCommand)):
/// the form closes when `seq` moves and `error` is `None`, and shows `error` otherwise.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookmarkAdd {
    pub seq: u64,
    pub error: Option<String>,
}

/// The kinds of `Bookmark::kind` this app makes.
const LINK: &str = "link";
const FOLDER: &str = "local_folder";
/// In characters.
const TITLE_MAX: usize = 256;
const LINK_MAX: usize = 2048;

/// The anchor and side of a [`BookmarkCommand::Move`](crate::BookmarkCommand::Move) one step to
/// the left or right, on the bar or in the bookmark's folder; `None` at the end.
pub fn bookmark_step(rows: &[BookmarkRow], id: &str, left: bool) -> Option<(String, Side)> {
    let holds = |list: &[BookmarkRow]| list.iter().any(|b| b.id == id);
    let list = if holds(rows) {
        rows
    } else {
        &rows.iter().find(|b| holds(&b.children))?.children
    };
    let ids: Vec<String> = list.iter().map(|b| b.id.clone()).collect();
    stepped(&ids, &id.to_string(), left)
}

/// Bookmark `id`, on the bar or in a folder.
pub fn bookmark_find<'a>(rows: &'a [BookmarkRow], id: &str) -> Option<&'a BookmarkRow> {
    let inside = rows.iter().flat_map(|b| &b.children);
    rows.iter().chain(inside).find(|b| b.id == id)
}

/// Whether a menu built from `a` still says what `b` holds: the same bookmarks in the same
/// places with the same names and links. A write that starts or ends does not count.
pub fn same_bookmarks(a: &[BookmarkRow], b: &[BookmarkRow]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(a, b)| {
            (&a.id, &a.title, &a.link, a.kind) == (&b.id, &b.title, &b.link, b.kind)
                && same_bookmarks(&a.children, &b.children)
        })
}

/// The question asked before `b` is removed.
pub fn bookmark_remove_title(b: &BookmarkRow) -> &'static str {
    match b.kind {
        BookmarkKind::Folder => "Remove this folder?",
        _ => "Remove this bookmark?",
    }
}

/// What removing `b` takes away, asked before it is done.
pub fn bookmark_remove_words(b: &BookmarkRow) -> String {
    let what = match (b.kind, b.children.len()) {
        (BookmarkKind::Folder, 0) => {
            return "The folder is removed from the channel for everyone.".into();
        }
        (BookmarkKind::Folder, 1) => "The folder and the 1 bookmark in it are".into(),
        (BookmarkKind::Folder, n) => format!("The folder and the {n} bookmarks in it are"),
        _ => "It is".to_string(),
    };
    format!("{what} removed from the channel for everyone.")
}

/// A bookmark's link and its title (the host when `title` is blank), or why it cannot be saved.
/// Only http and https links are accepted.
pub(crate) fn check_link(link: &str, title: Option<&str>) -> Result<(String, String), String> {
    let link = link.trim();
    let url = url::Url::parse(link)
        .ok()
        .filter(|u| matches!(u.scheme(), "http" | "https"))
        .filter(|u| u.host_str().is_some_and(|h| !h.is_empty()))
        .ok_or_else(|| "Enter a link that starts with http:// or https://".to_string())?;
    if link.chars().count() > LINK_MAX {
        return Err(format!("Use a link of at most {LINK_MAX} characters."));
    }
    let title = match title.map(str::trim).filter(|t| !t.is_empty()) {
        Some(title) => check_title(title)?,
        None => url.host_str().unwrap_or_default().to_string(),
    };
    Ok((link.to_string(), title))
}

/// The trimmed name, which a folder needs, or why it cannot be saved.
pub(crate) fn check_title(title: &str) -> Result<String, String> {
    let title = title.trim();
    match title.chars().count() {
        0 => Err("Enter a name.".into()),
        n if n > TITLE_MAX => Err(format!("Use a name of at most {TITLE_MAX} characters.")),
        _ => Ok(title.to_string()),
    }
}

/// What `change` changes of `b`, `None` when nothing, or why it cannot be saved. A folder takes
/// a name only.
pub(crate) fn check_edit(b: &Bookmark, change: &BookmarkChange) -> Result<Option<Patch>, String> {
    let patch = match kind(b) {
        BookmarkKind::Other => return Err("This bookmark can't be edited.".into()),
        BookmarkKind::Folder => Patch {
            title: Some(check_title(&change.title)?),
            ..Patch::default()
        },
        BookmarkKind::Link => {
            let link = change.link.as_deref().or(b.link.as_deref());
            let (link, title) = check_link(link.unwrap_or_default(), Some(&change.title))?;
            Patch {
                title: Some(title),
                link: Some(link),
                emoji: change.emoji.clone(),
            }
        }
    };
    let patch = Patch {
        title: patch.title.filter(|t| *t != b.title),
        link: patch.link.filter(|l| b.link.as_ref() != Some(l)),
        emoji: patch
            .emoji
            .filter(|e| e.as_str() != b.emoji.as_deref().unwrap_or_default()),
    };
    Ok((patch != Patch::default()).then_some(patch))
}

fn kind(b: &Bookmark) -> BookmarkKind {
    match b.kind.as_str() {
        LINK => BookmarkKind::Link,
        FOLDER => BookmarkKind::Folder,
        _ => BookmarkKind::Other,
    }
}

/// The folder `b` shows in. `None` is the bar, also for a child whose folder is not listed there.
fn folder_of<'a>(list: &'a [Bookmark], b: &Bookmark) -> Option<&'a str> {
    let folder = |id: &str| list.iter().find(|f| f.id == id && f.kind == FOLDER);
    let parent = folder(b.parent_id.as_deref()?)?;
    let nested = parent.parent_id.as_deref().and_then(folder).is_some();
    (!nested).then_some(parent.id.as_str())
}

/// The bar's chips in the order given (rank order), each folder with its bookmarks. `pending`:
/// the ids with a change under way.
fn rows(
    list: &[Bookmark],
    pending: &[&str],
    custom: &impl Fn(&str) -> Option<CustomTarget>,
) -> Vec<BookmarkRow> {
    let level = |folder: Option<&str>| {
        let here = list.iter().filter(move |b| folder_of(list, b) == folder);
        here.map(|b| {
            let kind = kind(b);
            BookmarkRow {
                id: b.id.clone(),
                title: b.title.clone(),
                link: b.link.clone().filter(|l| !l.is_empty()),
                icon: icon(b, custom),
                kind,
                children: Vec::new(),
                editable: kind != BookmarkKind::Other,
                pending: pending.contains(&b.id.as_str()),
            }
        })
        .collect::<Vec<_>>()
    };
    let mut bar = level(None);
    for f in bar.iter_mut().filter(|f| f.kind == BookmarkKind::Folder) {
        f.children = level(Some(&f.id));
    }
    bar
}

fn icon(b: &Bookmark, custom: &impl Fn(&str) -> Option<CustomTarget>) -> Option<BookmarkIcon> {
    let name = b.emoji.as_deref().map(|e| e.trim_matches(':'));
    if let Some(name) = name.filter(|n| !n.is_empty()) {
        return Some(BookmarkIcon::Emoji(emoji_ref_with(name, |n| custom(n))));
    }
    let url = b.icon_url.as_deref().filter(|u| !u.is_empty())?;
    crate::rows::content::media_key(url).map(BookmarkIcon::Image)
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
    use super::{
        BookmarkKind, BookmarkRow, bookmark_remove_words, change, same_bookmarks, split_visible,
    };

    fn row(id: &str, kind: BookmarkKind, children: Vec<BookmarkRow>) -> BookmarkRow {
        BookmarkRow {
            id: id.into(),
            title: id.into(),
            link: None,
            icon: None,
            kind,
            children,
            editable: true,
            pending: false,
        }
    }

    #[test]
    fn a_pending_write_leaves_a_menu_current_and_a_change_does_not() {
        let link = || row("a", BookmarkKind::Link, Vec::new());
        let was = [row("f", BookmarkKind::Folder, vec![link()])];
        let mut now = was.clone();
        now[0].pending = true;
        now[0].children[0].pending = true;
        assert!(same_bookmarks(&was, &now));
        now[0].children[0].title = "b".into();
        assert!(!same_bookmarks(&was, &now));
        now[0].children.clear();
        assert!(!same_bookmarks(&was, &now));
    }

    #[test]
    fn the_remove_question_counts_what_goes() {
        let link = || row("a", BookmarkKind::Link, Vec::new());
        let folder = |n| row("f", BookmarkKind::Folder, (0..n).map(|_| link()).collect());
        let end = " removed from the channel for everyone.";
        assert_eq!(bookmark_remove_words(&link()), format!("It is{end}"));
        assert_eq!(
            bookmark_remove_words(&folder(0)),
            "The folder is removed from the channel for everyone."
        );
        assert_eq!(
            bookmark_remove_words(&folder(1)),
            format!("The folder and the 1 bookmark in it are{end}")
        );
        assert_eq!(
            bookmark_remove_words(&folder(2)),
            format!("The folder and the 2 bookmarks in it are{end}")
        );
    }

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
