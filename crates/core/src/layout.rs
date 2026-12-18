//! Window layout rules that are logic, not drawing.

/// A sidebar width kept within `min..=max`: from a drag, or a stored value read back. A width that
/// is not a number (or a bound pair out of order) can never collapse the sidebar: it falls to `min`.
pub fn clamp_sidebar_width(w: f32, min: f32, max: f32) -> f32 {
    let max = max.max(min);
    if w.is_nan() { min } else { w.clamp(min, max) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sidebar_width_clamps_to_min_and_max() {
        let (min, max) = (250.0, 500.0);
        // A drag value.
        assert_eq!(clamp_sidebar_width(0.0, min, max), min, "dragged shut");
        assert_eq!(
            clamp_sidebar_width(-40.0, min, max),
            min,
            "dragged past the edge"
        );
        assert_eq!(
            clamp_sidebar_width(900.0, min, max),
            max,
            "dragged too wide"
        );
        assert_eq!(
            clamp_sidebar_width(300.0, min, max),
            300.0,
            "inside the range stays"
        );
        // A loaded value.
        assert_eq!(
            clamp_sidebar_width(f32::NAN, min, max),
            min,
            "a corrupt stored value"
        );
        assert_eq!(clamp_sidebar_width(f32::INFINITY, min, max), max);
        assert_eq!(clamp_sidebar_width(f32::NEG_INFINITY, min, max), min);
        assert_eq!(
            clamp_sidebar_width(100.0, min, max),
            min,
            "a stored value below the minimum"
        );
    }
}
