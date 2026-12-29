//! GIFs from Slack's picker (Giphy): what the picker shows, and the attachment a sent one is
//! drawn from. The calls are `sync/gifs.rs`; the GIFs waiting in a composer are kept with its
//! files ([`crate::PendingStrip`]).

use crate::media::MediaKey;
use crate::rows::content::media_key;
use slack_api::Gif;
use slack_store::{AttachmentRecord, BlockRecord, BlockTextRecord};

/// One GIF of the picker's grid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GifTile {
    /// What [`crate::Command::AttachGif`] takes.
    pub gif: Gif,
    /// Its picture, the same one its message shows.
    pub picture: MediaKey,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GifStatus {
    Loading,
    Ready,
    Failed,
}

/// The answer to the last [`crate::Command::SearchGifs`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GifResults {
    /// Trimmed; empty for the featured GIFs.
    pub query: String,
    pub status: GifStatus,
    /// Empty unless `status` is `Ready`.
    pub tiles: Vec<GifTile>,
}

/// `/gif`: open the picker of composer `key` on `query`, once per `seq`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GifOpen {
    pub seq: u64,
    pub key: String,
    pub query: String,
    /// The channel of the window it was sent from; `None` for the main one.
    pub window: Option<String>,
}

/// The tiles for `gifs`; one whose URL cannot be loaded is skipped.
pub(crate) fn tiles(gifs: Vec<Gif>) -> Vec<GifTile> {
    gifs.into_iter()
        .filter_map(|gif| {
            let picture = media_key(&gif.url)?;
            Some(GifTile { gif, picture })
        })
        .collect()
}

/// `gif` as the attachment of its message, for the row shown until Slack answers.
pub(crate) fn attachment(gif: &Gif) -> AttachmentRecord {
    AttachmentRecord {
        blocks: vec![BlockRecord::Image {
            url: gif.url.clone(),
            alt: Some(gif.alt.clone()),
            title: Some(BlockTextRecord {
                text: "GIF".into(),
                mrkdwn: false,
                emoji: true,
            }),
            width: Some(gif.width),
            height: Some(gif.height),
        }],
        ..AttachmentRecord::default()
    }
}
