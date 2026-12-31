//! What is drawn on the sidebar and the rail, over the ground it is really drawn on. The
//! surfaces stay as derived or picked; our own overlays weaken first, then the ink moves.

use super::{
    BLACK, MIN_CONTRAST, Palette, SHAPE_CONTRAST, WHITE, closest_lightness, opaque, ring_on,
};
use crate::settings::Rgb;

pub(super) const PURE_BLACK: Rgb = Rgb(0, 0, 0);
/// An overlay weaker than this hardly shows: it turns away from its ink instead.
const FAINTEST: u8 = 0x0f;
/// The second line of a side list's row.
const PREVIEW_OPACITY: u8 = 85;
/// The ring around the active workspace's tile: white at 60% or more.
const RAIL_RING: u32 = 0xffffff99;
/// A muted row under Increase Contrast.
const MUTED_RAISED: f64 = 5.2;

/// The `0xRRGGBBAA` overlay `top` as drawn over `under`.
pub(super) fn over(top: u32, under: Rgb) -> Rgb {
    under.mix(opaque(top), f64::from(top as u8) / 255.0)
}

/// `ink` on the `0xRRGGBBAA` sidebar `ground`: its hue at the lightness closest to its own that
/// has `min` there, also under `hover`. Else near black or white, else pure.
pub fn ink_on_ground(ink: Rgb, ground: u32, hover: u32, min: f64) -> Rgb {
    let ground = opaque(ground);
    let hovered = over(hover, ground);
    let worst = |c: Rgb| c.contrast(ground).min(c.contrast(hovered));
    let found = closest_lightness(ink, |c| worst(c) >= min);
    if worst(found) >= min {
        return found;
    }
    let better = |a: Rgb, b: Rgb| if worst(a) >= worst(b) { a } else { b };
    let near = better(BLACK, WHITE);
    if worst(near) >= min {
        near
    } else {
        better(PURE_BLACK, WHITE)
    }
}

/// `ink` with `min` against both `a` and `b`, at its own hue. Else the grey that has `min` on
/// `b` and the most on `a`.
pub fn ink_between(ink: Rgb, a: Rgb, b: Rgb, min: f64) -> Rgb {
    let worst = |c: Rgb| c.contrast(a).min(c.contrast(b));
    let found = closest_lightness(ink, |c| worst(c) >= min);
    if worst(found) >= min {
        return found;
    }
    (0..=255)
        .map(|v| Rgb(v, v, v))
        .filter(|c| c.contrast(b) >= min)
        .max_by(|x, y| x.contrast(a).total_cmp(&y.contrast(a)))
        .unwrap_or(found)
}

/// [`ink_on_ground`] for text.
pub fn text_on_ground(text: Rgb, ground: u32, hover: u32) -> Rgb {
    ink_on_ground(text, ground, hover, MIN_CONTRAST)
}

/// The overlay `top` while what is on it `reads`, else the strongest weaker one that does, else
/// the same of `away`, the other way from the ink. `None` when none does.
fn fit_overlay(top: u32, away: Rgb, reads: impl Fn(u32) -> bool) -> Option<u32> {
    let alpha = top as u8;
    let weaker = |base: u32| {
        (FAINTEST..=alpha)
            .rev()
            .map(move |a| base & !0xff | u32::from(a))
    };
    weaker(top)
        .chain(weaker(away.rgba(alpha)))
        .find(|&o| reads(o))
}

