//! Colour maths on [`Rgb`]: hex, WCAG contrast, HSL.

use super::{GREY_CHROMA, GREY_FADE, MIN_CONTRAST, WHITE};
use crate::settings::Rgb;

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

    pub(super) fn rgba(self, a: u8) -> u32 {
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
    pub(super) fn luminance(self) -> f64 {
        0.2126 * Self::lin(self.0) + 0.7152 * Self::lin(self.1) + 0.0722 * Self::lin(self.2)
    }

    /// WCAG contrast ratio, 1 to 21.
    pub fn contrast(self, other: Rgb) -> f64 {
        let (a, b) = (self.luminance(), other.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// `t` of the way from `self` to `to`.
    pub(super) fn mix(self, to: Rgb, t: f64) -> Rgb {
        let m = |a: u8, b: u8| (f64::from(a) + (f64::from(b) - f64::from(a)) * t).round() as u8;
        Rgb(m(self.0, to.0), m(self.1, to.1), m(self.2, to.2))
    }

    /// Hue (0..6), saturation and lightness (0..1).
    pub(super) fn hsl(self) -> (f64, f64, f64) {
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

    pub(super) fn from_hsl(h: f64, s: f64, l: f64) -> Rgb {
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
    pub(super) fn shift_lightness(self, d: f64) -> Rgb {
        let (h, s, l) = self.hsl();
        Rgb::from_hsl(h, s, (l + d).clamp(0.0, 1.0))
    }

    /// This colour in the hue of `source`, with the same luminance, so it looks as light as
    /// before and keeps its contrast. A grey or nearly grey source gives a grey.
    pub(super) fn in_hue_of(self, source: Rgb) -> Rgb {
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
    pub(super) fn dark_enough_for_white(mut self) -> Rgb {
        for _ in 0..40 {
            if self.contrast(WHITE) >= MIN_CONTRAST {
                break;
            }
            self = self.shift_lightness(-0.03);
        }
        self
    }
}
