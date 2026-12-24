use slack_core::arrange::{Newcomer, Side, merged, moved, remembered, stepped};

const BOTH: [Newcomer; 2] = [Newcomer::AfterNeighbour, Newcomer::Last];

#[test]
fn empty_local_gives_base() {
    for new in BOTH {
        assert_eq!(remembered(&[1, 2, 3], &[], new), [1, 2, 3]);
        assert_eq!(merged(&[1, 2, 3], &[], new), [1, 2, 3]);
    }
}

#[test]
fn local_order_is_kept_without_duplicates() {
    for new in BOTH {
        assert_eq!(remembered(&[1, 2, 3], &[3, 1, 3, 2, 1], new), [3, 1, 2]);
    }
}

#[test]
fn newcomer_follows_its_neighbour_or_goes_last() {
    use Newcomer::{AfterNeighbour, Last};
    // In the middle: after 1, wherever 1 now is.
    assert_eq!(remembered(&[1, 2, 3], &[3, 1], AfterNeighbour), [3, 1, 2]);
    assert_eq!(remembered(&[1, 2, 3], &[1, 3], AfterNeighbour), [1, 2, 3]);
    assert_eq!(remembered(&[1, 2, 3], &[1, 3], Last), [1, 3, 2]);
    // First in base: no neighbour before it.
    assert_eq!(remembered(&[1, 2, 3], &[3, 2], AfterNeighbour), [1, 3, 2]);
    assert_eq!(remembered(&[1, 2, 3], &[3, 2], Last), [3, 2, 1]);
    // Last in base.
    assert_eq!(remembered(&[1, 2, 3], &[2, 1], AfterNeighbour), [2, 3, 1]);
    assert_eq!(remembered(&[1, 2, 3], &[2, 1], Last), [2, 1, 3]);
}

#[test]
fn newcomers_in_a_row_keep_base_order() {
    use Newcomer::{AfterNeighbour, Last};
    let base = [1, 2, 3, 4, 5];
    assert_eq!(remembered(&base, &[5, 1], AfterNeighbour), [5, 1, 2, 3, 4]);
    assert_eq!(remembered(&base, &[5, 1], Last), [5, 1, 2, 3, 4]);
    assert_eq!(remembered(&base, &[5, 3], AfterNeighbour), [1, 2, 5, 3, 4]);
    assert_eq!(remembered(&base, &[5, 3], Last), [5, 3, 1, 2, 4]);
}

#[test]
fn a_vanished_item_is_remembered_but_not_merged() {
    for new in BOTH {
        assert_eq!(remembered(&[1, 2], &[2, 9, 1], new), [2, 9, 1]);
        assert_eq!(merged(&[1, 2], &[2, 9, 1], new), [2, 1]);
        // It comes back to the place it had.
        assert_eq!(merged(&[1, 2, 9], &[2, 9, 1], new), [2, 9, 1]);
    }
}

#[test]
fn moved_puts_an_item_on_either_side_of_the_anchor() {
    let order = ["a", "b", "c", "d"];
    assert_eq!(
        moved(&order, &"d", &"b", Side::Before),
        ["a", "d", "b", "c"]
    );
    assert_eq!(moved(&order, &"d", &"b", Side::After), ["a", "b", "d", "c"]);
    assert_eq!(
        moved(&order, &"a", &"c", Side::Before),
        ["b", "a", "c", "d"]
    );
    assert_eq!(moved(&order, &"a", &"d", Side::After), ["b", "c", "d", "a"]);
}

#[test]
fn a_move_that_cannot_happen_changes_nothing() {
    let order = [1, 2, 3];
    for side in [Side::Before, Side::After] {
        assert_eq!(moved(&order, &9, &2, side), order);
        assert_eq!(moved(&order, &2, &9, side), order);
        assert_eq!(moved(&order, &2, &2, side), order);
    }
    assert_eq!(moved(&order, &1, &2, Side::Before), order);
    assert_eq!(moved(&order, &3, &2, Side::After), order);
}

#[test]
fn stepped_names_the_neighbour_and_stops_at_the_ends() {
    let shown = [1, 2, 3];
    assert_eq!(stepped(&shown, &2, true), Some((1, Side::Before)));
    assert_eq!(stepped(&shown, &2, false), Some((3, Side::After)));
    assert_eq!(stepped(&shown, &1, true), None);
    assert_eq!(stepped(&shown, &3, false), None);
    assert_eq!(stepped(&shown, &9, true), None);
    assert_eq!(stepped(&shown, &9, false), None);
}

#[test]
fn a_step_skips_what_is_not_shown() {
    let order = [1, 2, 3, 4];
    let (anchor, side) = stepped(&[1, 3, 4], &3, true).unwrap();
    assert_eq!(moved(&order, &3, &anchor, side), [3, 1, 2, 4]);
}
