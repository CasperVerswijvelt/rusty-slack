//! How tall a menu that scrolls is: it ends half way down a row, so it looks cut, not complete.

/// A row of a menu: where it starts below the first, how tall it is, and whether it is a rule.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PeekRow {
    pub top: f32,
    pub height: f32,
    pub rule: bool,
}

/// How much of its last row a cut list shows. Over half, so a click on the middle still lands.
const PEEK: f32 = 0.6;

/// The height the list of `rows` gets in `room`: the tallest that shows about half of a row at
/// its end. `None` when `room` is that already, when every row fits, or when not even one whole
/// row would show above that half.
pub fn peek_height(rows: &[PeekRow], room: f32) -> Option<f32> {
    let content = rows.last().map_or(0.0, |r| r.top + r.height);
    if content <= room + 0.5 {
        return None;
    }
    let about_half = |r: &PeekRow| {
        let shown = (room - r.top) / r.height;
        !r.rule && (0.4..=0.65).contains(&shown)
    };
    if rows.iter().skip(1).any(about_half) {
        return None;
    }
    let ends = rows.iter().skip(1).filter(|r| !r.rule);
    let ends = ends.map(|r| r.top + r.height * PEEK);
    ends.take_while(|h| *h <= room + 0.5).last()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rows of 30, and rules of 10 where `rules` says.
    fn rows(n: usize, rules: &[usize]) -> Vec<PeekRow> {
        let mut top = 0.0;
        (0..n)
            .map(|i| {
                let rule = rules.contains(&i);
                let height = if rule { 10.0 } else { 30.0 };
                let row = PeekRow { top, height, rule };
                top += height;
                row
            })
            .collect()
    }

    #[test]
    fn a_menu_that_scrolls_ends_half_way_down_a_row() {
        let cases: &[(usize, &[usize], f32, Option<f32>)] = &[
            // Everything fits, to the half point.
            (4, &[], 120.0, None),
            (4, &[], 119.6, None),
            // The room ends on a row, or nearly: most of the row before.
            (6, &[], 120.0, Some(108.0)),
            (6, &[], 118.0, Some(108.0)),
            // About half a row shows already.
            (6, &[], 102.0, None),
            (6, &[], 109.0, None),
            // Three quarters of a row reads whole.
            (6, &[], 112.0, Some(108.0)),
            // Only a sliver of the fourth row: most of the third.
            (6, &[], 96.0, Some(78.0)),
            // A rule is never the end: rows at 0, 30, a rule at 60, then 70.
            (6, &[2], 75.0, Some(48.0)),
            (6, &[2], 95.0, Some(88.0)),
            // No whole row would be left above the half.
            (6, &[], 40.0, None),
        ];
        for (n, rules, room, want) in cases {
            let got = peek_height(&rows(*n, rules), *room);
            assert_eq!(got, *want, "{n} {rules:?} {room}");
        }
    }
}
