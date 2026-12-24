//! A local order over a list that someone else owns: sections, rail tabs, workspaces.

/// Which side of the anchor a moved item lands on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Before,
    After,
}

/// Where an item goes that the local order does not know yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Newcomer {
    /// After the item that precedes it in the base list, or first.
    AfterNeighbour,
    Last,
}

/// The local order with every new base item added. Items that left the base keep their place.
pub fn remembered<T: Clone + PartialEq>(base: &[T], local: &[T], new: Newcomer) -> Vec<T> {
    let mut out: Vec<T> = Vec::with_capacity(base.len().max(local.len()));
    for item in local {
        if !out.contains(item) {
            out.push(item.clone());
        }
    }
    // In base order, so the item before is already placed, newcomers in a row included.
    let mut previous: Option<&T> = None;
    for item in base {
        if !out.contains(item) {
            let at = match new {
                Newcomer::Last => out.len(),
                Newcomer::AfterNeighbour => previous
                    .and_then(|p| out.iter().position(|o| o == p))
                    .map_or(0, |i| i + 1),
            };
            out.insert(at, item.clone());
        }
        previous = Some(item);
    }
    out
}

/// [`remembered`], limited to what the base has now.
pub fn merged<T: Clone + PartialEq>(base: &[T], local: &[T], new: Newcomer) -> Vec<T> {
    let mut out = remembered(base, local, new);
    out.retain(|item| base.contains(item));
    out
}

/// `item` next to `anchor`. Unchanged when either is absent or they are the same.
pub fn moved<T: Clone + PartialEq>(order: &[T], item: &T, anchor: &T, side: Side) -> Vec<T> {
    let mut out = order.to_vec();
    if item == anchor || !order.contains(item) || !order.contains(anchor) {
        return out;
    }
    out.retain(|o| o != item);
    if let Some(at) = out.iter().position(|o| o == anchor) {
        let at = match side {
            Side::Before => at,
            Side::After => at + 1,
        };
        out.insert(at, item.clone());
    }
    out
}

/// The anchor for a one step move among the shown items, `None` at the end.
pub fn stepped<T: Clone + PartialEq>(shown: &[T], item: &T, up: bool) -> Option<(T, Side)> {
    let at = shown.iter().position(|o| o == item)?;
    let (next, side) = if up {
        (at.checked_sub(1)?, Side::Before)
    } else {
        (at + 1, Side::After)
    };
    Some((shown.get(next)?.clone(), side))
}
