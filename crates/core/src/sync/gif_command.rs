//! The GIF picker's commands ([`super::Command::Gif`]).

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GifCommand {
    /// The GIF picker's results for `query` once typing rests, the featured GIFs when it is
    /// blank: [`super::ViewState::gifs`].
    Search { query: String },
    /// The GIF picker closed: a search that has not answered is dropped.
    Stop,
    /// Adds a GIF of the picker to composer `key` ([`crate::composer_key`], not the New message
    /// pane's), sent with its next [`super::Command::Send`]; refused with a toast next to files.
    Attach {
        key: String,
        tile: crate::gifs::GifTile,
    },
}
