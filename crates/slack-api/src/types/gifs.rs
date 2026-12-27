//! The GIF picker's results (`gif.featured`, `gif.search`) and the attachment a picked GIF is
//! sent as.

use serde_json::{Value, json};

use super::value::{int_of, items, list_at, list_of, need_obj, need_str, num_at, str_at};

/// One GIF of the picker: the small animated rendition (200 px wide), which is also the one a
/// message carries.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Gif {
    pub url: String,
    /// What it shows, in words; "GIF" when Slack sends none.
    pub alt: String,
    pub width: u32,
    pub height: u32,
    pub bytes: u64,
}

impl Gif {
    /// The GIFs of a reply, in its order; one without a small rendition is skipped. `None`
    /// when the reply has no list of them, or none in it can be read.
    pub(crate) fn list_from(body: &Value) -> Option<Vec<Self>> {
        let gifs = list_of(body.get("gifs")?)?;
        let none = gifs.is_empty();
        let read = items(gifs, "gifs", Self::from_value);
        (none || !read.is_empty()).then_some(read)
    }

    fn from_value(v: &Value) -> Option<Self> {
        let small = need_obj(need_obj(v, "media_formats")?, "tinygif")?;
        let dims = list_at(small, "dims");
        let side = |i: usize| u32::try_from(int_of(dims.get(i)?)?).ok();
        Some(Self {
            url: need_str(small, "url")?,
            alt: str_at(v, "content_description").unwrap_or_else(|| "GIF".into()),
            // The small rendition is 200 px wide.
            width: side(0).unwrap_or(200),
            height: side(1).unwrap_or(200),
            bytes: num_at(small, "size").unwrap_or(0),
        })
    }

    /// The message attachment that shows it: one image block, as the web client sends it.
    pub(crate) fn attachment(&self) -> Value {
        json!({"blocks": [{
            "type": "image",
            "image_url": self.url,
            "alt_text": self.alt,
            "image_width": self.width,
            "image_height": self.height,
            "image_bytes": self.bytes,
            "is_animated": true,
            "fallback": self.alt,
            "title": {"type": "plain_text", "text": "GIF", "emoji": true},
        }]})
    }
}
