//! Themes: Slack's preset list and a custom one from four colours, as colour data.
//! Values are `0xRRGGBBAA`. Where each value comes from: `docs/reference/slack-themes.md`.

mod color;
mod custom;
mod edit;
mod share;
#[cfg(test)]
mod tests;

pub use custom::{APP_BADGE, APP_PRESENCE, APP_PRESENCE_DARK, CustomTheme};
pub use edit::{HexInput, ThemeSlot, can_import, hex_input};
pub(crate) use share::theme_in_message;
pub use share::{SharedTheme, ThemeStringError, parse_theme, theme_in_text, theme_string};

use crate::settings::{Rgb, ThemeId};

/// The presets in Slack's order. `Custom` is not one of them.
pub const PRESETS: [ThemeId; 8] = [
    ThemeId::Aubergine,
    ThemeId::Clementine,
    ThemeId::Banana,
    ThemeId::Jade,
    ThemeId::Lagoon,
    ThemeId::Barbra,
    ThemeId::Gray,
    ThemeId::MoodIndigo,
];

/// The swatches of the colour picker.
pub const CUSTOM_SWATCHES: [Rgb; 12] = [
    Rgb(0x4a, 0x15, 0x4b),
    Rgb(0xe0, 0x1e, 0x5a),
    Rgb(0xd9, 0x6f, 0x1c),
    Rgb(0xf2, 0xc7, 0x44),
    Rgb(0x2e, 0xb6, 0x7d),
    Rgb(0x0f, 0x7b, 0x6c),
    Rgb(0x36, 0xc5, 0xf0),
    Rgb(0x12, 0x64, 0xa3),
    Rgb(0x3f, 0x3a, 0xa0),
    Rgb(0x8b, 0x4d, 0xb8),
    Rgb(0x61, 0x61, 0x61),
    Rgb(0x1a, 0x1d, 0x21),
];

/// The colours of one theme. Fields without `_dark` are for light, unless they say both.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    /// Rail and title bar, light mode.
    pub frame: u32,
    /// Rail and title bar, dark mode.
    pub frame_dark: u32,
    pub sidebar_bg: u32,
    pub sidebar_text: u32,
    /// Unread channel names, section headers.
    pub sidebar_text_strong: u32,
    /// Overlay on a hovered sidebar row.
    pub hover: u32,
    /// Selected row fill, light mode.
    pub selected_bg: u32,
    /// Selected row fill, dark mode: lightened where it would not show on the dark sidebar,
    /// unless picked.
    pub selected_bg_dark: u32,
    /// Text on a selected row, both modes.
    pub selected_text: u32,
    /// The letter tile on a selected row: an overlay on `selected_bg`.
    pub selected_tile: u32,
    pub rail_selected_tile: u32,
    /// Overlay on a hovered rail item.
    pub rail_hover: u32,
    pub sidebar_bg_dark: u32,
    pub sidebar_text_dark: u32,
    pub hover_dark: u32,
    /// Under the active tab of a pane.
    pub underline: u32,
    pub underline_dark: u32,
    /// Counts, pills, letter avatars and their loading shapes.
    pub badge_bg: u32,
    pub badge_bg_dark: u32,
    pub badge_text: u32,
    pub badge_text_dark: u32,
    /// Count pills, both modes. `None`: the app's red with white text.
    pub count_bg: Option<u32>,
    pub count_text: Option<u32>,
    /// Active presence dot in the rail and sidebar, light mode. `None`: the app's green.
    pub presence: Option<u32>,
    pub presence_dark: Option<u32>,
    /// The same dot on the rail, which is another ground than the sidebar.
    pub rail_presence: Option<u32>,
    pub rail_presence_dark: Option<u32>,
}

