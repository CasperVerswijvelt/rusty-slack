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

/// A rectangle on screen: left and right edge, top and bottom.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Block {
    pub x: [f32; 2],
    pub y: VSpan,
}

/// Whether two extents from left to right share some width.
fn across(a: [f32; 2], b: [f32; 2]) -> bool {
    a[0] < b[1] && b[0] < a[1]
}

/// Whether a toolbar (`bar_x` wide) can lie across a chip centred in `list_x` and at most
/// `chip_width` wide: only then does a row have to know where it is to keep clear of one.
pub fn may_meet_chip(bar_x: [f32; 2], list_x: [f32; 2], chip_width: f32) -> bool {
    let mid = (list_x[0] + list_x[1]) / 2.0;
    across(bar_x, [mid - chip_width / 2.0, mid + chip_width / 2.0])
}

/// `rise`, unless the toolbar (`bar_x` wide, `height` tall) would then lie over `chip` both
/// across and down: then it drops to start at the chip's bottom, but at most `overlap` above the
/// row's bottom, so that the pointer still reaches it from its row, and never past `floor`, the
/// bottom of what of the list is in sight.
pub fn clear_of_chip(
    rise: f32,
    row: VSpan,
    bar_x: [f32; 2],
    height: f32,
    chip: Block,
    overlap: f32,
    floor: f32,
) -> f32 {
    let top = row.top - rise;
    let down = top < chip.y.bottom && chip.y.top < top + height;
    if !(across(bar_x, chip.x) && down) {
        return rise;
    }
    let below = chip.y.bottom.min(row.bottom - overlap).max(top);
    row.top - below.min((floor - height).max(top))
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

    /// A toolbar 40 tall, 39 above a row at y 130, under a chip from y 105 to 135.
    fn cleared(row: VSpan, bar_x: [f32; 2]) -> f32 {
        let chip = Block {
            x: [200.0, 300.0],
            y: VSpan {
                top: 105.0,
                bottom: 135.0,
            },
        };
        clear_of_chip(39.0, row, bar_x, 40.0, chip, 1.0, 600.0)
    }

    #[test]
    fn drops_below_a_chip_it_would_cover() {
        let row = VSpan {
            top: 130.0,
            bottom: 200.0,
        };
        assert_eq!(cleared(row, [250.0, 500.0]), -5.0);
    }

    #[test]
    fn stays_in_the_list_when_there_is_no_room_below_the_chip() {
        let row = VSpan {
            top: 130.0,
            bottom: 200.0,
        };
        let chip = Block {
            x: [200.0, 300.0],
            y: VSpan {
                top: 105.0,
                bottom: 135.0,
            },
        };
        let top =
            |floor| row.top - clear_of_chip(39.0, row, [250.0, 500.0], 40.0, chip, 1.0, floor);
        // The list ends under the composer at 160: the toolbar ends there too.
        assert_eq!(top(160.0), 120.0);
        // And never goes back above where the layout put it.
        assert_eq!(top(100.0), 91.0);
    }

    #[test]
    fn stays_where_it_does_not_meet_the_chip() {
        let row = VSpan {
            top: 130.0,
            bottom: 200.0,
        };
        // Beside it.
        assert_eq!(cleared(row, [300.0, 500.0]), 39.0);
        // Far below it.
        let low = VSpan {
            top: 300.0,
            bottom: 370.0,
        };
        assert_eq!(cleared(low, [250.0, 500.0]), 39.0);
    }

    #[test]
    fn meets_a_centred_chip_only_in_a_narrow_list() {
        // A chip 200 wide in the middle, a toolbar 270 wide that ends 10 short of the edge.
        let meets = |width: f32| may_meet_chip([width - 280.0, width - 10.0], [0.0, width], 200.0);
        assert!(meets(759.0));
        assert!(!meets(760.0));
    }

    #[test]
    fn never_drops_off_its_row() {
        let sliver = VSpan {
            top: 110.0,
            bottom: 125.0,
        };
        // Its top is at y 124, inside the row, not at the chip's bottom.
        assert_eq!(cleared(sliver, [250.0, 500.0]), -14.0);
    }
}
