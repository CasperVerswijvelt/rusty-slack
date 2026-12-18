//! Themes: Slack's preset list and a custom one from a single sidebar colour, as colour data.
//! Values are `0xRRGGBBAA`. Where each value comes from: `docs/reference/slack-themes.md`.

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

/// The swatches under the custom hex field.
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

/// The sidebar and frame colours of one theme.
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
    /// Selected row fill, both modes.
    pub selected_bg: u32,
    pub selected_text: u32,
    pub rail_selected_tile: u32,
    /// Overlay on a hovered rail item.
    pub rail_hover: u32,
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

impl Rgb {
    /// `#rrggbb` or `rrggbb`, any case. Nothing else.
    pub fn from_hex(s: &str) -> Option<Rgb> {
        let h = s.trim();
        let h = h.strip_prefix('#').unwrap_or(h);
        if h.len() != 6 || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let v = u32::from_str_radix(h, 16).ok()?;
        Some(Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
    }

    /// `#rrggbb`.
    pub fn to_hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.0, self.1, self.2)
    }

    fn rgba(self, a: u8) -> u32 {
        (u32::from(self.0) << 24)
            | (u32::from(self.1) << 16)
            | (u32::from(self.2) << 8)
            | u32::from(a)
    }

    fn lin(c: u8) -> f64 {
        let c = f64::from(c) / 255.0;
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }

    /// WCAG relative luminance.
    fn luminance(self) -> f64 {
        0.2126 * Self::lin(self.0) + 0.7152 * Self::lin(self.1) + 0.0722 * Self::lin(self.2)
    }

    /// WCAG contrast ratio, 1 to 21.
    pub fn contrast(self, other: Rgb) -> f64 {
        let (a, b) = (self.luminance(), other.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// `t` of the way from `self` to `to`.
    fn mix(self, to: Rgb, t: f64) -> Rgb {
        let m = |a: u8, b: u8| (f64::from(a) + (f64::from(b) - f64::from(a)) * t).round() as u8;
        Rgb(m(self.0, to.0), m(self.1, to.1), m(self.2, to.2))
    }

    /// The colour with its HSL lightness moved by `d` (clamped to 0..1).
    fn shift_lightness(self, d: f64) -> Rgb {
        let (r, g, b) = (
            f64::from(self.0) / 255.0,
            f64::from(self.1) / 255.0,
            f64::from(self.2) / 255.0,
        );
        let (max, min) = (r.max(g).max(b), r.min(g).min(b));
        let l = (max + min) / 2.0;
        let c = max - min;
        let (h, s) = if c == 0.0 {
            (0.0, 0.0)
        } else {
            let s = c / (1.0 - (2.0 * l - 1.0).abs());
            let h = if max == r {
                ((g - b) / c).rem_euclid(6.0)
            } else if max == g {
                (b - r) / c + 2.0
            } else {
                (r - g) / c + 4.0
            };
            (h, s)
        };
        let l = (l + d).clamp(0.0, 1.0);
        let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
        let x = c * (1.0 - (h.rem_euclid(2.0) - 1.0).abs());
        let (r1, g1, b1) = match h as u32 {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        let m = l - c / 2.0;
        let q = |v: f64| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
        Rgb(q(r1), q(g1), q(b1))
    }

    /// Darkens until white text reads on it (contrast 4.5).
    fn dark_enough_for_white(mut self) -> Rgb {
        for _ in 0..40 {
            if self.contrast(WHITE) >= MIN_CONTRAST {
                break;
            }
            self = self.shift_lightness(-0.03);
        }
        self
    }
}

const WHITE: Rgb = Rgb(255, 255, 255);
const BLACK: Rgb = Rgb(0x1d, 0x1c, 0x1d);
/// WCAG AA for body text.
const MIN_CONTRAST: f64 = 4.5;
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
    selected_text: 0xffffffff,
    rail_selected_tile: 0xffffff40,
    rail_hover: 0xffffff26,
};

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
    Palette {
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
    }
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
    Palette {
        frame: frame.rgba(255),
        frame_dark: frame.mix(Rgb(0, 0, 0), 0.3).rgba(255),
        sidebar_bg: bg.rgba(255),
        sidebar_text: text.rgba(255),
        sidebar_text_strong: strong.rgba(255),
        hover: strong.rgba(0x21),
        selected_bg: selected.rgba(255),
        selected_text: WHITE.rgba(255),
        rail_selected_tile: 0xffffff40,
        rail_hover: 0xffffff26,
    }
}

/// What the app shows for these settings: `Custom` with no colour is Aubergine.
pub fn effective_theme(id: ThemeId, custom: Option<Rgb>) -> ThemeId {
    match (id, custom) {
        (ThemeId::Custom, None) => ThemeId::Aubergine,
        (id, _) => id,
    }
}