impl Palette {
    /// How strongly a muted row's `#` and name are drawn over the sidebar: the faintest that
    /// still reads. Increase Contrast asks for more.
    pub fn muted_opacity(&self, dark: bool, contrast: bool) -> f32 {
        let (bg, text) = if dark {
            (self.sidebar_bg_dark, self.sidebar_text_dark)
        } else {
            (self.sidebar_bg, self.sidebar_text)
        };
        let (bg, text) = (opaque(bg), opaque(text));
        let min = if contrast { MUTED_RAISED } else { MIN_CONTRAST };
        (50..100u8)
            .find(|&a| bg.mix(text, f64::from(a) / 100.0).contrast(bg) >= min)
            .map_or(1.0, |a| f32::from(a) / 100.0)
    }
}

impl ThemeId {
    /// The name Slack shows.
    pub fn name(self) -> &'static str {
        match self {
            ThemeId::Aubergine => "Aubergine",
            ThemeId::Clementine => "Clementine",
            ThemeId::Banana => "Banana",
            ThemeId::Jade => "Jade",
            ThemeId::Lagoon => "Lagoon",
            ThemeId::Barbra => "Barbra",
            ThemeId::Gray => "Gray",
            ThemeId::MoodIndigo => "Mood Indigo",
            ThemeId::Custom => "Custom",
        }
    }
}

const WHITE: Rgb = Rgb(255, 255, 255);
const BLACK: Rgb = Rgb(0x1d, 0x1c, 0x1d);
/// WCAG AA for body text.
const MIN_CONTRAST: f64 = 4.5;
/// A muted row under Increase Contrast.
const MUTED_RAISED: f64 = 5.2;
/// A shape that carries meaning (the selected row, a presence dot) against its ground.
const SHAPE_CONTRAST: f64 = 3.0;
/// A badge (and a loading shape or letter tile) against the sidebar, and against the white pane.
/// The pane's is lower: no colour has 3:1 against both white and some dark greys.
const BADGE_ON_SIDEBAR: f64 = 3.0;
const BADGE_ON_PANE: f64 = 2.0;
/// A source with less channel spread than this has no hue worth taking, and one with
/// `GREY_FADE` more gives its hue in full.
const GREY_CHROMA: f64 = 0.05;
const GREY_FADE: f64 = 0.10;
/// The long-standing "Active Item" blue of Slack's presets.
const ACTIVE_BLUE: Rgb = Rgb(0x11, 0x64, 0xa3);

/// The aubergine values the app shipped with (`slack-ui.md`, "Default theme: Aubergine").
const AUBERGINE: Palette = Palette {
    frame: 0x611f69ff,
    frame_dark: 0x431349ff,
    sidebar_bg: 0xefe9f0ff,
    sidebar_text: 0x5e345eff,
    sidebar_text_strong: 0x39063aff,
    hover: 0x39063a21,
    selected_bg: 0x1164a3ff,
    selected_bg_dark: 0x1268a9ff,
    selected_text: 0xffffffff,
    selected_tile: 0xffffff40,
    rail_selected_tile: 0xffffff40,
    rail_hover: 0xffffff26,
    sidebar_bg_dark: 0x211325ff,
    sidebar_text_dark: 0xbda9c3ff,
    hover_dark: 0xefe1f514,
    underline: 0x611f69ff,
    underline_dark: 0xe3ceebff,
    badge_bg: 0x83388aff,
    badge_bg_dark: 0xcfa1deff,
    badge_text: 0xf9edffff,
    badge_text_dark: 0x200221ff,
    count_bg: None,
    count_text: None,
    presence: None,
    presence_dark: None,
    rail_presence: None,
    rail_presence_dark: None,
};

