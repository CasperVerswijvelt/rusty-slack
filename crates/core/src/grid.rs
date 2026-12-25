//! Arrow keys in a grid of rows that differ in length (the emoji picker's). A row of length 0 is
//! a heading: it is passed over.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GridKey {
    Up,
    Down,
    Left,
    Right,
}

/// A cell: its row and the column asked for. A shorter row shows its last cell and keeps the
/// column for the rows after it ([`GridAt::in_row`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GridAt {
    pub row: usize,
    pub col: usize,
}

impl GridAt {
    /// The column of the cell in a row `len` long.
    pub fn in_row(self, len: usize) -> usize {
        self.col.min(len.saturating_sub(1))
    }
}

/// The first cell at or after row `from`, else the last row with cells.
pub fn grid_first(rows: usize, len: impl Fn(usize) -> usize, from: usize) -> Option<GridAt> {
    let has = |i: &usize| len(*i) > 0;
    let row = (from..rows)
        .find(has)
        .or_else(|| (0..rows).rev().find(has))?;
    Some(GridAt { row, col: 0 })
}

/// Where `key` goes from `at`: Up and Down keep the column, Left and Right walk the cells in
/// reading order. At an edge it stays. From a row that is gone it goes to the first cell there is
/// ([`grid_first`]), `None` in a grid without cells.
pub fn grid_step(
    rows: usize,
    len: impl Fn(usize) -> usize,
    at: GridAt,
    key: GridKey,
) -> Option<GridAt> {
    if at.row >= rows || len(at.row) == 0 {
        return grid_first(rows, len, at.row);
    }
    let above = || (0..at.row.min(rows)).rev().find(|i| len(*i) > 0);
    let below = || (at.row + 1..rows).find(|i| len(*i) > 0);
    let col = at.in_row(len(at.row));
    let to = |row, col| GridAt { row, col };
    let next = match key {
        GridKey::Up => above().map(|row| to(row, at.col)),
        GridKey::Down => below().map(|row| to(row, at.col)),
        GridKey::Left if col > 0 => Some(to(at.row, col - 1)),
        GridKey::Left => above().map(|row| to(row, len(row) - 1)),
        GridKey::Right if col + 1 < len(at.row) => Some(to(at.row, col + 1)),
        GridKey::Right => below().map(|row| to(row, 0)),
    };
    Some(next.unwrap_or(at))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A heading, a full row, a short one, a heading, a full row.
    const LENS: [usize; 5] = [0, 4, 2, 0, 4];

    fn go(row: usize, col: usize, key: GridKey) -> (usize, usize) {
        let at = grid_step(LENS.len(), |i| LENS[i], GridAt { row, col }, key).unwrap();
        (at.row, at.in_row(LENS[at.row]))
    }

    #[test]
    fn up_and_down_pass_headings_and_keep_the_column() {
        let at = GridAt { row: 1, col: 3 };
        let short = grid_step(LENS.len(), |i| LENS[i], at, GridKey::Down).unwrap();
        assert_eq!((short.row, short.in_row(2)), (2, 1));
        let full = grid_step(LENS.len(), |i| LENS[i], short, GridKey::Down).unwrap();
        assert_eq!((full.row, full.in_row(4)), (4, 3));
        assert_eq!(go(4, 0, GridKey::Up), (2, 0));
        assert_eq!(go(1, 2, GridKey::Up), (1, 2), "the top");
        assert_eq!(go(4, 2, GridKey::Down), (4, 2), "the bottom");
    }

    #[test]
    fn left_and_right_walk_the_cells() {
        assert_eq!(go(1, 0, GridKey::Right), (1, 1));
        assert_eq!(go(1, 3, GridKey::Right), (2, 0));
        assert_eq!(go(2, 1, GridKey::Right), (4, 0));
        assert_eq!(go(4, 0, GridKey::Left), (2, 1));
        // From a column a short row does not have.
        assert_eq!(go(2, 3, GridKey::Left), (2, 0));
        assert_eq!(go(1, 0, GridKey::Left), (1, 0));
        assert_eq!(go(4, 3, GridKey::Right), (4, 3));
    }

    #[test]
    fn a_grid_that_shrank_under_the_cell() {
        let at = GridAt { row: 4, col: 1 };
        for key in [GridKey::Up, GridKey::Down, GridKey::Left, GridKey::Right] {
            let left = grid_step(2, |i| [0, 3][i], at, key);
            assert_eq!(left, Some(GridAt { row: 1, col: 0 }));
            assert_eq!(grid_step(0, |_| 0, at, key), None);
        }
    }

    #[test]
    fn the_first_cell_is_at_or_after_the_row_asked_for() {
        let first = |from| grid_first(LENS.len(), |i| LENS[i], from).map(|a| (a.row, a.col));
        assert_eq!(first(0), Some((1, 0)));
        assert_eq!(first(3), Some((4, 0)));
        assert_eq!(first(9), Some((4, 0)));
        assert_eq!(grid_first(1, |_| 0, 0), None);
    }
}
