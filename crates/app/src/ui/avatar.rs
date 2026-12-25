//! The avatar tile: a person's image, or a label on a tint until the image is decoded.

use super::{State, emoji_picker, theme::*};
use rune::{Color, El, SurfaceFit, TextStyle, Transition, el, row, text};
use slack_core::{EmojiRef, MediaKey, MessageRow, Presence, initial};

/// An emoji avatar's font size against its box: a colour glyph draws wider than its size.
const EMOJI_AVATAR: f32 = 0.8;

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
        None => tile.fill(fill).center().child(
            text(label)
                .font(TextStyle::new(font, 700.0))
                .color(ink)
                // Gone as the image lands: Rune rebuilds the view on every new row of a
                // scroll while anything fades out.
                .transition(Transition::none()),
        ),
    }
}

/// The avatar of message `m`: a bot's emoji, else the author's [`tile`].
pub(super) fn of_message(
    s: &State,
    m: &MessageRow,
    size: f32,
    radius: f32,
    font: f32,
    t: &Theme,
) -> El {
    match &m.avatar_emoji {
        Some(e) => of_emoji(s, e, size, &m.ts, t),
        None => tile(
            s,
            m.avatar.as_ref(),
            initial(&m.author),
            size,
            radius,
            font,
            (t.badge_text, t.badge_bg),
        ),
    }
}

/// The emoji avatar of the message `ts`.
pub(super) fn of_emoji(s: &State, e: &EmojiRef, size: f32, ts: &str, t: &Theme) -> El {
    el().size(size, size).center().child(emoji_picker::glyph(
        s,
        e,
        size * EMOJI_AVATAR,
        &format!("avatar-{ts}"),
        t,
    ))
}

/// The "APP" chip after the name of an app or bot.
pub(super) fn app_badge(t: &Theme) -> El {
    row().px(4.0).py(1.0).radius(2.0).fill(t.tile_bg).child(
        text("APP")
            .font(TextStyle::new(10.0, 700.0).lh(12.5))
            .color(t.text_secondary),
    )
}

/// The surface a presence dot is on: the theme's colour is for the rail and sidebar only.
#[derive(Clone, Copy)]
pub(super) enum Place {
    Nav,
    /// The rail, another ground than the sidebar.
    Rail,
    /// The pane and popups.
    Pane,
}

/// Where a presence dot sits and what it is drawn against.
#[derive(Clone, Copy)]
pub(super) struct Dot {
    pub place: Place,
    /// Across, the gutter ring included.
    pub size: f32,
    /// Gutter ring width, in `ring_color` (the colour behind the avatar); 0 for none.
    pub ring: f32,
    pub ring_color: Color,
    /// The hollow ring of "away".
    pub away_ink: Color,
}

/// Width of a dot's cut-out on a blue row.
const CUT_OUT: f32 = 1.5;

impl Dot {
    /// On a blue selected row the green does not read: an active dot gets a cut-out of its own.
    /// The hollow "away" ring is drawn in the row's text colour and needs none.
    pub fn on_blue(mut self, selected: bool, presence: Option<Presence>, cut: Color) -> Dot {
        if selected && presence == Some(Presence::Active) {
            self.size += 2.0 * CUT_OUT;
            self.ring = CUT_OUT;
            self.ring_color = cut;
        }
        self
    }
}

/// The dot itself, keyed `presence-<state>-<id>`: filled with the presence colour of its place, or a hollow ring.
pub(super) fn dot(id: &str, presence: Presence, d: Dot, t: &Theme) -> El {
    let n = d.size - 2.0 * d.ring;
    let disc = el().size(n, n).radius(n / 2.0);
    let (name, inner) = match presence {
        Presence::Active => {
            let fill = match d.place {
                Place::Nav => t.nav_presence,
                Place::Rail => t.rail_presence,
                Place::Pane => t.presence_active,
            };
            ("active", disc.fill(fill))
        }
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

pub(super) fn presence_word(presence: Presence) -> &'static str {
    match presence {
        Presence::Active => "Active",
        Presence::Away => "Away",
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
