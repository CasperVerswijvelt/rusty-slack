//! The commands of files, [`crate::Command::Files`].

use crate::arrange::Side;
use crate::files_filter::FilesFilter;
use crate::files_recent::FilesTab;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FilesCommand {
    /// Saves file `file_id` of loaded message `ts` to the downloads folder;
    /// [`ViewState::downloads`] tracks it. Sent again after `Done`, it saves another copy
    /// (`name (1)`): the app disables the button once done.
    Download {
        channel: String,
        ts: String,
        file_id: String,
    },
    /// Saves every downloadable file of message `ts`, one after another, skipping those still
    /// on disk, with one toast for all. [`ViewState::download_all`] says whether to offer it.
    DownloadAll { channel: String, ts: String },
    /// Opens the file saved for `file_id` with the system's app, or shows it in the file
    /// manager when `reveal`. Only a file this app saved in the downloads folder is opened;
    /// one gone from disk leaves [`ViewState::downloads`] (the card offers Download again).
    OpenDownload { file_id: String, reveal: bool },
    /// Shows the folder downloads are saved in, in the system's file manager.
    OpenDownloadsFolder,
    /// Downloads file `id` of the loaded Files view, of the open search's files or of the open
    /// conversation's "Files and links" tab, as
    /// [`FilesCommand::Download`].
    DownloadViewFile { id: String },
    /// Deletes your own file `id` for everyone, where [`crate::FileRow::can_delete`] or
    /// [`crate::FileItem::can_delete`]: it leaves messages and lists at once, and comes back with
    /// a toast when Slack refuses. A downloaded copy stays.
    Delete { id: String },
    /// Narrows the Files view. A type or person loads at once; changed search text waits
    /// for typing to rest. An unchanged filter only retries a failed load.
    Filter(FilesFilter),
    /// [`FilesCommand::Filter`] without the wait: Return in the search field.
    FilterNow(FilesFilter),
    /// Shows the other list of the Files view. It opens on [`FilesTab::Recent`] when a file
    /// was looked at, else on [`FilesTab::All`].
    Tab(FilesTab),
    /// File `id` was looked at (the large view, its page in the browser): it goes to the top of
    /// "Recently viewed", as after a download or an open. An id that is no file's is ignored.
    Looked { id: String },
    /// The next page of the Files view; ignored while one loads or after the last.
    LoadMore,
    /// Opens a message file `id` was shared in: in `channel` the newest, else the first in a
    /// conversation the app knows. Asks `files.info` when no share is known.
    Jump { id: String, channel: Option<String> },
    /// The people of the Files view's person filter for `text`, in
    /// [`crate::FilesBar::people`].
    People { text: String },
    /// The name and description of pending file `local_id`, as typed: a blank name is the
    /// file's own, a left out extension comes back. A changed description uploads the file
    /// again. Only while [`crate::PendingFileRow::can_edit`]; a toast says when it came too
    /// late or the description is too long ([`crate::description_problem`]).
    EditPending {
        local_id: u64,
        title: String,
        /// Ignored without [`crate::PendingFileRow::can_describe`].
        description: String,
    },
    /// Moves pending file `local_id` to `side` of file `anchor` of its strip, while
    /// [`crate::PendingFileRow::can_move`]. [`crate::PendingStrip::step`] and
    /// [`crate::PendingStrip::move_beside`] make it.
    MovePending {
        local_id: u64,
        anchor: u64,
        side: Side,
    },
    /// The New message pane is on screen: files an earlier run left in it go up.
    NewMessageShown,
    /// The workspace came on screen for the first time or again: restored files go up as their
    /// boxes show.
    WindowOpened,
}
