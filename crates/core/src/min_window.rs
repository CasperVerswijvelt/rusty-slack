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

/// The main window's first size and smallest size at `zoom` ([`zoom_factor`]) on a screen whose
/// usable area is `screen` points: `wanted`, at least that minimum and never past the screen.
pub fn start_size(
    wanted: (f32, f32),
    zoom: f32,
    screen: Option<(f32, f32)>,
) -> ((f32, f32), (f32, f32)) {
    let min = min_window(zoom, screen);
    let mut size = grown_to_min(wanted, min).unwrap_or(wanted);
    if let Some((w, h)) = screen {
        size = (size.0.min(w), size.1.min(h));
    }
    (size, min)
}

/// A window the system put below its minimum, as a snap can on Windows: whether it was asked to
/// grow since it last met the minimum.
#[derive(Debug, Default)]
pub struct Undersized(bool);

impl Undersized {
    /// The size to resize a window of `size` to, once: after that it is left alone until a `size`
    /// that meets `min`, so a system that refuses is not fought. A point of room for rounding.
    pub fn grow(&mut self, size: (f32, f32), min: (f32, f32)) -> Option<(f32, f32)> {
        if size.0 > min.0 - 1.0 && size.1 > min.1 - 1.0 {
            self.0 = false;
            return None;
        }
        if std::mem::replace(&mut self.0, true) {
            return None;
        }
        grown_to_min(size, min)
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
    fn the_first_size_fits_the_work_area_at_any_scale() {
        let wanted = (1200.0, 800.0);
        let at = |work, scale| start_size(wanted, 1.0, Some(screen_points(work, scale)));
        // 1024x768 with a taskbar, then 1920x1080 at 100, 150 and 200%.
        assert_eq!(at((1024, 720), 1.0), ((1024.0, 720.0), MIN_WINDOW));
        assert_eq!(at((1920, 1008), 1.0), (wanted, MIN_WINDOW));
        assert_eq!(at((1920, 1008), 1.5), ((1200.0, 672.0), MIN_WINDOW));
        assert_eq!(at((1920, 1008), 2.0), ((960.0, 504.0), (732.0, 504.0)));
        // A size saved on a larger screen is clamped too.
        assert_eq!(
            start_size((3000.0, 1900.0), 1.0, Some((1920.0, 1008.0))).0,
            (1920.0, 1008.0)
        );
        // No screen known: as asked.
        assert_eq!(start_size(wanted, 1.0, None), (wanted, MIN_WINDOW));
    }

    #[test]
    fn a_saved_zoom_gives_its_minimum_capped_to_the_screen() {
        let wanted = (1200.0, 800.0);
        assert_eq!(
            start_size(wanted, 1.5, Some((1920.0, 1008.0))),
            ((1200.0, 810.0), (1098.0, 810.0))
        );
        assert_eq!(
            start_size(wanted, 2.0, Some((1024.0, 720.0))),
            ((1024.0, 720.0), (1024.0, 720.0))
        );
        // Smaller than the minimum: it starts at the minimum.
        assert_eq!(start_size((400.0, 300.0), 1.0, None).0, MIN_WINDOW);
    }

    #[test]
    fn an_undersized_window_grows_once_and_never_loops() {
        let mut undersized = Undersized::default();
        assert_eq!(undersized.grow((900.0, 650.0), MIN_WINDOW), None);
        // A half of a 1024 wide screen.
        assert_eq!(
            undersized.grow((498.0, 720.0), MIN_WINDOW),
            Some((732.0, 720.0))
        );
        // A system that refuses, or answers with another small size, is left alone.
        for size in [
            (498.0, 720.0),
            (600.0, 500.0),
            (498.0, 360.0),
            (498.0, 720.0),
        ] {
            assert_eq!(undersized.grow(size, MIN_WINDOW), None, "{size:?}");
        }
        // Back at the minimum, the next undersized one is answered again.
        assert_eq!(undersized.grow((732.0, 720.0), MIN_WINDOW), None);
        assert_eq!(
            undersized.grow((498.0, 360.0), MIN_WINDOW),
            Some(MIN_WINDOW)
        );
    }

    #[test]
    fn a_pixel_short_of_the_minimum_is_not_undersized() {
        let mut undersized = Undersized::default();
        assert_eq!(undersized.grow((731.5, 539.5), MIN_WINDOW), None);
    }

    #[test]
    fn a_grown_window_stays_in_a_work_area_off_the_origin() {
        let to = Undersized::default().grow((498.0, 360.0), MIN_WINDOW);
        let size = to.map(|(w, h)| (f64::from(w), f64::from(h))).unwrap();
        let area = ((1920.0, 40.0), (1024.0, 720.0));
        assert_eq!(
            crate::moved_onto_screen((2436.0, 400.0), size, area),
            Some((2212.0, 220.0))
        );
    }

    #[test]
    fn screen_points_divide_by_the_scale() {
        assert_eq!(screen_points((2880, 1750), 2.0), (1440.0, 875.0));
        assert_eq!(screen_points((1920, 1080), 0.5), (1920.0, 1080.0));
    }
}
