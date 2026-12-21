//! What every popover shares so it stays inside the window. `FloatingPlacement` (Rune's
//! `anchored_fit`) caps the surface at the room left in the window, 8 px inside it; the surface
//! and its list only have to be allowed to shrink for the list to scroll instead of running off.

use rune::{El, ScrollSpec};

/// The popover's scrolling list: it takes the room the surface leaves (never more than its
/// content) and scrolls past it.
pub(super) fn scrolling(list: El) -> El {
    list.scroll(ScrollSpec::default()).shrink().min_h(0.0)
}

/// The popover's surface: lets Rune's fit shrink it, and the list in it.
pub(super) fn surface(surface: El) -> El {
    surface.shrink().min_h(0.0)
}
