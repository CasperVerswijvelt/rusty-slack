//! The avatar tile: a person's image, or a label on a tint until the image is decoded.

use super::{State, theme::*};
use rune::{Color, El, SurfaceFit, TextStyle, el, text};
use slack_core::{MediaKey, Presence};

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
    match key.and_then(|k| s.image_sized(k, size)) {
        Some(img) => tile.pixels_fit(img.pixels(), SurfaceFit::Fill),
        None => tile
            .fill(fill)
            .center()
            .child(text(label).font(TextStyle::new(font, 700.0)).color(ink)),
    }
}

/// Where a presence dot sits and what it is drawn against.
#[derive(Clone, Copy)]
pub(super) struct Dot {
    /// Across, the gutter ring included.
    pub size: f32,
    /// Gutter ring width, in `ring_color` (the colour behind the avatar); 0 for none.
    pub ring: f32,
    pub ring_color: Color,
    /// The hollow ring of "away".
    pub away_ink: Color,
}

/// The dot itself, keyed `presence-<state>-<id>`: filled `presence_active`, or a hollow ring.
pub(super) fn dot(id: &str, presence: Presence, d: Dot, t: &Theme) -> El {
    let n = d.size - 2.0 * d.ring;
    let disc = el().size(n, n).radius(n / 2.0);
    let (name, inner) = match presence {
        Presence::Active => ("active", disc.fill(t.presence_active)),
        Presence::Away => (
            "away",
            // Stroke only: the centre shows whatever is behind, so a hover tint shows through.
            disc.border(PRESENCE_AWAY_STROKE.min(n / 2.0), d.away_ink),
        ),
    };
    let outer = el()
        .key(format!("presence-{name}-{id}"))
        .size(d.size, d.size)
        .radius(d.size / 2.0)
        .center()
        .child(inner);
    // No ring on a hoverable row: the row's hover tint is drawn under the children, so an
    // opaque ring would show as a halo there.
    if d.ring > 0.0 {
        outer.fill(d.ring_color)
    } else {
        outer
    }
}

/// `tile` (a `size` square) with the presence dot at its bottom right, when presence is known.
pub(super) fn with_presence(
    id: &str,
    tile: El,
    size: f32,
    presence: Option<Presence>,
    d: Dot,
    t: &Theme,
) -> El {
    let Some(p) = presence else {
        return tile;
    };
    let out = -d.size / 4.0 - DOT_NUDGE;
    el().size(size, size)
        .child(tile)
        .child(dot(id, p, d, t).pin(None, None, Some(out), Some(out)))
}
