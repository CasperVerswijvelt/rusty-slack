//! The demo's custom emoji: a list that grows, and the pictures added to it, in memory.

use super::decorate::emoji_pairs;
use super::*;
use crate::emoji_add::{NewEmoji, PictureKind};
use slack_api::EmojiValue;

/// A name with this start is refused, so the dialog's refusal can be seen.
const REFUSED: &str = "demo-refused";

/// Bytes and content type.
type Kept = (Arc<[u8]>, &'static str);

pub(super) struct DemoEmoji {
    list: Mutex<Vec<(String, String)>>,
    /// Added pictures by media key.
    pictures: Mutex<HashMap<String, Kept>>,
}

impl Default for DemoEmoji {
    fn default() -> Self {
        Self {
            list: Mutex::new(emoji_pairs()),
            pictures: Mutex::default(),
        }
    }
}

impl DemoEmoji {
    pub(super) fn list(&self) -> Vec<(String, String)> {
        self.list.lock().unwrap().clone()
    }

    pub(super) fn add(&self, name: &str, what: &NewEmoji) -> slack_api::Result<EmojiValue> {
        let mut list = self.list.lock().unwrap();
        if name.starts_with(REFUSED) || list.iter().any(|(n, _)| n == name) {
            return Err(slack_api::Error::Slack {
                code: "error_name_taken".into(),
            });
        }
        let value = match what {
            NewEmoji::Alias(target) => format!("alias:{target}"),
            NewEmoji::Picture(picture) => {
                let content_type = match picture.kind() {
                    PictureKind::Png => "image/png",
                    PictureKind::Jpg => "image/jpeg",
                    PictureKind::Gif => "image/gif",
                };
                let mut pictures = self.pictures.lock().unwrap();
                let url = format!("demo:emoji-added-{}", pictures.len());
                pictures.insert(url.clone(), (picture.bytes().clone(), content_type));
                url
            }
        };
        list.push((name.to_string(), value.clone()));
        Ok(value.into())
    }

    pub(super) fn picture(&self, url: &str) -> Option<slack_api::Media> {
        let pictures = self.pictures.lock().unwrap();
        let (bytes, content_type) = pictures.get(url)?;
        Some(slack_api::Media {
            bytes: bytes.to_vec(),
            content_type: Some((*content_type).into()),
        })
    }
}
