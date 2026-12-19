//! Moving between signed-in workspaces on the rail.

/// A rail key: Cmd+1..9 (`Number`, 1-based), Ctrl+Tab (`Next`), Ctrl+Shift+Tab (`Prev`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RailKey {
    Number(u8),
    Next,
    Prev,
}

/// The workspace index `key` selects from `current` among `count`. `None` when it selects
/// nothing: no workspace, a number past the last, or Next and Prev with a single workspace.
pub fn rail_target(current: usize, count: usize, key: RailKey) -> Option<usize> {
    let last = count.checked_sub(1)?;
    let current = current.min(last);
    match key {
        RailKey::Number(n) => (1..=count)
            .contains(&usize::from(n))
            .then(|| usize::from(n) - 1),
        _ if count == 1 => None,
        RailKey::Next => Some((current + 1) % count),
        RailKey::Prev => Some((current + last) % count),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rail_target_numbers_and_wrap() {
        use RailKey::*;
        assert_eq!(rail_target(0, 3, Number(1)), Some(0));
        assert_eq!(rail_target(0, 3, Number(3)), Some(2));
        assert_eq!(rail_target(0, 3, Number(4)), None);
        assert_eq!(rail_target(0, 3, Number(0)), None);
        assert_eq!(rail_target(0, 0, Number(1)), None);
        assert_eq!(rail_target(0, 0, Next), None);
        assert_eq!(rail_target(0, 3, Next), Some(1));
        assert_eq!(rail_target(2, 3, Next), Some(0));
        assert_eq!(rail_target(0, 3, Prev), Some(2));
        assert_eq!(rail_target(2, 3, Prev), Some(1));
        assert_eq!(rail_target(0, 1, Next), None);
        assert_eq!(rail_target(0, 1, Prev), None);
        assert_eq!(rail_target(0, 1, Number(1)), Some(0));
        // A stale current past the end still lands inside.
        assert_eq!(rail_target(5, 3, Next), Some(0));
    }
}