/// The palette of `id`. `Custom` with no colour saved is Aubergine.
pub fn palette(id: ThemeId, custom: Option<Rgb>) -> Palette {
    match (effective_theme(id, custom), custom) {
        (ThemeId::Aubergine, _) => AUBERGINE,
        (ThemeId::Custom, Some(c)) => from_sidebar(c),
        (id, _) => from_frame(seed(id)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(p: &Palette) -> [(&'static str, u32); 10] {
        [
            ("frame", p.frame),
            ("frame_dark", p.frame_dark),
            ("sidebar_bg", p.sidebar_bg),
            ("sidebar_text", p.sidebar_text),
            ("sidebar_text_strong", p.sidebar_text_strong),
            ("hover", p.hover),
            ("selected_bg", p.selected_bg),
            ("selected_text", p.selected_text),
            ("rail_selected_tile", p.rail_selected_tile),
            ("rail_hover", p.rail_hover),
        ]
    }

    fn rgb(v: u32) -> Rgb {
        Rgb((v >> 24) as u8, (v >> 16) as u8, (v >> 8) as u8)
    }

    #[test]
    fn custom_sidebar_derives_readable_text() {
        let mut colours = vec![
            Rgb(128, 128, 128),
            Rgb(255, 255, 0),
            Rgb(255, 255, 255),
            Rgb(0, 0, 0),
            Rgb(119, 119, 119),
            Rgb(255, 0, 0),
            Rgb(0, 128, 0),
            Rgb(0, 0, 255),
            Rgb(0xf2, 0xc7, 0x44),
        ];
        colours.extend(CUSTOM_SWATCHES);
        for r in 0..=4u8 {
            for g in 0..=4u8 {
                for b in 0..=4u8 {
                    colours.push(Rgb(r * 63, g * 63, b * 63));
                }
            }
        }
        for c in colours {
            let p = palette(ThemeId::Custom, Some(c));
            let bg = rgb(p.sidebar_bg);
            assert_eq!(bg, c);
            for (name, v) in [("text", p.sidebar_text), ("strong", p.sidebar_text_strong)] {
                assert!(rgb(v).contrast(bg) >= 4.5, "{name} on {}", c.to_hex());
            }
            for bg in [rgb(p.frame), rgb(p.frame_dark), rgb(p.selected_bg)] {
                assert!(
                    rgb(p.selected_text).contrast(bg) >= 4.5,
                    "white on {}",
                    bg.to_hex()
                );
            }
        }
    }

    #[test]
    fn presets_have_all_tokens() {
        for id in PRESETS {
            let p = palette(id, None);
            for (name, v) in values(&p) {
                assert_ne!(v, 0, "{} {name}", id.name());
            }
            // Solid values are opaque; overlays are translucent.
            for v in [
                p.frame,
                p.frame_dark,
                p.sidebar_bg,
                p.sidebar_text,
                p.selected_bg,
            ] {
                assert_eq!(v & 0xff, 0xff, "{}", id.name());
            }
            for v in [p.hover, p.rail_selected_tile, p.rail_hover] {
                assert!(v & 0xff < 0xff, "{}", id.name());
            }
            let bg = rgb(p.sidebar_bg);
            assert!(rgb(p.sidebar_text).contrast(bg) >= 4.5, "{}", id.name());
            assert!(
                rgb(p.sidebar_text_strong).contrast(bg) >= 4.5,
                "{}",
                id.name()
            );
            assert!(WHITE.contrast(rgb(p.frame)) >= 4.5, "{}", id.name());
            assert!(WHITE.contrast(rgb(p.selected_bg)) >= 4.5, "{}", id.name());
        }
        let colours: std::collections::HashSet<u32> =
            PRESETS.iter().map(|&i| palette(i, None).frame).collect();
        assert_eq!(colours.len(), PRESETS.len(), "each preset looks different");
    }

    #[test]
    fn custom_without_a_colour_is_aubergine() {
        assert_eq!(
            palette(ThemeId::Custom, None),
            palette(ThemeId::Aubergine, None)
        );
    }

    #[test]
    fn hex_parses_six_digits_only() {
        assert_eq!(Rgb::from_hex("#1A2b3C"), Some(Rgb(0x1a, 0x2b, 0x3c)));
        assert_eq!(Rgb::from_hex(" 1a2b3c "), Some(Rgb(0x1a, 0x2b, 0x3c)));
        for bad in ["", "#", "#12345", "#1234567", "#12345g", "red", "##123456"] {
            assert_eq!(Rgb::from_hex(bad), None, "{bad}");
        }
        assert_eq!(Rgb(1, 2, 3).to_hex(), "#010203");
    }
}
