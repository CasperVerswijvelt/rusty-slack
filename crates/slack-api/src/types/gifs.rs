//! The GIF picker's results (`gif.featured`, `gif.search`) and the attachment a picked GIF is
//! sent as.

use serde_json::{Value, json};

use super::value::{int_at, str_at};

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
        let gifs = body.get("gifs")?.as_array()?;
        let read: Vec<Self> = gifs.iter().filter_map(Self::from_value).collect();
        (gifs.is_empty() || !read.is_empty()).then_some(read)
    }

    fn from_value(v: &Value) -> Option<Self> {
        let small = v.get("media_formats")?.get("tinygif")?;
        let side = |i: usize| {
            let n = small.get("dims")?.get(i)?.as_u64()?;
            u32::try_from(n).ok()
        };
        Some(Self {
            url: str_at(small, "url")?,
            alt: str_at(v, "content_description").unwrap_or_else(|| "GIF".into()),
            width: side(0)?,
            height: side(1)?,
            bytes: int_at(small, "size")
                .and_then(|n| u64::try_from(n).ok())
                .unwrap_or(0),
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
