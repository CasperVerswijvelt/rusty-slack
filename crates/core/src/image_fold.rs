//! The title line over a message's uploaded images: one line with a caret that folds them all.

use crate::FileRow;

/// The fold id of a message's files: one for all of them, so folded state outlives a file being
/// added or removed.
pub const FILES_FOLD_ID: &str = "files";

/// `/collapse` or `/expand` of a conversation's pictures.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoldAll {
    /// Larger than every earlier one's: a new value is a new command.
    pub seq: u64,
    pub channel: String,
    pub folded: bool,
}

/// The line over the image files of a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageFold {
    /// The file's name for one image, "N images" for several (other files are not counted).
    pub title: String,
    /// Index in the message's files of the first image: the line sits above it.
    pub first: usize,
}

/// The title line for the image files (those with an inline preview, clips aside) among `files`; `None`
/// without one.
pub fn image_fold(files: &[FileRow]) -> Option<ImageFold> {
    let mut images = files
        .iter()
        .enumerate()
        .filter(|(_, f)| f.preview.is_some() && f.clip.is_none());
    let (first, f) = images.next()?;
    let more = images.count();
    let title = if more == 0 {
        f.name.clone()
    } else {
        format!("{} images", more + 1)
    };
    Some(ImageFold { title, first })
}
