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

/// Which side of the row with an open edit box another row is on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BesideEdit {
    Above,
    Below,
}

/// Where row `ts` is beside row `edited`, `None` unless the two are next to each other. `rows`
/// are the pane's, by ts, top first.
pub fn beside_edit<'a>(
    rows: impl IntoIterator<Item = &'a str>,
    ts: &str,
    edited: &str,
) -> Option<BesideEdit> {
    let mut before = None;
    for row in rows {
        match before {
            Some(b) if b == edited && row == ts => return Some(BesideEdit::Below),
            Some(b) if b == ts && row == edited => return Some(BesideEdit::Above),
            _ => before = Some(row),
        }
    }
    None
}

/// `rise`, held off the edit box of the row beside. Below the edit the toolbar goes no higher
/// than its own row's top. Above it, it ends at most `band` under its own row, where the box
/// starts: a `row` (its height) too short for that has it higher.
pub fn rise_off_edit(rise: f32, side: BesideEdit, row: Option<f32>, height: f32, band: f32) -> f32 {
    match side {
        BesideEdit::Below => rise.min(0.0),
        BesideEdit::Above => row.map_or(rise, |row| rise.max(height - row - band)),
    }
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

/// `rise`, unless the toolbar (`bar_x` wide, `height` tall) would then lie over one of `chips`
/// (top first) both across and down: then it drops to start at that chip's bottom, never past
/// `floor`, the bottom of what of the list is in sight. That can be below the row, which keeps
/// the pointer through [`bridge`]. A row wholly above `ceiling`, the top of what is in sight,
/// takes its toolbar with it.
pub fn clear_of_chip(
    rise: f32,
    row: VSpan,
    bar_x: [f32; 2],
    height: f32,
    chips: &[Block],
    ceiling: f32,
    floor: f32,
) -> f32 {
    if row.bottom <= ceiling {
        return rise;
    }
    let top = row.top - rise;
    let below = chips.iter().fold(top, |at, chip| {
        let down = at < chip.y.bottom && chip.y.top < at + height;
        if across(bar_x, chip.x) && down {
            chip.y.bottom
        } else {
            at
        }
    });
    if below == top {
        return rise;
    }
    row.top - below.min((floor - height).max(top))
}

/// `rise`, unless the toolbar (`bar_x` wide, `height` tall) would then lie over the `pill` that
/// floats over the list's end: then it goes up to end at the pill's top, no higher than
/// `ceiling`, the top of what of the list is in sight. The pill keeps its place, so that the
/// pointer can reach it from any row.
pub fn clear_of_pill(
    rise: f32,
    row: VSpan,
    bar_x: [f32; 2],
    height: f32,
    pill: Block,
    ceiling: f32,
) -> f32 {
    let top = row.top - rise;
    let meets = across(bar_x, pill.x) && top < pill.y.bottom && pill.y.top < top + height;
    if !meets {
        return rise;
    }
    row.top - (pill.y.top - height).max(ceiling.min(top))
}

/// The height of the strip over a row whose toolbar rose off it, which is the row's too: from
/// the toolbar's top down to the row's, so also under the toolbar, which takes no pointer while
/// its row has none. `None` where the toolbar reaches its row by itself.
pub fn bridge_above(rise: f32, height: f32) -> Option<f32> {
    (rise > height).then_some(rise)
}

/// Where the pill of the next day's chip is, `height` tall, below the last `row` of a day: its
/// own row's `inset` under it, until it stops where a stuck one does, at `stuck`.
pub fn next_day_chip(row: VSpan, inset: f32, stuck: f32, height: f32) -> VSpan {
    let top = (row.bottom + inset).max(stuck);
    VSpan {
        top,
        bottom: top + height,
    }
}

/// The height of the strip between a row and a toolbar that dropped below it, which is the
/// row's too so that the pointer gets across: from `overlap` above the row's bottom to the
/// toolbar. `None` where the toolbar reaches its row by itself.
pub fn bridge(rise: f32, row: VSpan, overlap: f32) -> Option<f32> {
    let gap = (row.top - rise) - (row.bottom - overlap);
    (gap > 0.0).then_some(gap)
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

    const CHIP: Block = Block {
        x: [200.0, 300.0],
        y: VSpan {
            top: 105.0,
            bottom: 135.0,
        },
    };

    const ROW: VSpan = VSpan {
        top: 130.0,
        bottom: 200.0,
    };

    /// A toolbar 40 tall, 39 above its row, in a list in sight from y 100 to 600.
    fn cleared(row: VSpan, bar_x: [f32; 2], chips: &[Block]) -> f32 {
        clear_of_chip(39.0, row, bar_x, 40.0, chips, 100.0, 600.0)
    }

    #[test]
    fn drops_below_a_chip_it_would_cover() {
        assert_eq!(cleared(ROW, [250.0, 500.0], &[CHIP]), -5.0);
    }

    #[test]
    fn drops_below_a_chip_even_off_its_row() {
        let sliver = VSpan {
            top: 110.0,
            bottom: 125.0,
        };
        // At y 135, though the row ends at 125.
        assert_eq!(cleared(sliver, [250.0, 500.0], &[CHIP]), -25.0);
        // A row out of sight takes it along.
        let gone = VSpan {
            top: 60.0,
            bottom: 100.0,
        };
        assert_eq!(cleared(gone, [250.0, 500.0], &[CHIP]), 39.0);
    }

    #[test]
    fn drops_below_the_next_days_chip_too() {
        let next = Block {
            x: [200.0, 300.0],
            y: VSpan {
                top: 140.0,
                bottom: 170.0,
            },
        };
        assert_eq!(cleared(ROW, [250.0, 500.0], &[CHIP, next]), -40.0);
    }

    #[test]
    fn stays_in_the_list_when_there_is_no_room_below_the_chip() {
        let top =
            |floor| ROW.top - clear_of_chip(39.0, ROW, [250.0, 500.0], 40.0, &[CHIP], 100.0, floor);
        // The list ends under the composer at 160: the toolbar ends there too.
        assert_eq!(top(160.0), 120.0);
        // And never goes back above where the layout put it.
        assert_eq!(top(100.0), 91.0);
    }

    #[test]
    fn rises_off_the_pill_over_the_lists_end() {
        const PILL: Block = Block {
            x: [200.0, 300.0],
            y: VSpan {
                top: 550.0,
                bottom: 585.0,
            },
        };
        let top = |at: f32, bar_x| {
            let row = VSpan {
                top: at,
                bottom: at + 30.0,
            };
            at - clear_of_pill(39.0, row, bar_x, 40.0, PILL, 100.0)
        };
        let across = [250.0, 500.0];
        // Above the pill by itself, ending just at it.
        assert_eq!(top(549.0, across), 510.0);
        // It would reach into the pill: up to end at its top, for every row down there.
        assert_eq!(top(555.0, across), 510.0);
        assert_eq!(top(590.0, across), 510.0);
        // Beside the pill, or wholly under it: as it was.
        assert_eq!(top(555.0, [300.0, 500.0]), 516.0);
        assert_eq!(top(625.0, across), 586.0);
        // No room above the pill: as high as the list's top, no higher.
        let row = VSpan {
            top: 560.0,
            bottom: 590.0,
        };
        assert_eq!(
            row.top - clear_of_pill(39.0, row, across, 40.0, PILL, 515.0),
            515.0
        );
        // A strip joins it to its row only where it left it.
        assert_eq!(bridge_above(45.0, 40.0), Some(45.0));
        assert_eq!(bridge_above(39.0, 40.0), None);
    }

    #[test]
    fn stays_where_it_does_not_meet_the_chip() {
        // Beside it.
        assert_eq!(cleared(ROW, [300.0, 500.0], &[CHIP]), 39.0);
        // Far below it.
        let low = VSpan {
            top: 300.0,
            bottom: 370.0,
        };
        assert_eq!(cleared(low, [250.0, 500.0], &[CHIP]), 39.0);
    }

    #[test]
    fn the_next_days_chip_follows_its_row_up_to_where_it_sticks() {
        let at = |bottom| next_day_chip(VSpan { top: 0.0, bottom }, 3.0, 105.0, 30.0);
        assert_eq!((at(200.0).top, at(200.0).bottom), (203.0, 233.0));
        assert_eq!(at(80.0).top, 105.0);
    }

    #[test]
    fn a_strip_joins_a_toolbar_that_left_its_row() {
        let row = VSpan {
            top: 80.0,
            bottom: 110.0,
        };
        // The toolbar at y 135, the row's last point at 109.
        assert_eq!(bridge(-55.0, row, 1.0), Some(26.0));
        // Just under the row, or above it: nothing to join.
        assert_eq!(bridge(-29.0, row, 1.0), None);
        assert_eq!(bridge(39.0, row, 1.0), None);
    }

    #[test]
    fn keeps_off_the_edit_box_beside_it() {
        let side = |ts| beside_edit(["a", "b", "c", "d"], ts, "b");
        assert_eq!(side("a"), Some(BesideEdit::Above));
        assert_eq!(side("c"), Some(BesideEdit::Below));
        assert_eq!((side("b"), side("d")), (None, None));

        let off = |rise, side, row| rise_off_edit(rise, side, row, 40.0, 8.0);
        assert_eq!(off(39.0, BesideEdit::Below, Some(26.0)), 0.0);
        assert_eq!(off(-25.0, BesideEdit::Below, Some(26.0)), -25.0);
        // Pushed below a short row: back up, to end where the box starts.
        assert_eq!(off(-25.0, BesideEdit::Above, Some(26.0)), 6.0);
        assert_eq!(off(16.0, BesideEdit::Above, Some(26.0)), 16.0);
        assert_eq!(off(-25.0, BesideEdit::Above, None), -25.0);
    }

    #[test]
    fn meets_a_centred_chip_only_in_a_narrow_list() {
        // A chip 200 wide in the middle, a toolbar 270 wide that ends 10 short of the edge.
        let meets = |width: f32| may_meet_chip([width - 280.0, width - 10.0], [0.0, width], 200.0);
        assert!(meets(759.0));
        assert!(!meets(760.0));
    }
}
