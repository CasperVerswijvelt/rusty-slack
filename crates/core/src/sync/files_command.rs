//! The commands of files, [`crate::Command::Files`].

use crate::files_filter::FilesFilter;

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
    /// Downloads file `id` of the loaded Files view, of the open search's files or of the open
    /// conversation's "Files and links" tab, as
    /// [`FilesCommand::Download`].
    DownloadViewFile { id: String },
    /// Narrows the Files view. A type or person loads at once; changed search text waits
    /// for typing to rest. An unchanged filter only retries a failed load.
    Filter(FilesFilter),
    /// [`FilesCommand::Filter`] without the wait: Return in the search field.
    FilterNow(FilesFilter),
    /// The next page of the Files view; ignored while one loads or after the last.
    LoadMore,
    /// Opens a message file `id` was shared in: in `channel` the newest, else the first in a
    /// conversation the app knows. Asks `files.info` when no share is known.
    Jump { id: String, channel: Option<String> },
    /// The people of the Files view's person filter for `text`, in
    /// [`crate::FilesBar::people`].
    People { text: String },
}
