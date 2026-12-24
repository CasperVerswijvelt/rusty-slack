//! The colour picker of the custom theme: a popover drawn over Preferences, under where its
//! well was at the opening.

use super::custom_theme::keys;
use crate::ui::{State, bounds, day_jump, menu, switcher::appear_now, theme::*};
use rune::{El, col};
use rune_kit::{ColorPicker, FloatingPlacement, Hsv, Placement};
use slack_core::CUSTOM_SWATCHES;

/// Holds the twelve swatches in one row.
const PICKER_W: f32 = 306.0;
const PICKER_H: f32 = 170.0;

/// The popover, while open.
pub(in crate::ui) fn view(s: &State, t: &Theme, dark: bool) -> Option<El> {
    let p = s.prefs.as_ref()?.custom.picker.as_ref()?;
    let picker = ColorPicker::new(p.hsv)
        .size(PICKER_W, PICKER_H)
        .swatches(CUSTOM_SWATCHES.map(|c| Hsv::from_srgb8([c.0, c.1, c.2])))
        .on_change(|s: &mut State, hsv, _| s.theme_color_moved(hsv))
        .on_commit(|s: &mut State, hsv, _| s.theme_color_committed(hsv))
        .on_cancel(|s: &mut State, hsv, _| s.theme_drag_cancelled(hsv))
        .build(&day_jump::kit(t, dark));
    // The padding is inside the scroll area: the thumbs reach past the square.
    let body = col()
        .key("theme-picker-body")
        .px(APP_PICKER_PAD)
        .py(APP_PICKER_PAD)
        .child(picker);
    let surface = menu::surface("theme-picker", t)
        .role("dialog")
        .label(format!("{} colour", p.slot.name()))
        .child(bounds::scrolling(body));
    let surface = bounds::surface(surface).modal(true, |s: &mut State| s.close_theme_picker());
    let placed = FloatingPlacement::new(Placement::BottomStart)
        .gap(MENU_GAP)
        .scope(keys(p.slot)[0])
        .apply_rect(surface, p.anchor);
    Some(appear_now(placed))
}
