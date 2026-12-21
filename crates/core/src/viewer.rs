//! The full-window image viewer: which file is open, and the size the image is drawn at.

use crate::view::INLINE;
use crate::{FileRow, MediaKey};
use slack_store::FileRecord;

/// The most an original may weigh to be decoded for the viewer when Slack gave no thumbnail.
const MAX_ORIGINAL_BYTES: u64 = 8 * 1024 * 1024;
/// The most pixels such an original may have (width x height).
const MAX_ORIGINAL_PIXELS: u64 = 24_000_000;

/// The full-size image of a file: what to load and its natural size in px.
#[derive(Debug, Clone, PartialEq)]
pub struct FullImage {
    pub key: MediaKey,
    pub w: u32,
    pub h: u32,
}

/// The original of an inline mimetype, with its size in px, while it is small: a known size under
/// [`MAX_ORIGINAL_BYTES`] and [`MAX_ORIGINAL_PIXELS`]. The one rule for the inline preview and
/// the viewer: nothing bigger is ever decoded, and a file over it shows as a card.
pub(crate) fn small_original(f: &FileRecord) -> Option<(String, (u32, u32))> {
    let mime = f.mimetype.as_deref()?;
    let (w, h) = f.original_w.zip(f.original_h)?;
    let small = f.size.is_some_and(|b| b <= MAX_ORIGINAL_BYTES)
        && u64::from(w) * u64::from(h) <= MAX_ORIGINAL_PIXELS;
    (INLINE.contains(&mime) && small).then_some((f.url_private.clone()?, (w, h)))
}

/// The viewer's image: the largest thumbnail with its size, else the small original. When the
/// inline preview is that original, the viewer reuses its key, so nothing decodes twice.
pub(crate) fn full(f: &FileRecord) -> Option<FullImage> {
    if !f.mimetype.as_deref()?.starts_with("image/") {
        return None;
    }
    let (url, (w, h)) = f
        .thumbs
        .iter()
        .filter_map(|t| Some((t.size, t.url.clone(), t.w.zip(t.h)?)))
        .max_by_key(|(size, ..)| *size)
        .map(|(_, url, dims)| (url, dims))
        .or_else(|| small_original(f))?;
    (w > 0 && h > 0).then_some(FullImage {
        key: MediaKey(url),
        w,
        h,
    })
}

/// The image open in the viewer, with what its top bar shows.
#[derive(Debug, Clone, PartialEq)]
pub struct ImageViewer {
    /// [`crate::Command::Download`] names the file by these three.
    pub channel: String,
    pub ts: String,
    pub file_id: String,
    pub sender: String,
    pub name: String,
    /// The full-size image, through the one media cache.
    pub key: MediaKey,
    /// Its natural size in px.
    pub w: u32,
    pub h: u32,
    /// The inline preview, drawn while the full image loads.
    pub placeholder: Option<MediaKey>,
}

impl ImageViewer {
    /// The viewer for file `f` of the message `ts` by `sender` in `channel`. `None` when it
    /// cannot open: no channel, the message is not sent yet, or `f` has no image to show.
    pub fn open(
        channel: Option<&str>,
        ts: &str,
        sender: &str,
        sent: bool,
        f: &FileRow,
    ) -> Option<Self> {
        let full = f.full.as_ref().filter(|_| sent)?;
        Some(ImageViewer {
            channel: channel?.to_string(),
            ts: ts.to_string(),
            file_id: f.id.clone(),
            sender: sender.to_string(),
            name: f.name.clone(),
            key: full.key.clone(),
            w: full.w,
            h: full.h,
            placeholder: f.preview.as_ref().map(|p| p.key.clone()),
        })
    }

    /// The size the image is drawn at inside `avail`: see [`fit_image`].
    pub fn fitted(&self, avail: (f32, f32)) -> (f32, f32) {
        fit_image((self.w, self.h), avail)
    }
}

/// The size an image of `natural` px is drawn at inside `avail`: fitted, aspect kept, never
/// larger than natural. A size with a zero side gives zero.
pub fn fit_image(natural: (u32, u32), avail: (f32, f32)) -> (f32, f32) {
    let (w, h) = (natural.0 as f32, natural.1 as f32);
    if w <= 0.0 || h <= 0.0 || avail.0 <= 0.0 || avail.1 <= 0.0 {
        return (0.0, 0.0);
    }
    let scale = (avail.0 / w).min(avail.1 / h).min(1.0);
    (w * scale, h * scale)
}

#[cfg(test)]
mod tests {
    use super::*;
    use slack_store::ThumbRecord;

    #[test]
    fn fit_shrinks_to_the_limiting_side_and_keeps_aspect() {
        assert_eq!(fit_image((2000, 1000), (1000.0, 800.0)), (1000.0, 500.0));
        assert_eq!(fit_image((1000, 2000), (1000.0, 800.0)), (400.0, 800.0));
    }

    #[test]
    fn fit_never_upscales() {
        assert_eq!(fit_image((300, 200), (1000.0, 800.0)), (300.0, 200.0));
    }

