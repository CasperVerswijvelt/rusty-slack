//! Copy image: which pictures have it, and what it says.

use crate::MediaKey;
use crate::media::MEDIA_MAX;
use crate::view::INLINE;
use slack_store::FileRecord;

/// The most pixels the clipboard takes (Rune's limit).
const MAX_PIXELS: u64 = 64_000_000;

pub const IMAGE_COPIED: &str = "Image copied";
pub const IMAGE_COPY_FAILED: &str = "Couldn't copy the image.";
pub const IMAGE_TOO_BIG: &str = "This image is too big to copy.";

/// A picture that can go on the clipboard.
#[derive(Debug, Clone, PartialEq)]
pub struct CopyImage {
    /// The full-size original, never a thumbnail.
    pub key: MediaKey,
    /// Over what the clipboard or the media loader takes: it says so instead of loading.
    pub too_big: bool,
}

impl CopyImage {
    pub(crate) fn new(key: MediaKey, size: Option<(u32, u32)>, bytes: Option<u64>) -> Self {
        let pixels = size.is_some_and(|(w, h)| u64::from(w) * u64::from(h) > MAX_PIXELS);
        CopyImage {
            key,
            too_big: pixels || bytes.is_some_and(|b| b > MEDIA_MAX as u64),
        }
    }

    /// A picture of a link or a block, drawn from the image itself: its size is not known here.
    pub fn for_preview(preview: &crate::ImagePreview) -> Self {
        Self::new(preview.key.clone(), None, None)
    }

    /// The original of file `f`, when it is a picture of a type the app decodes.
    pub(crate) fn for_file(f: &FileRecord) -> Option<Self> {
        f.mimetype.as_deref().filter(|m| INLINE.contains(m))?;
        let key = MediaKey(f.url_private.clone()?);
        Some(Self::new(key, f.original_w.zip(f.original_h), f.size))
    }
}

/// The "Copy image" entries of the More menu of `m`: one per picture drawn, files first, then
/// link previews and block pictures, each named when there are several.
pub fn copy_image_items(m: &crate::MessageRow, link_previews: bool) -> Vec<(String, CopyImage)> {
    let mut found: Vec<(String, CopyImage)> = m
        .files
        .iter()
        .filter_map(|f| Some((f.name.clone(), f.full.as_ref()?.copy.clone()?)))
        .collect();
    let mut add = |preview: &crate::ImagePreview, alt: Option<&str>, title: Option<String>| {
        let name = crate::a11y::picture_name(alt, title.as_deref());
        found.push((name, CopyImage::for_preview(preview)));
    };
    let attached = m.attachments.iter().filter(|a| a.drawn(link_previews));
    for a in attached {
        if let Some(p) = &a.picture {
            add(&p.preview, p.alt.as_deref(), p.title_text());
        } else {
            if let Some(p) = &a.image {
                add(p, None, a.title.as_ref().map(|t| t.0.clone()));
            }
            for p in a.blocks.iter().filter_map(crate::BlockRow::picture) {
                add(&p.preview, p.alt.as_deref(), p.title_text());
            }
        }
    }
    for p in m.blocks.iter().filter_map(crate::BlockRow::picture) {
        add(&p.preview, p.alt.as_deref(), p.title_text());
    }
    let several = found.len() > 1;
    let mut seen = std::collections::HashMap::new();
    found
        .into_iter()
        .map(|(name, copy)| {
            if !several {
                return ("Copy image".into(), copy);
            }
            let n = seen.entry(name.clone()).or_insert(0);
            *n += 1;
            match *n {
                1 => (format!("Copy image {name}"), copy),
                n => (format!("Copy image {name} {n}"), copy),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use slack_store::ThumbRecord;

    fn file(mime: &str) -> FileRecord {
        FileRecord {
            mimetype: Some(mime.into()),
            url_private: Some("https://files.example/original".into()),
            thumbs: vec![ThumbRecord {
                size: 360,
                url: "https://files.example/thumb".into(),
                w: Some(360),
                h: Some(200),
            }],
            ..FileRecord::default()
        }
    }

    #[test]
    fn only_pictures_and_always_the_original() {
        for mime in INLINE {
            let copy = CopyImage::for_file(&file(mime)).expect(mime);
            assert_eq!(copy.key.0, "https://files.example/original", "{mime}");
        }
        for mime in ["application/pdf", "video/mp4", "audio/mp4", "image/heic"] {
            assert_eq!(CopyImage::for_file(&file(mime)), None, "{mime}");
        }
        let gone = FileRecord {
            url_private: None,
            ..file("image/png")
        };
        assert_eq!(CopyImage::for_file(&gone), None);
    }

    #[test]
    fn too_big_by_pixels_or_bytes() {
        let big = |size, bytes| CopyImage::new(MediaKey("k".into()), size, bytes).too_big;
        assert!(!big(None, None));
        assert!(!big(Some((8000, 8000)), Some(MEDIA_MAX as u64)));
        assert!(big(Some((8001, 8000)), None));
        assert!(big(None, Some(MEDIA_MAX as u64 + 1)));
        assert!(big(Some((u32::MAX, u32::MAX)), None));
    }
}