/// `p` with a hover its sidebar text and ring read on, text that reads where no hover can make
/// it, and a letter tile the selected row's text reads on.
pub(super) fn fit_sidebar(mut p: Palette) -> Palette {
    let hover = |top: u32, ground: u32, inks: [u32; 2]| {
        let (ground, strong) = (opaque(ground), opaque(inks[1]));
        let dark_ink = strong.contrast(PURE_BLACK) < strong.contrast(WHITE);
        let away = if dark_ink { WHITE } else { PURE_BLACK };
        let ring = ring_on(ground);
        let fit = |inks: &[u32]| {
            fit_overlay(top, away, |o| {
                let hovered = over(o, ground);
                inks.iter()
                    .all(|&i| opaque(i).contrast(hovered) >= MIN_CONTRAST)
                    && ring.contrast(hovered) >= SHAPE_CONTRAST
            })
        };
        // Where no hover lets the softer ink read, the strong one decides and that one moves.
        fit(&inks)
            .or_else(|| fit(&inks[1..]))
            .unwrap_or_else(|| away.rgba(top as u8))
    };
    let strong = p.sidebar_text_strong;
    p.hover = hover(p.hover, p.sidebar_bg, [p.sidebar_text, strong]);
    let dark = [p.sidebar_text_dark; 2];
    p.hover_dark = hover(p.hover_dark, p.sidebar_bg_dark, dark);
    let text =
        |ink: u32, ground: u32, hover: u32| text_on_ground(opaque(ink), ground, hover).rgba(255);
    p.sidebar_text = text(p.sidebar_text, p.sidebar_bg, p.hover);
    p.sidebar_text_dark = text(p.sidebar_text_dark, p.sidebar_bg_dark, p.hover_dark);
    // A tile under dark text only lightens its ground.
    if opaque(p.selected_text) == WHITE {
        let reads = |o| {
            [p.selected_bg, p.selected_bg_dark]
                .iter()
                .all(|&bg| WHITE.contrast(over(o, opaque(bg))) >= MIN_CONTRAST)
        };
        let darker = PURE_BLACK.rgba(p.selected_tile as u8);
        p.selected_tile = fit_overlay(p.selected_tile, PURE_BLACK, reads).unwrap_or(darker);
    }
    p
}

/// The rail's overlays on its frame, under white letters and icons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RailInks {
    /// The fill of a selected item and of the create tile.
    pub tile: u32,
    pub hover: u32,
    /// The same two behind a letter: a workspace without an icon, you without a picture.
    pub letter_tile: u32,
    pub letter_hover: u32,
    /// The ring around the active workspace.
    pub ring: u32,
}

impl Palette {
    pub fn rail_inks(&self, dark: bool) -> RailInks {
        let frame = opaque(if dark { self.frame_dark } else { self.frame });
        let reads = |layers: &[u32], min: f64| {
            let ground = layers.iter().fold(frame, |g, &o| over(o, g));
            WHITE.contrast(ground) >= min
        };
        let fit = |top: u32, ok: &dyn Fn(u32) -> bool| {
            fit_overlay(top, PURE_BLACK, ok).unwrap_or_else(|| PURE_BLACK.rgba(top as u8))
        };
        let shape = SHAPE_CONTRAST;
        let tile = fit(self.rail_selected_tile, &|t| reads(&[t], shape));
        let hover = fit(self.rail_hover, &|h| reads(&[tile, h], shape));
        let letter_tile = fit(tile, &|t| reads(&[t], MIN_CONTRAST));
        // The letter's fill is a child: it lies over the hover.
        let letter_hover = fit(hover, &|h| reads(&[h, letter_tile], MIN_CONTRAST));
        let ring = (RAIL_RING as u8..=0xff)
            .map(|a| RAIL_RING & !0xff | u32::from(a))
            .find(|&r| WHITE.contrast(over(r, frame)) >= shape)
            .unwrap_or(0xffff_ffff);
        RailInks {
            tile,
            hover,
            letter_tile,
            letter_hover,
            ring,
        }
    }

    /// The sidebar, its text and its hover in one appearance.
    fn side(&self, dark: bool) -> (Rgb, Rgb, u32) {
        let (ground, text, hover) = if dark {
            (
                self.sidebar_bg_dark,
                self.sidebar_text_dark,
                self.hover_dark,
            )
        } else {
            (self.sidebar_bg, self.sidebar_text, self.hover)
        };
        (opaque(ground), opaque(text), hover)
    }

    /// How strongly a muted row's `#` and name are drawn over the sidebar: the faintest that
    /// still reads. Increase Contrast asks for more.
    pub fn muted_opacity(&self, dark: bool, contrast: bool) -> f32 {
        let (bg, text, _) = self.side(dark);
        let min = if contrast { MUTED_RAISED } else { MIN_CONTRAST };
        faintest(50, |a| bg.mix(text, a).contrast(bg) >= min)
    }

    /// How strongly a side list's preview is drawn: faded only as far as it reads, hovered too.
    pub fn preview_opacity(&self, dark: bool) -> f32 {
        let (bg, text, hover) = self.side(dark);
        faintest(PREVIEW_OPACITY, |a| {
            [bg, over(hover, bg)]
                .iter()
                .all(|&g| g.mix(text, a).contrast(g) >= MIN_CONTRAST)
        })
    }
}

/// The lowest opacity from `from` percent that `reads`, else 1.
fn faintest(from: u8, reads: impl Fn(f64) -> bool) -> f32 {
    (from..100)
        .find(|&a| reads(f64::from(a) / 100.0))
        .map_or(1.0, |a| f32::from(a) / 100.0)
}
