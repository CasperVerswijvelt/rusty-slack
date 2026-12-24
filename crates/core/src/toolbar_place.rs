//! Where the compact layout's message toolbar sits. A compact row has no header line for it to
//! overlap, so it goes above the row. Where the message area has no room there it goes below, so
//! that it does not hide the text of the hovered message.

/// A vertical extent on screen, in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VSpan {
    pub top: f32,
    pub bottom: f32,
}

/// How far above its row's top the top of the toolbar goes, negative for below it, or `None` for
/// a row with no part in `area`: it has no toolbar. `area` is what of the message list is in
/// sight, `height` the toolbar's, `rise` what puts it just above the row's text and `overlap`
/// how far it reaches into the row's bottom padding when below.
pub fn toolbar_rise(row: VSpan, area: VSpan, height: f32, rise: f32, overlap: f32) -> Option<f32> {
    if row.bottom <= area.top || row.top >= area.bottom {
        return None;
    }
    if row.top - rise >= area.top {
        return Some(rise);
    }
    let below = (row.bottom - overlap).max(area.top);
    if below + height <= area.bottom {
        return Some(row.top - below);
    }
    // The row fills the area: at its top, over the text, where it can be reached.
    Some(row.top - area.top)
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: VSpan = VSpan {
        top: 100.0,
        bottom: 600.0,
    };

    fn place(top: f32, bottom: f32) -> Option<f32> {
        toolbar_rise(VSpan { top, bottom }, AREA, 40.0, 39.0, 1.0)
    }

    fn rise(top: f32, bottom: f32) -> f32 {
        place(top, bottom).expect("a row in sight")
    }

    #[test]
    fn none_once_the_row_is_out_of_the_area() {
        assert_eq!(place(70.0, 100.0), None);
        assert_eq!(place(-500.0, -470.0), None);
        assert_eq!(place(600.0, 630.0), None);
        assert_eq!(place(900.0, 930.0), None);
    }

    #[test]
    fn above_the_row_when_the_area_has_room() {
        assert_eq!(rise(139.0, 170.0), 39.0);
        assert_eq!(rise(400.0, 430.0), 39.0);
    }

    #[test]
    fn below_the_row_at_the_top_of_the_area() {
        // Its top is at y 129, under the row's text.
        assert_eq!(rise(100.0, 130.0), -29.0);
        // Scrolled partly out: still under the row.
        assert_eq!(rise(80.0, 130.0), -49.0);
        // Only the padding left in sight: it stays inside the area.
        assert_eq!(rise(60.0, 100.5), -40.0);
    }

    #[test]
    fn a_row_that_fills_the_area_keeps_it_at_the_top() {
        assert_eq!(rise(110.0, 590.0), 10.0);
        assert_eq!(rise(-50.0, 800.0), -150.0);
    }
}
