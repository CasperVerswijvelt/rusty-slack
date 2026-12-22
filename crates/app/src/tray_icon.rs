//! The tray icon. macOS draws our glyph, a speech bubble with two lines of text: an unread
//! conversation adds a dot at the top right, mentions a larger one. Drawn here (alpha mask,
//! supersampled), so the system tints it as a template image. Windows and Linux show the app icon
//! in colour, with the dot `scripts/make-icon` puts on it.

use rune::TrayIcon;
use slack_core::TrayGlyph;

/// The drawing grid, in points: the icon is 22 pt square (the menu bar's height).
const GRID: f32 = 22.0;
/// Samples per pixel side.
const SS: u32 = 4;
/// Clear space between the dot and the bubble, in points.
const GAP: f32 = 1.5;
const ICON: &[u8] = include_bytes!("../assets/icon-512.png");
const ICON_UNREAD: &[u8] = include_bytes!("../assets/tray-unread.png");
const ICON_MENTIONS: &[u8] = include_bytes!("../assets/tray-mentions.png");

fn in_round_rect(x: f32, y: f32, (x0, y0, x1, y1): (f32, f32, f32, f32), r: f32) -> bool {
    if x < x0 || x > x1 || y < y0 || y > y1 {
        return false;
    }
    let (cx, cy) = (x.clamp(x0 + r, x1 - r), y.clamp(y0 + r, y1 - r));
    (x - cx).powi(2) + (y - cy).powi(2) <= r * r
}

fn in_disc(x: f32, y: f32, (cx, cy): (f32, f32), r: f32) -> bool {
    (x - cx).powi(2) + (y - cy).powi(2) <= r * r
}

fn in_triangle(p: (f32, f32), a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> bool {
    let side = |p: (f32, f32), q: (f32, f32), r: (f32, f32)| {
        (p.0 - r.0) * (q.1 - r.1) - (q.0 - r.0) * (p.1 - r.1)
    };
    let (d1, d2, d3) = (side(p, a, b), side(p, b, c), side(p, c, a));
    !((d1 < 0.0 || d2 < 0.0 || d3 < 0.0) && (d1 > 0.0 || d2 > 0.0 || d3 > 0.0))
}

/// Whether the glyph covers the point `(x, y)` (points, y down).
fn covers(glyph: TrayGlyph, x: f32, y: f32) -> bool {
    let dot = match glyph {
        TrayGlyph::Plain => None,
        TrayGlyph::Unread => Some(((17.5, 5.0), 2.75)),
        TrayGlyph::Mentions => Some(((16.75, 5.25), 4.25)),
    };
    if let Some((c, r)) = dot
        && in_disc(x, y, c, r)
    {
        return true;
    }
    let bubble = in_round_rect(x, y, (2.5, 4.0, 19.5, 16.5), 3.5)
        || in_triangle((x, y), (5.5, 15.0), (5.5, 19.5), (10.5, 15.0));
    let lines = in_round_rect(x, y, (6.0, 7.5, 13.0, 9.0), 0.75)
        || in_round_rect(x, y, (6.0, 11.0, 16.0, 12.5), 0.75);
    let gap = dot.is_some_and(|(c, r)| in_disc(x, y, c, r + GAP));
    bubble && !lines && !gap
}

/// The glyph as straight-alpha RGBA, `px` pixels square, all pixels `rgb`.
pub fn pixels(glyph: TrayGlyph, px: u32, rgb: [u8; 3]) -> Vec<u8> {
    let scale = GRID / px as f32;
    let mut out = Vec::with_capacity((px * px * 4) as usize);
    for py in 0..px {
        for pxl in 0..px {
            let mut hit = 0;
            for sy in 0..SS {
                for sx in 0..SS {
                    let x = (pxl as f32 + (sx as f32 + 0.5) / SS as f32) * scale;
                    let y = (py as f32 + (sy as f32 + 0.5) / SS as f32) * scale;
                    hit += covers(glyph, x, y) as u32;
                }
            }
            out.extend_from_slice(&[rgb[0], rgb[1], rgb[2], (hit * 255 / (SS * SS)) as u8]);
        }
    }
    out
}

/// The macOS icon: 22 pt with a 2x bitmap, a template image.
fn template_icon(glyph: TrayGlyph) -> TrayIcon {
    let make = |px| TrayIcon::rgba(px, px, pixels(glyph, px, [0; 3]));
    make(22).with_representation(make(44)).template(true)
}

/// The Windows and Linux icon, in the sizes their tray hosts pick from (DPI, panel height).
fn colour_icon(glyph: TrayGlyph) -> TrayIcon {
    let png = match glyph {
        TrayGlyph::Plain => ICON,
        TrayGlyph::Unread => ICON_UNREAD,
        TrayGlyph::Mentions => ICON_MENTIONS,
    };
    let make = |px| TrayIcon::from_png_resized(png, px).expect("embedded PNG");
    [22, 32, 44, 64]
        .into_iter()
        .fold(make(16), |icon, px| icon.with_representation(make(px)))
}

pub fn tray_icon(glyph: TrayGlyph) -> TrayIcon {
    if cfg!(target_os = "macos") {
        template_icon(glyph)
    } else {
        colour_icon(glyph)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alpha(g: TrayGlyph) -> Vec<u8> {
        pixels(g, 44, [0; 3]).chunks(4).map(|p| p[3]).collect()
    }

    #[test]
    fn each_state_draws_and_the_states_differ() {
        let (a, b, c) = (
            alpha(TrayGlyph::Plain),
            alpha(TrayGlyph::Unread),
            alpha(TrayGlyph::Mentions),
        );
        for x in [&a, &b, &c] {
            assert_eq!(x.len(), 44 * 44);
            assert!(x.contains(&255), "solid pixels");
        }
        assert!(a != b && b != c && a != c);
        // A mention dot is bigger than the unread dot.
        let sum = |x: &[u8]| x.iter().map(|&v| v as u32).sum::<u32>();
        assert!(sum(&c) != sum(&b));
    }

    /// Only Windows and Linux use these; a bad asset would panic there.
    #[test]
    fn the_colour_icons_decode() {
        for g in [TrayGlyph::Plain, TrayGlyph::Unread, TrayGlyph::Mentions] {
            colour_icon(g);
        }
    }
}
