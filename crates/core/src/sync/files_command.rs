//! The commands of files, [`crate::Command::Files`].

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
    /// Opens the file saved for `file_id` with the system's app, or shows it in the file
    /// manager when `reveal`. Only a file this app saved in the downloads folder is opened;
    /// one gone from disk leaves [`ViewState::downloads`] (the card offers Download again).
    OpenDownload { file_id: String, reveal: bool },
    /// Downloads file `id` of the loaded Files view or of the open search's files, as
    /// [`FilesCommand::Download`].
    DownloadViewFile { id: String },
}
