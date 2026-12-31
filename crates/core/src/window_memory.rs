//! The main window as the last run left it: what is kept and how it comes back.

use serde::{Deserialize, Serialize};

/// The largest side kept, in px: past this a saved value is damage.
const MAX_SIDE: u32 = 20_000;

/// The window's normal frame and whether it covered the screen. In physical px.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedWindow {
    /// The frame's top-left.
    pub x: i32,
    pub y: i32,
    /// The content's size.
    pub width: u32,
    pub height: u32,
    /// Physical px per 100 points (200 on a Retina screen).
    pub scale_percent: u32,
    #[serde(default)]
    pub maximized: bool,
    #[serde(default)]
    pub full_screen: bool,
}

impl SavedWindow {
    /// What to keep after `now`. A full-screen or maximized window's size is the screen's, so
    /// the last normal frame stays and only the state changes; a minimized one changes nothing.
    pub fn remember(before: Option<Self>, now: Self, minimized: bool) -> Option<Self> {
        if minimized {
            return before;
        }
        if now.full_screen {
            return before.map(|b| SavedWindow {
                full_screen: true,
                ..b
            });
        }
        if now.maximized {
            return before.map(|b| SavedWindow {
                maximized: true,
                full_screen: false,
                ..b
            });
        }
        now.sane().or(before)
    }

    /// Itself, unless the size or scale cannot be a window's.
    pub fn sane(self) -> Option<Self> {
        let side = |v| (1..=MAX_SIDE).contains(&v);
        let scale = (25..=1000).contains(&self.scale_percent);
        (side(self.width) && side(self.height) && scale).then_some(self)
    }

    /// Physical px per point.
    pub fn scale(&self) -> f64 {
        f64::from(self.scale_percent) / 100.0
    }

    /// The content size in points, at least `min`.
    pub fn points(&self, min: (f32, f32)) -> (f32, f32) {
        let k = self.scale() as f32;
        let side = |v: u32, min: f32| (v as f32 / k).max(min);
        (side(self.width, min.0), side(self.height, min.1))
    }
}

/// The size to give a window of `size` on a screen whose usable area is `screen` (points), or
/// `None` when it fits. A window saved on a larger screen is brought inside this one; never
/// under `min`.
pub fn fitted_to_screen(
    size: (f32, f32),
    screen: (f32, f32),
    min: (f32, f32),
) -> Option<(f32, f32)> {
    let side = |v: f32, screen: f32, min: f32| v.min(screen.max(min));
    let to = (side(size.0, screen.0, min.0), side(size.1, screen.1, min.1));
    (to != size).then_some(to)
}

/// Where to move a window of `size` at `position` so it lies inside `area` (its corner and
/// size; all in points), or `None` when it does already. Larger than the area, it starts at
/// the area's corner.
pub fn moved_onto_screen(
    position: (f64, f64),
    size: (f64, f64),
    area: ((f64, f64), (f64, f64)),
) -> Option<(f64, f64)> {
    let axis = |at: f64, len: f64, from: f64, room: f64| at.min(from + room - len).max(from);
    let to = (
        axis(position.0, size.0, area.0.0, area.1.0),
        axis(position.1, size.1, area.0.1, area.1.1),
    );
    (to != position).then_some(to)
}

