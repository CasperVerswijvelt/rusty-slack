//! The commands of a channel's bookmarks, [`crate::Command::Bookmark`].

use crate::arrange::Side;
use slack_api::BookmarkChange;

/// Rules: `sync/bookmarks.rs`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BookmarkCommand {
    /// Adds a link to `channel`, in `folder` (a bookmark id) when given. Without a `title` the
    /// link's host is its name; `emoji` as `:name:`.
    Add {
        channel: String,
        folder: Option<String>,
        title: Option<String>,
        link: String,
        emoji: Option<String>,
    },
    AddFolder {
        channel: String,
        title: String,
        emoji: Option<String>,
    },
    /// Changes the link or folder `id`; a folder takes the title only. A blank title of a link is
    /// its host.
    Edit {
        channel: String,
        id: String,
        change: BookmarkChange,
    },
    /// Removes bookmark `id` for everyone; a folder goes with its links.
    Remove { channel: String, id: String },
    /// Moves bookmark `id` next to its sibling `anchor` ([`crate::bookmark_step`] for one step).
    Move {
        channel: String,
        id: String,
        anchor: String,
        side: Side,
    },
}