/// `p` with the colours Aubergine takes from its own ramp turned to the hue of `source`. The
/// light underline is the frame, which reads on the white pane.
fn tinted(p: Palette, source: Rgb) -> Palette {
    let turn = |v: u32| opaque(v).in_hue_of(source).rgba(v as u8);
    Palette {
        sidebar_bg_dark: turn(AUBERGINE.sidebar_bg_dark),
        sidebar_text_dark: turn(AUBERGINE.sidebar_text_dark),
        hover_dark: turn(AUBERGINE.hover_dark),
        underline: p.frame,
        underline_dark: turn(AUBERGINE.underline_dark),
        badge_bg: turn(AUBERGINE.badge_bg),
        badge_bg_dark: turn(AUBERGINE.badge_bg_dark),
        badge_text: turn(AUBERGINE.badge_text),
        badge_text_dark: turn(AUBERGINE.badge_text_dark),
        ..p
    }
}

/// The colour of a `0xRRGGBBAA` value.
fn opaque(v: u32) -> Rgb {
    Rgb((v >> 24) as u8, (v >> 16) as u8, (v >> 8) as u8)
}

/// `c` in its hue at the lightness closest to its own that `fits`, itself if none does.
fn closest_lightness(c: Rgb, fits: impl Fn(Rgb) -> bool) -> Rgb {
    if fits(c) {
        return c;
    }
    let (h, s, l) = c.hsl();
    (1..=200)
        .flat_map(|i| {
            let d = f64::from(i) * 0.005;
            [l - d, l + d]
        })
        .filter(|l| (0.0..=1.0).contains(l))
        .map(|l| Rgb::from_hsl(h, s, l))
        .find(|&c| fits(c))
        .unwrap_or(c)
}

/// `p` with a light badge that stands out from the sidebar `bg`: where it would not, the closest
/// lightness of its hue that does, and text that reads on that.
fn apart_from(p: Palette, bg: Rgb) -> Palette {
    let badge = opaque(p.badge_bg);
    if badge.contrast(bg) >= BADGE_ON_SIDEBAR {
        return p;
    }
    let badge = closest_lightness(badge, |c| {
        c.contrast(bg) >= BADGE_ON_SIDEBAR && c.contrast(WHITE) >= BADGE_ON_PANE
    });
    let mut text = opaque(p.badge_text);
    if text.contrast(badge) < MIN_CONTRAST {
        let black = Rgb(0, 0, 0);
        text = if black.contrast(badge) > WHITE.contrast(badge) {
            black
        } else {
            WHITE
        };
    }
    Palette {
        badge_bg: badge.rgba(255),
        badge_text: text.rgba(255),
        ..p
    }
}

/// The frame colour of a derived preset (hue guesses, see `slack-themes.md`).
fn seed(id: ThemeId) -> Rgb {
    match id {
        ThemeId::Clementine => Rgb(0xa8, 0x40, 0x14),
        ThemeId::Banana => Rgb(0x7a, 0x5a, 0x00),
        ThemeId::Jade => Rgb(0x0b, 0x6b, 0x4d),
        ThemeId::Lagoon => Rgb(0x0b, 0x6a, 0x7a),
        ThemeId::Barbra => Rgb(0xa3, 0x1b, 0x5c),
        ThemeId::Gray => Rgb(0x4a, 0x4d, 0x52),
        _ => Rgb(0x3b, 0x3a, 0x8f),
    }
}

/// A preset from its frame colour, the way Aubergine was derived: sidebar is white 90% over the
/// frame, text is the frame darkened, hover is the strong text at 13%.
fn from_frame(f: Rgb) -> Palette {
    let f = f.dark_enough_for_white();
    let bg = WHITE.mix(f, 0.1);
    let strong = f.mix(Rgb(0, 0, 0), 0.4);
    let p = Palette {
        frame: f.rgba(255),
        frame_dark: f.mix(Rgb(0, 0, 0), 0.3).rgba(255),
        sidebar_bg: bg.rgba(255),
        sidebar_text: strong.mix(bg, 0.2).rgba(255),
        sidebar_text_strong: strong.rgba(255),
        hover: strong.rgba(0x21),
        selected_bg: ACTIVE_BLUE.rgba(255),
        selected_text: WHITE.rgba(255),
        rail_selected_tile: 0xffffff40,
        rail_hover: 0xffffff26,
        ..AUBERGINE
    };
    tinted(p, f)
}

