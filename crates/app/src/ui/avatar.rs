//! The avatar tile: a person's image, or a label on a tint until the image is decoded.

use super::State;
use rune::{Color, El, SurfaceFit, TextStyle, el, text};
use slack_core::MediaKey;

/// A `size` square with `radius`. `key`'s image fills it once decoded; until then (or with no
/// key) `label` shows in `font` px, bold, as `(ink, fill)`.
pub(super) fn tile(
    s: &State,
    key: Option<&MediaKey>,
    label: String,
    size: f32,
    radius: f32,
    font: f32,
    (ink, fill): (Color, Color),
) -> El {
    let tile = el().size(size, size).radius(radius);
    match key.and_then(|k| s.image(k)) {
        Some(img) => tile.pixels_fit(img.pixels(), SurfaceFit::Fill),
        None => tile
            .fill(fill)
            .center()
            .child(text(label).font(TextStyle::new(font, 700.0)).color(ink)),
    }
}