    #[test]
    fn fit_of_nothing_is_nothing() {
        assert_eq!(fit_image((0, 200), (1000.0, 800.0)), (0.0, 0.0));
        assert_eq!(fit_image((300, 200), (0.0, 800.0)), (0.0, 0.0));
    }

    fn file(full: Option<FullImage>) -> FileRow {
        FileRow {
            id: "F1".into(),
            name: "cat.png".into(),
            size_label: String::new(),
            kind_label: String::new(),
            info: String::new(),
            preview: None,
            full,
        }
    }

    fn some_full() -> Option<FullImage> {
        Some(FullImage {
            key: MediaKey("k".into()),
            w: 720,
            h: 480,
        })
    }

    #[test]
    fn open_takes_the_full_image_and_names_the_sender() {
        let f = file(some_full());
        let v = ImageViewer::open(Some("C1"), "1.1", "Ada", true, &f).unwrap();
        assert_eq!(
            (v.channel.as_str(), v.ts.as_str(), v.file_id.as_str()),
            ("C1", "1.1", "F1")
        );
        assert_eq!((v.sender.as_str(), v.name.as_str()), ("Ada", "cat.png"));
        assert_eq!((v.key, v.w, v.h), (MediaKey("k".into()), 720, 480));
    }

    #[test]
    fn it_does_not_open_without_an_image_a_channel_or_a_sent_message() {
        let open = |c, sent, f: &FileRow| ImageViewer::open(c, "1.1", "Ada", sent, f);
        assert!(open(Some("C1"), true, &file(None)).is_none());
        assert!(open(None, true, &file(some_full())).is_none());
        assert!(open(Some("C1"), false, &file(some_full())).is_none());
    }

    fn record() -> FileRecord {
        FileRecord {
            id: "F1".into(),
            name: None,
            title: None,
            mimetype: Some("image/png".into()),
            filetype: Some("png".into()),
            size: Some(100_000),
            url_private: Some("https://files/orig.png".into()),
            url_private_download: None,
            thumbs: Vec::new(),
            original_w: Some(1600),
            original_h: Some(1200),
        }
    }

    fn thumb(size: u32, w: Option<u32>) -> ThumbRecord {
        ThumbRecord {
            size,
            url: format!("https://files/t{size}.png"),
            w,
            h: w.map(|w| w * 3 / 4),
        }
    }

    #[test]
    fn full_is_the_largest_thumbnail_with_its_size() {
        let mut f = record();
        f.thumbs = vec![
            thumb(360, Some(360)),
            thumb(720, Some(720)),
            thumb(480, Some(480)),
        ];
        let got = full(&f).unwrap();
        assert_eq!(got.key, MediaKey("https://files/t720.png".into()));
        assert_eq!((got.w, got.h), (720, 540));
    }

    #[test]
    fn full_skips_a_larger_thumbnail_without_a_size() {
        let mut f = record();
        f.thumbs = vec![thumb(360, Some(360)), thumb(720, None)];
        let got = full(&f).unwrap();
        assert_eq!(got.key, MediaKey("https://files/t360.png".into()));
        assert_eq!((got.w, got.h), (360, 270));
    }

    #[test]
    fn full_falls_back_to_a_small_original() {
        let f = record();
        let got = full(&f).unwrap();
        assert_eq!(got.key, MediaKey("https://files/orig.png".into()));
        assert_eq!((got.w, got.h), (1600, 1200));
        // A thumbnail without a size is as good as none.
        let mut f = record();
        f.thumbs = vec![thumb(720, None)];
        assert_eq!(
            full(&f).unwrap().key,
            MediaKey("https://files/orig.png".into())
        );
    }

    #[test]
    fn full_never_decodes_a_big_or_unsized_original() {
        let mut pixels = record();
        pixels.original_w = Some(8000);
        pixels.original_h = Some(6000);
        assert!(full(&pixels).is_none());
        let mut bytes = record();
        bytes.size = Some(16 * 1024 * 1024);
        assert!(full(&bytes).is_none());
        let mut unknown = record();
        unknown.size = None;
        assert!(full(&unknown).is_none());
        let mut svg = record();
        svg.mimetype = Some("image/svg+xml".into());
        assert!(full(&svg).is_none());
        let mut text = record();
        text.mimetype = Some("text/plain".into());
        assert!(full(&text).is_none());
    }

    #[test]
    fn a_big_original_without_thumbnails_is_a_card_not_an_inline_image() {
        let mut big = record();
        big.original_w = Some(8000);
        big.original_h = Some(6000);
        let row = crate::view::file_row(&big);
        assert!(row.preview.is_none() && row.full.is_none());
        let mut heavy = record();
        heavy.size = Some(16 * 1024 * 1024);
        let row = crate::view::file_row(&heavy);
        assert!(row.preview.is_none() && row.full.is_none());
    }

    #[test]
    fn a_small_original_is_the_preview_and_the_viewer_reuses_its_key() {
        let row = crate::view::file_row(&record());
        let key = row.preview.expect("an inline preview").key;
        assert_eq!(key, MediaKey("https://files/orig.png".into()));
        assert_eq!(row.full.expect("a viewer image").key, key);
    }
}