/// A palette from one sidebar colour: that colour is the sidebar, text is black or white by
/// contrast, the frame and the selected row are lightness shifts of it.
fn from_sidebar(bg: Rgb) -> Palette {
    let light = bg.contrast(Rgb(0, 0, 0)) >= bg.contrast(WHITE);
    let mut strong = if light { BLACK } else { WHITE };
    if strong.contrast(bg) < MIN_CONTRAST {
        // Mid greys: brand black is too light, pure black reads.
        strong = if light { Rgb(0, 0, 0) } else { WHITE };
    }
    let text = strong.mix(bg, 0.15);
    let text = if text.contrast(bg) >= MIN_CONTRAST {
        text
    } else {
        strong
    };
    let frame = bg
        .shift_lightness(if light { -0.35 } else { -0.1 })
        .dark_enough_for_white();
    let selected = bg
        .shift_lightness(if light { -0.25 } else { 0.15 })
        .dark_enough_for_white();
    let p = Palette {
        frame: frame.rgba(255),
        frame_dark: frame.mix(Rgb(0, 0, 0), 0.3).rgba(255),
        sidebar_bg: bg.rgba(255),
        sidebar_text: text.rgba(255),
        sidebar_text_strong: strong.rgba(255),
        hover: strong.rgba(0x21),
        selected_bg: selected.rgba(255),
        selected_bg_dark: closest_lightness(selected, |c| {
            let dark = opaque(AUBERGINE.sidebar_bg_dark).in_hue_of(bg);
            c.contrast(dark) >= SHAPE_CONTRAST && WHITE.contrast(c) >= MIN_CONTRAST
        })
        .rgba(255),
        selected_text: WHITE.rgba(255),
        rail_selected_tile: 0xffffff40,
        rail_hover: 0xffffff26,
        ..AUBERGINE
    };
    apart_from(tinted(p, bg), bg)
}

/// The colour of a focus ring on `surface`: white where it reads (3:1), else dark.
pub fn ring_on(surface: Rgb) -> Rgb {
    [WHITE, BLACK]
        .into_iter()
        .find(|c| c.contrast(surface) >= SHAPE_CONTRAST)
        .unwrap_or(Rgb(0, 0, 0))
}

/// `text` on the `0xRRGGBBAA` sidebar `ground`: its hue at the lightness closest to its own that
/// reads there, also under `hover`. Black or white where none does.
pub fn text_on_ground(text: Rgb, ground: u32, hover: u32) -> Rgb {
    let ground = opaque(ground);
    let hovered = ground.mix(opaque(hover), f64::from(hover as u8) / 255.0);
    let worst = |c: Rgb| c.contrast(ground).min(c.contrast(hovered));
    let found = closest_lightness(text, |c| worst(c) >= MIN_CONTRAST);
    if worst(found) >= MIN_CONTRAST {
        return found;
    }
    let black = Rgb(0, 0, 0);
    if worst(black) > worst(WHITE) {
        black
    } else {
        WHITE
    }
}

/// What the app shows for these settings: `Custom` with no colours is Aubergine.
pub fn effective_theme(id: ThemeId, custom: Option<&CustomTheme>) -> ThemeId {
    match (id, custom) {
        (ThemeId::Custom, None) => ThemeId::Aubergine,
        (id, _) => id,
    }
}

/// The palette of `id`. `Custom` with no colours saved is Aubergine.
pub fn palette(id: ThemeId, custom: Option<&CustomTheme>) -> Palette {
    match (effective_theme(id, custom), custom) {
        (ThemeId::Aubergine, _) => custom::correct_dots(AUBERGINE, None),
        (ThemeId::Custom, Some(c)) => custom::derive(c),
        (id, _) => custom::correct_dots(from_frame(seed(id)), None),
    }
}
