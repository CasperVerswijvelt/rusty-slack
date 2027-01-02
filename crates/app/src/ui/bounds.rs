//! What every popover shares so it stays inside the window. `FloatingPlacement` (Rune's
//! `anchored_fit`) caps the surface at the room left in the window, 8 px inside it; the surface
//! and its list only have to be allowed to shrink for the list to scroll instead of running off.

use super::theme::{TITLE_BAR_H, Theme};
use rune::{El, ScrollSpec, el};
use rune_kit::{FloatingPlacement, Placement};

/// The window below the title bar. Mounted only where Rune draws the window buttons over the
/// view; without it popups keep to the window.
pub(super) const BELOW_BAR: &str = "below-bar";

/// How every popover is placed: never under the window buttons. A menu of the title bar itself
/// uses `FloatingPlacement` alone.
pub(super) fn placed(placement: Placement) -> FloatingPlacement {
    FloatingPlacement::new(placement).boundary(BELOW_BAR)
}

/// The element [`placed`] keeps popups in, for a window with its buttons on the view.
pub(super) fn area(t: &Theme) -> Option<El> {
    (top(t) > 0.0).then(|| {
        el().key(BELOW_BAR)
            .a11y_hidden()
            .pin(Some(0.0), Some(top(t)), Some(0.0), Some(0.0))
    })
}

/// How much of the window's top popups keep out of.
pub(super) fn top(t: &Theme) -> f32 {
    if t.dialog_top >= TITLE_BAR_H {
        TITLE_BAR_H
    } else {
        0.0
    }
}

/// The popover's scrolling list: it takes the room the surface leaves (never more than its
/// content) and scrolls past it.
pub(super) fn scrolling(list: El) -> El {
    list.scroll(ScrollSpec::default()).shrink().min_h(0.0)
}

/// The popover's surface: lets Rune's fit shrink it, and the list in it.
pub(super) fn surface(surface: El) -> El {
    surface.shrink().min_h(0.0)
}
