//! The smallest window for a zoom level, and what makes room in a lower one.

/// Smallest window in view points (width, height) at any zoom, measured: below it the channel
/// header's tab strip needs more than the card has (728 plus the frame). A rail too low for its
/// tabs folds the last ones under More (`rail_split`), and with no room for even Home and More it
/// scrolls (its create and avatar tiles stay pinned at the bottom).
pub const MIN_WINDOW: (f32, f32) = (732.0, 540.0);

/// The zoom the window draws at: the saved step times the system's text size.
pub fn zoom_factor(zoom_percent: u16, text_scale: f32) -> f32 {
    f32::from(zoom_percent) / 100.0 * text_scale
}

/// The smallest window in window points at `zoom` ([`zoom_factor`]): [`MIN_WINDOW`] scaled by it,
/// so the layout still gets its view points. Never beyond `screen`, the visible area of the screen
/// (width, height) when known: there the layout has fewer view points than [`MIN_WINDOW`] and
/// degrades instead.
pub fn min_window(zoom: f32, screen: Option<(f32, f32)>) -> (f32, f32) {
    zoomed_onto(MIN_WINDOW, zoom, screen)
}

/// `size` in view points as window points at `zoom`, never beyond `screen`.
pub(crate) fn zoomed_onto(size: (f32, f32), zoom: f32, screen: Option<(f32, f32)>) -> (f32, f32) {
    let (w, h) = (size.0 * zoom, size.1 * zoom);
    match screen {
        Some((sw, sh)) => (w.min(sw), h.min(sh)),
        None => (w, h),
    }
}

/// What a window too low for its chrome folds away, so the messages keep their room. Only a
/// window under [`MIN_WINDOW`] in view points is: where the screen caps the minimum size.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LowWindow {
    /// The composer's formatting strip, which goes first.
    pub strip: bool,
    /// The channel header's tabs and the bookmarks bar.
    pub tabs: bool,
}

/// Under this height the tabs and bookmarks go too: without the strip alone, the messages no
/// longer keep half of the pane.
const TABS_FOLD_BELOW: f32 = 480.0;

/// What a window `view_h` view points high folds; nothing before it is measured (0).
pub fn low_window(view_h: f32) -> LowWindow {
    let under = |limit: f32| view_h > 0.0 && view_h < limit;
    LowWindow {
        // 1 pt of room: the window's own minimum in whole pixels can give back 539.96.
        strip: under(MIN_WINDOW.1 - 1.0),
        tabs: under(TABS_FOLD_BELOW),
    }
}

/// A screen's visible area in view-independent points, from the physical `work_area` size and
/// the display `scale` (physical pixels per point).
pub fn screen_points(work_area: (u32, u32), scale: f64) -> (f32, f32) {
    let k = scale.max(1.0) as f32;
    (work_area.0 as f32 / k, work_area.1 as f32 / k)
}

/// The size to resize a window of `current` size to so it is at least `min`, or None when it
/// already is. Never smaller than `current`: zooming out leaves the window alone.
pub fn grown_to_min(current: (f32, f32), min: (f32, f32)) -> Option<(f32, f32)> {
    let to = (current.0.max(min.0), current.1.max(min.1));
    (to != current).then_some(to)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_with_zoom() {
        assert_eq!(min_window(1.0, None), MIN_WINDOW);
        assert_eq!(min_window(1.5, None), (1098.0, 810.0));
        assert_eq!(min_window(0.9, None), (658.8, 486.0));
    }

    #[test]
    fn the_system_text_size_multiplies_into_the_zoom() {
        assert_eq!(zoom_factor(100, 1.0), 1.0);
        assert_eq!(zoom_factor(150, 1.0), 1.5);
        assert_eq!(zoom_factor(150, 2.0), 3.0);
        let laptop = Some((1440.0, 875.0));
        assert_eq!(min_window(zoom_factor(150, 2.0), laptop), (1440.0, 875.0));
    }

    #[test]
    fn never_beyond_the_screen() {
        // A 13 inch laptop's visible area: 732x540 at 200% does not fit.
        let laptop = Some((1440.0, 875.0));
        assert_eq!(min_window(2.0, laptop), (1440.0, 875.0));
        assert_eq!(min_window(1.5, laptop), (1098.0, 810.0));
        assert_eq!(min_window(1.0, Some((600.0, 900.0))), (600.0, 540.0));
    }

    #[test]
    fn grows_never_shrinks() {
        assert_eq!(
            grown_to_min((732.0, 540.0), (1098.0, 810.0)),
            Some((1098.0, 810.0))
        );
        assert_eq!(
            grown_to_min((1200.0, 600.0), (1098.0, 810.0)),
            Some((1200.0, 810.0))
        );
        assert_eq!(grown_to_min((1200.0, 800.0), (732.0, 540.0)), None);
    }

    #[test]
    fn a_low_window_folds_the_strip_first_then_the_tabs() {
        let folds = |h| (low_window(h).strip, low_window(h).tabs);
        assert_eq!(folds(0.0), (false, false), "not measured yet");
        assert_eq!(folds(800.0), (false, false));
        assert_eq!(folds(MIN_WINDOW.1), (false, false));
        assert_eq!(folds(MIN_WINDOW.1 - 1.5), (true, false));
        // 1200x800 at 200%.
        assert_eq!(folds(400.0), (true, true));
    }

    #[test]
    fn the_windows_own_minimum_folds_nothing_after_rounding() {
        // Text at 14/13 on a 2x screen: whole pixels give back a little under 540 view points.
        let zoom = zoom_factor(100, 14.0 / 13.0);
        let height = (min_window(zoom, None).1 * 2.0).round() / 2.0 / zoom;
        assert!(height < MIN_WINDOW.1, "{height}");
        assert_eq!(low_window(height), LowWindow::default());
    }

    #[test]
    fn screen_points_divide_by_the_scale() {
        assert_eq!(screen_points((2880, 1750), 2.0), (1440.0, 875.0));
        assert_eq!(screen_points((1920, 1080), 0.5), (1920.0, 1080.0));
    }
}
