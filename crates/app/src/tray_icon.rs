//! The tray icon. macOS draws our glyph, the hash of the app icon: an unread conversation adds a
//! dot at the top right, mentions a larger one. Drawn here (alpha mask, supersampled), so the
//! system tints it as a template image. Windows and Linux show the app icon in colour, with the dot
//! `scripts/make-icon` puts on it.

use rune::TrayIcon;
use slack_core::TrayGlyph;

/// The drawing grid: 22 by 23 pt, in half points (the 2x bitmap's pixels).
const GRID: (u32, u32) = (44, 46);
/// Samples per pixel side.
const SS: u32 = 4;
/// How far the uprights lean, in degrees.
const SLANT: f32 = 12.0;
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

/// One of the hash's uprights, around `(cx, 25)`: turned clockwise on screen, so the point is
/// turned back before the test.
fn in_upright(x: f32, y: f32, cx: f32) -> bool {
    let (sin, cos) = SLANT.to_radians().sin_cos();
    let (dx, dy) = (x - cx, y - 25.0);
    in_round_rect(
        cos * dx + sin * dy,
        cos * dy - sin * dx,
        (-2.5, -16.0, 2.5, 16.0),
        2.5,
    )
}

/// Whether the glyph covers the point `(x, y)` of the grid (y down).
fn covers(glyph: TrayGlyph, x: f32, y: f32) -> bool {
    // The dot's centre and radius, and the radius cut clear around it. The dot stays a grid unit
    // (half a point) inside the canvas.
    let dot = match glyph {
        TrayGlyph::Plain => None,
        TrayGlyph::Unread => Some(((35.0, 7.0), 6.0, 9.0)),
        TrayGlyph::Mentions => Some(((35.0, 9.0), 8.0, 11.5)),
    };
    if let Some((c, r, cut)) = dot
        && in_disc(x, y, c, cut)
    {
        return in_disc(x, y, c, r);
    }
    in_upright(x, y, 15.0)
        || in_upright(x, y, 27.0)
        || in_round_rect(x, y, (5.0, 16.5, 37.0, 21.5), 2.5)
        || in_round_rect(x, y, (5.0, 28.5, 37.0, 33.5), 2.5)
}

/// The size of the glyph's bitmap at `density` pixels per point.
fn size(density: u32) -> (u32, u32) {
    (GRID.0 / 2 * density, GRID.1 / 2 * density)
}

/// The glyph as straight-alpha RGBA at `density` pixels per point, all pixels `rgb`.
pub fn pixels(glyph: TrayGlyph, density: u32, rgb: [u8; 3]) -> Vec<u8> {
    let (w, h) = size(density);
    let scale = GRID.0 as f32 / w as f32;
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for py in 0..h {
        for pxl in 0..w {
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

/// The macOS icon: 22 by 23 pt with a 2x bitmap, a template image.
fn template_icon(glyph: TrayGlyph) -> TrayIcon {
    let make = |d| {
        let (w, h) = size(d);
        TrayIcon::rgba(w, h, pixels(glyph, d, [0; 3]))
    };
    let (w, h) = size(1);
    make(1)
        .with_representation(make(2))
        // Without it the system scales the height to the menu bar's 22 pt.
        .point_size(w as f32, h as f32)
        .template(true)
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

    /// The 2x alpha at viewBox point `(x, y)` (44 by 46).
    fn at(a: &[u8], x: u32, y: u32) -> u8 {
        a[(y * 44 + x) as usize]
    }

    fn alpha(g: TrayGlyph) -> Vec<u8> {
        pixels(g, 2, [0; 3]).chunks(4).map(|p| p[3]).collect()
    }

    /// A point inside each of the hash's four bars, away from every dot.
    const BARS: [(u32, u32); 4] = [(15, 24), (27, 24), (8, 18), (8, 30)];

    #[test]
    fn plain_is_a_hash_with_slanted_uprights() {
        let a = alpha(TrayGlyph::Plain);
        assert_eq!(a.len(), 44 * 46);
        for (x, y) in BARS {
            assert_eq!(at(&a, x, y), 255, "bar at {x},{y}");
        }
        // The uprights lean right at the top and left at the bottom.
        assert_eq!(at(&a, 18, 11), 255);
        assert_eq!(at(&a, 12, 39), 255);
        assert_eq!(at(&a, 12, 11), 0);
        // Between the bars, and where a dot would be.
        assert_eq!(at(&a, 21, 25), 0);
        assert_eq!(at(&a, 39, 4), 0);
    }

    /// Nothing reaches the canvas edge, so no dot is cut off flat: half a point stays clear.
    #[test]
    fn every_state_keeps_the_outermost_pixels_clear() {
        for g in [TrayGlyph::Plain, TrayGlyph::Unread, TrayGlyph::Mentions] {
            let a = alpha(g);
            for x in 0..44 {
                assert_eq!((at(&a, x, 0), at(&a, x, 45)), (0, 0), "{g:?} column {x}");
            }
            for y in 0..46 {
                assert_eq!((at(&a, 0, y), at(&a, 43, y)), (0, 0), "{g:?} row {y}");
            }
        }
    }

    #[test]
    fn unread_and_mentions_add_a_dot_with_a_clear_ring_around_it() {
        let plain = alpha(TrayGlyph::Plain);
        let unread = alpha(TrayGlyph::Unread);
        let mentions = alpha(TrayGlyph::Mentions);
        assert_eq!(at(&unread, 35, 7), 255);
        assert_eq!(at(&mentions, 34, 7), 255);
        // The bigger dot reaches where the unread one does not.
        assert_eq!((at(&unread, 41, 7), at(&mentions, 41, 7)), (0, 255));
        // The ring cuts into the right upright, which stays elsewhere.
        assert_eq!((at(&plain, 29, 11), at(&unread, 29, 11)), (255, 0));
        assert_eq!((at(&plain, 28, 17), at(&mentions, 28, 17)), (255, 0));
        for (x, y) in BARS {
            assert_eq!((at(&unread, x, y), at(&mentions, x, y)), (255, 255));
        }
    }

    /// Only Windows and Linux use these; a bad asset would panic there.
    #[test]
    fn the_colour_icons_decode() {
        for g in [TrayGlyph::Plain, TrayGlyph::Unread, TrayGlyph::Mentions] {
            colour_icon(g);
        }
    }
}