/// Where to move a window whose frame is at `frame` and content of `size` at `content`, so the
/// content lies inside `area` across and it starts no higher than its title bar (the room above
/// the content, none where the app draws its own). Side borders may hang over. In points.
pub fn window_onto_screen(
    frame: (f64, f64),
    content: (f64, f64),
    size: (f64, f64),
    area: ((f64, f64), (f64, f64)),
) -> Option<(f64, f64)> {
    let inset = (content.0 - frame.0, (content.1 - frame.1).max(0.0));
    let shown = (size.0, size.1 + inset.1);
    let to = moved_onto_screen((content.0, frame.1), shown, area)?;
    Some((to.0 - inset.0, to.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NORMAL: SavedWindow = SavedWindow {
        x: 100,
        y: 50,
        width: 2400,
        height: 1600,
        scale_percent: 200,
        maximized: false,
        full_screen: false,
    };

    fn screen_sized() -> SavedWindow {
        SavedWindow {
            x: 0,
            y: 0,
            width: 3456,
            height: 2234,
            ..NORMAL
        }
    }

    #[test]
    fn full_screen_and_maximized_keep_the_normal_frame() {
        let full = SavedWindow {
            full_screen: true,
            ..screen_sized()
        };
        let kept = SavedWindow::remember(Some(NORMAL), full, false);
        assert_eq!(
            kept,
            Some(SavedWindow {
                full_screen: true,
                ..NORMAL
            })
        );
        let max = SavedWindow {
            maximized: true,
            ..screen_sized()
        };
        assert_eq!(
            SavedWindow::remember(kept, max, false),
            Some(SavedWindow {
                maximized: true,
                ..NORMAL
            })
        );
        // Back to normal: the new frame, the states gone.
        assert_eq!(SavedWindow::remember(kept, NORMAL, false), Some(NORMAL));
        // Nothing normal seen yet: no screen-sized frame is made up.
        assert_eq!(SavedWindow::remember(None, full, false), None);
        assert_eq!(SavedWindow::remember(None, max, false), None);
    }

    #[test]
    fn minimized_and_broken_frames_change_nothing() {
        let other = SavedWindow {
            x: -32000,
            ..NORMAL
        };
        assert_eq!(
            SavedWindow::remember(Some(NORMAL), other, true),
            Some(NORMAL)
        );
        for broken in [
            SavedWindow { width: 0, ..NORMAL },
            SavedWindow {
                height: MAX_SIDE + 1,
                ..NORMAL
            },
            SavedWindow {
                scale_percent: 0,
                ..NORMAL
            },
        ] {
            assert_eq!(broken.sane(), None);
            assert_eq!(
                SavedWindow::remember(Some(NORMAL), broken, false),
                Some(NORMAL)
            );
        }
    }

    #[test]
    fn the_size_in_points_is_at_least_the_minimum() {
        assert_eq!(NORMAL.points((600.0, 500.0)), (1200.0, 800.0));
        assert_eq!(NORMAL.points((1300.0, 900.0)), (1300.0, 900.0));
    }

    #[test]
    fn a_window_mostly_off_its_screen_is_moved_onto_it() {
        let area = ((0.0, 25.0), (1440.0, 875.0));
        let size = (1200.0, 800.0);
        assert_eq!(moved_onto_screen((100.0, 50.0), size, area), None);
        assert_eq!(
            moved_onto_screen((1300.0, 800.0), size, area),
            Some((240.0, 100.0))
        );
        assert_eq!(
            moved_onto_screen((-900.0, 0.0), size, area),
            Some((0.0, 25.0))
        );
        // A screen left of the main one, and a window too large for it.
        let left = ((-800.0, 0.0), (800.0, 600.0));
        assert_eq!(
            moved_onto_screen((-200.0, 100.0), size, left),
            Some((-800.0, 0.0))
        );
    }

    #[test]
    fn the_content_ends_on_the_screen_and_the_title_bar_stays_on_it() {
        let area = ((0.0, 0.0), (1024.0, 720.0));
        let at = |frame, content, size| window_onto_screen(frame, content, size, area);
        // Windows: 8 of unseen border beside the content, which may hang over the edge.
        let full = (1024.0, 720.0);
        assert_eq!(at((0.0, 0.0), (8.0, 0.0), full), Some((-8.0, 0.0)));
        assert_eq!(at((-8.0, 0.0), (0.0, 0.0), full), None);
        assert_eq!(
            at((500.0, 100.0), (508.0, 100.0), (800.0, 500.0)),
            Some((216.0, 100.0))
        );
        // A system title bar 30 high above the content never leaves the screen.
        assert_eq!(at((0.0, 0.0), (1.0, 30.0), (900.0, 690.0)), None);
        assert_eq!(
            at((50.0, 200.0), (51.0, 230.0), (900.0, 600.0)),
            Some((50.0, 90.0))
        );
    }

    #[test]
    fn a_window_larger_than_the_screen_is_brought_inside() {
        let min = (600.0, 500.0);
        assert_eq!(
            fitted_to_screen((1200.0, 800.0), (1440.0, 875.0), min),
            None
        );
        assert_eq!(
            fitted_to_screen((2500.0, 800.0), (1440.0, 875.0), min),
            Some((1440.0, 800.0))
        );
        assert_eq!(
            fitted_to_screen((2500.0, 1400.0), (1440.0, 875.0), min),
            Some((1440.0, 875.0))
        );
        // A screen smaller than the minimum: the minimum stays.
        assert_eq!(
            fitted_to_screen((1200.0, 800.0), (500.0, 400.0), min),
            Some((600.0, 500.0))
        );
    }
}
