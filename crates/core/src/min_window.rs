//! The smallest window for a zoom level.

/// Smallest window in view points (width, height) at any zoom, measured: below it the channel
/// header's tab strip (needs 728 plus the frame) or the rail (533 plus the frame) passes the
/// card edge.
pub const MIN_WINDOW: (f32, f32) = (732.0, 540.0);

/// The smallest window in window points at `zoom_percent`: [`MIN_WINDOW`] scaled by the zoom, so
/// the layout still gets its view points. Never beyond `screen`, the visible area of the screen
/// (width, height) when known: there the layout has fewer view points than [`MIN_WINDOW`] and
/// degrades instead.
pub fn min_window(zoom_percent: u16, screen: Option<(f32, f32)>) -> (f32, f32) {
    let k = f32::from(zoom_percent) / 100.0;
    let (w, h) = (MIN_WINDOW.0 * k, MIN_WINDOW.1 * k);
    match screen {
        Some((sw, sh)) => (w.min(sw), h.min(sh)),
        None => (w, h),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_with_zoom() {
        assert_eq!(min_window(100, None), MIN_WINDOW);
        assert_eq!(min_window(150, None), (1098.0, 810.0));
        assert_eq!(min_window(90, None), (658.8, 486.0));
    }

    #[test]
    fn never_beyond_the_screen() {
        // A 13 inch laptop's visible area: 732x540 at 200% does not fit.
        let laptop = Some((1440.0, 875.0));
        assert_eq!(min_window(200, laptop), (1440.0, 875.0));
        assert_eq!(min_window(150, laptop), (1098.0, 810.0));
        assert_eq!(min_window(100, Some((600.0, 900.0))), (600.0, 540.0));
    }
}
