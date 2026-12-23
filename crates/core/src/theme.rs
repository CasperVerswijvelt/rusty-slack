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
    /// Selected row fill, both modes.
    pub selected_bg: u32,
    pub selected_text: u32,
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

    /// Hue (0..6), saturation and lightness (0..1).
    fn hsl(self) -> (f64, f64, f64) {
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
        (h, s, l)
    }

    fn from_hsl(h: f64, s: f64, l: f64) -> Rgb {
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

    /// The colour with its HSL lightness moved by `d` (clamped to 0..1).
    fn shift_lightness(self, d: f64) -> Rgb {
        let (h, s, l) = self.hsl();
        Rgb::from_hsl(h, s, (l + d).clamp(0.0, 1.0))
    }

    /// This colour in the hue of `source`, with the same luminance, so it looks as light as
    /// before and keeps its contrast. A grey or nearly grey source gives a grey.
    fn in_hue_of(self, source: Rgb) -> Rgb {
        let (_, s, _) = self.hsl();
        let (h, _, _) = source.hsl();
        // The spread of the channels, not HSL saturation: that calls #fffefe fully saturated.
        let max = source.0.max(source.1).max(source.2);
        let min = source.0.min(source.1).min(source.2);
        let chroma = f64::from(max - min) / 255.0;
        let s = s * ((chroma - GREY_CHROMA) / GREY_FADE).clamp(0.0, 1.0);
        let want = self.luminance();
        let (mut low, mut high) = (0.0, 1.0);
        for _ in 0..30 {
            let mid = (low + high) / 2.0;
            if Rgb::from_hsl(h, s, mid).luminance() < want {
                low = mid;
            } else {
                high = mid;
            }
        }
        let (a, b) = (Rgb::from_hsl(h, s, low), Rgb::from_hsl(h, s, high));
        if (a.luminance() - want).abs() <= (b.luminance() - want).abs() {
            a
        } else {
            b
        }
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
    selected_text: 0xffffffff,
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

/// `p` with a light badge that stands out from the sidebar `bg`: where it would not, the closest
/// lightness of its hue that does, and text that reads on that.
fn apart_from(p: Palette, bg: Rgb) -> Palette {
    let badge = opaque(p.badge_bg);
    if badge.contrast(bg) >= BADGE_ON_SIDEBAR {
        return p;
    }
    let (h, s, l) = badge.hsl();
    let badge = (1..=200)
        .flat_map(|i| {
            let d = f64::from(i) * 0.005;
            [l - d, l + d]
        })
        .filter(|l| (0.0..=1.0).contains(l))
        .map(|l| Rgb::from_hsl(h, s, l))
        .find(|c| c.contrast(bg) >= BADGE_ON_SIDEBAR && c.contrast(WHITE) >= BADGE_ON_PANE)
        .unwrap_or(badge);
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
        selected_text: WHITE.rgba(255),
        rail_selected_tile: 0xffffff40,
        rail_hover: 0xffffff26,
        ..AUBERGINE
    };
    apart_from(tinted(p, bg), bg)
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

    fn values(p: &Palette) -> [(&'static str, u32); 19] {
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
            ("sidebar_bg_dark", p.sidebar_bg_dark),
            ("sidebar_text_dark", p.sidebar_text_dark),
            ("hover_dark", p.hover_dark),
            ("underline", p.underline),
            ("underline_dark", p.underline_dark),
            ("badge_bg", p.badge_bg),
            ("badge_bg_dark", p.badge_bg_dark),
            ("badge_text", p.badge_text),
            ("badge_text_dark", p.badge_text_dark),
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
            for v in [p.hover, p.hover_dark, p.rail_selected_tile, p.rail_hover] {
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

    /// L* of CIELAB: how light a colour looks.
    fn lstar(c: Rgb) -> f64 {
        let y = c.luminance();
        if y > 0.008856 {
            116.0 * y.cbrt() - 16.0
        } else {
            903.3 * y
        }
    }

    /// Every preset, then custom colours that are hard to derive from.
    fn every_palette() -> Vec<(String, Palette)> {
        let awkward = [
            Rgb(255, 255, 255),
            Rgb(0, 0, 0),
            Rgb(255, 255, 0),
            Rgb(0, 0, 255),
            Rgb(128, 128, 128),
            // Greys a badge tinted from them can land on.
            Rgb(0x61, 0x61, 0x61),
            Rgb(0x56, 0x56, 0x56),
        ];
        let mut all: Vec<_> = PRESETS
            .iter()
            .map(|&id| (id.name().to_string(), palette(id, None)))
            .collect();
        for c in awkward.into_iter().chain(CUSTOM_SWATCHES) {
            all.push((c.to_hex(), palette(ThemeId::Custom, Some(c))));
        }
        all
    }

    #[test]
    fn every_theme_reads_in_light_and_dark() {
        // The pane and the unread sidebar text of the app's tokens.
        let (pane_light, pane_dark) = (WHITE, Rgb(0x1a, 0x1d, 0x21));
        let unread_dark = Rgb(0xf8, 0xf8, 0xf8);
        for (name, p) in every_palette() {
            let check = |what: &str, fg: Rgb, bg: Rgb, min: f64| {
                let r = fg.contrast(bg);
                assert!(r >= min, "{name}: {what} {r:.2} < {min}");
            };
            let (light, dark) = (rgb(p.sidebar_bg), rgb(p.sidebar_bg_dark));
            check("text", rgb(p.sidebar_text), light, 4.5);
            check("strong text", rgb(p.sidebar_text_strong), light, 4.5);
            check("dark text", rgb(p.sidebar_text_dark), dark, 4.5);
            check("dark unread text", unread_dark, dark, 4.5);
            check(
                "selected row",
                rgb(p.selected_text),
                rgb(p.selected_bg),
                4.5,
            );
            check("badge", rgb(p.badge_text), rgb(p.badge_bg), 4.5);
            check(
                "dark badge",
                rgb(p.badge_text_dark),
                rgb(p.badge_bg_dark),
                4.5,
            );
            // Loading shapes and letter tiles stand out from the sidebar.
            check("badge on sidebar", rgb(p.badge_bg), light, 3.0);
            check("dark badge on sidebar", rgb(p.badge_bg_dark), dark, 3.0);
            check("rail", WHITE, rgb(p.frame), 4.5);
            check("dark rail", WHITE, rgb(p.frame_dark), 4.5);
            check("underline", rgb(p.underline), pane_light, 3.0);
            check("dark underline", rgb(p.underline_dark), pane_dark, 3.0);
        }
    }

    #[test]
    fn any_custom_sidebar_keeps_its_badges_visible() {
        for r in 0..=15u8 {
            for g in 0..=15u8 {
                for b in 0..=15u8 {
                    let c = Rgb(r * 17, g * 17, b * 17);
                    let p = palette(ThemeId::Custom, Some(c));
                    let badge = rgb(p.badge_bg);
                    assert!(badge.contrast(c) >= 3.0, "sidebar {}", c.to_hex());
                    assert!(badge.contrast(WHITE) >= 2.0, "pane {}", c.to_hex());
                    assert!(
                        rgb(p.badge_text).contrast(badge) >= 4.5,
                        "text {}",
                        c.to_hex()
                    );
                }
            }
        }
    }

    #[test]
    fn every_dark_sidebar_is_as_light_as_aubergines() {
        let want = lstar(Rgb(0x21, 0x13, 0x25));
        for (name, p) in every_palette() {
            let c = rgb(p.sidebar_bg_dark);
            let got = lstar(c);
            assert!(
                (got - want).abs() < 0.6,
                "{name}: {} is {got:.2}",
                c.to_hex()
            );
        }
    }

    #[test]
    fn a_preset_tints_the_dark_sidebar_with_its_own_hue() {
        let bg = |id| rgb(palette(id, None).sidebar_bg_dark);
        let jade = bg(ThemeId::Jade);
        assert!(jade.1 > jade.0 && jade.1 > jade.2, "{}", jade.to_hex());
        let orange = bg(ThemeId::Clementine);
        assert!(
            orange.0 > orange.1 && orange.1 > orange.2,
            "{}",
            orange.to_hex()
        );
    }

    #[test]
    fn greys_get_no_hue() {
        let greys = [
            palette(ThemeId::Gray, None),
            palette(ThemeId::Custom, Some(Rgb(255, 255, 255))),
            palette(ThemeId::Custom, Some(Rgb(0, 0, 0))),
            palette(ThemeId::Custom, Some(Rgb(128, 128, 128))),
            // Almost white, which HSL calls fully saturated.
            palette(ThemeId::Custom, Some(Rgb(255, 254, 254))),
        ];
        for p in greys {
            for v in [
                p.sidebar_bg_dark,
                p.sidebar_text_dark,
                p.underline_dark,
                p.badge_bg,
                p.badge_bg_dark,
            ] {
                let c = rgb(v);
                assert!(c.0 == c.1 && c.1 == c.2, "{}", c.to_hex());
            }
        }
    }

    #[test]
    fn aubergine_keeps_the_shipped_values() {
        let p = palette(ThemeId::Aubergine, None);
        let got = [
            p.sidebar_bg,
            p.sidebar_bg_dark,
            p.sidebar_text,
            p.sidebar_text_dark,
            p.hover_dark,
            p.underline,
            p.underline_dark,
            p.badge_bg,
            p.badge_bg_dark,
            p.badge_text,
            p.badge_text_dark,
        ];
        let want = [
            0xefe9f0ff, 0x211325ff, 0x5e345eff, 0xbda9c3ff, 0xefe1f514, 0x611f69ff, 0xe3ceebff,
            0x83388aff, 0xcfa1deff, 0xf9edffff, 0x200221ff,
        ];
        assert_eq!(got, want);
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
