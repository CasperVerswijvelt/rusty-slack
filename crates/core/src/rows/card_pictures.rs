//! The pictures inside an attachment's card: its large image and thumbnail, and which of the
//! card's pictures open, in drawn order, under the ids the app folds and opens them by.

use crate::a11y::picture_name;
use crate::gallery::BlockPictureIds;
use crate::mrkdwn::Span;
use crate::rows::content::{
    AttachmentRow, BlockRow, Picture, media_key, non_empty, preview, sized,
};
use crate::view::ImagePreview;
use slack_store::AttachmentRecord;

/// The box of a thumbnail, in design units.
const THUMB: u32 = 64;

/// The picture id of the large image of attachment `id`: also its fold key.
pub fn card_image_id(id: i64) -> String {
    format!("i{id}")
}

/// The picture id of the thumbnail of attachment `id`.
pub fn card_thumb_id(id: i64) -> String {
    format!("t{id}")
}

/// The picture id of the image block `block` ([`BlockPictureIds`]) inside attachment `id` of
/// message `ts`: also its fold key.
pub fn card_block_id(ts: &str, id: i64, block: &str) -> String {
    format!("a-{ts}-{id}-{block}")
}

/// Named by the title, else the fallback.
fn named(a: &AttachmentRecord, preview: ImagePreview, natural: Option<(u32, u32)>) -> Picture {
    let name = non_empty(&a.title).or_else(|| non_empty(&a.fallback));
    let name = picture_name(None, name);
    Picture {
        preview,
        natural,
        title: Some(vec![Span::Text {
            text: name,
            style: Default::default(),
        }]),
        link: None,
        alt: None,
    }
}

pub(super) fn card_image(a: &AttachmentRecord) -> Option<Picture> {
    let p = preview(a.image_url.as_deref()?, a.image_width, a.image_height)?;
    Some(named(a, p, sized(a.image_width, a.image_height)))
}

/// Inside the thumbnail's square at its own shape; the square when Slack gave no size. `None`
/// beside a large image, which alone is shown.
pub(super) fn card_thumb(a: &AttachmentRecord) -> Option<Picture> {
    if card_image(a).is_some() {
        return None;
    }
    let natural = sized(a.thumb_width, a.thumb_height);
    let (display_w, display_h) = natural.map_or((THUMB, THUMB), |(w, h)| {
        let side = |n: u32| (u64::from(n) * u64::from(THUMB) / u64::from(w.max(h))) as u32;
        (side(w).max(1), side(h).max(1))
    });
    let p = ImagePreview {
        key: media_key(a.thumb_url.as_deref()?)?,
        display_w,
        display_h,
    };
    Some(named(a, p, natural))
}

/// The pictures of attachment `a` of message `ts` with their ids, in the order they are drawn.
pub(crate) fn card_pictures(ts: &str, a: &AttachmentRow) -> Vec<(String, Picture)> {
    if let Some(p) = &a.picture {
        return vec![(crate::gallery::attachment_picture_id(a.id), p.clone())];
    }
    let blocks = a.forward.as_ref().map_or(&a.blocks, |f| &f.blocks);
    let mut ids = BlockPictureIds::default();
    let blocks = blocks.iter().filter_map(BlockRow::picture).map(|p| {
        let id = ids.id(&p.preview.key.0);
        (card_block_id(ts, a.id, &id), p)
    });
    if a.forward.is_some() {
        return blocks.collect();
    }
    let thumb = a.thumb.clone().map(|p| (card_thumb_id(a.id), p));
    let image = a.image.clone().map(|p| (card_image_id(a.id), p));
    thumb.into_iter().chain(blocks).chain(image).collect()
}
