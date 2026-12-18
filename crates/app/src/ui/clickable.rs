//! The one wrapper every clickable element goes through: a hover background that fades in over
//! `Motion::SHORT` and the macOS pointing-hand cursor. Colours are theme tokens (`hover_*`).

use super::motion::Motion;
use rune::{Color, Cursor, El};
use std::time::Duration;

/// Pointer cursor and a hover overlay in `hover` (a translucent colour drawn over the element's own
/// fill, fading in and out over `Motion::SHORT`).
pub fn clickable(e: El, hover: Color) -> El {
    let fade = Motion::fade(Motion::SHORT, Duration::ZERO);
    pointer(e).hover(hover).hover_motion(fade, fade)
}

/// The pointing hand only, for a clickable that shows no hover background (the selected row).
pub fn pointer(e: El) -> El {
    e.cursor(Cursor::Pointer)
}
