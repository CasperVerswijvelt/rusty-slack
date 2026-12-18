//! The one wrapper every clickable element goes through. With an action: a hover background that
//! fades in over `Motion::SHORT`, the macOS pointing-hand cursor, focus and the press handler.
//! Without one (`None`, or [`DISABLED`]): the control is dimmed, with no hover, the arrow cursor and
//! no press handling. The element stays in the tree, so enabling and disabling fades over
//! `Motion::SHORT`. Colours and the dimming are theme tokens.

use super::{State, motion::Motion, theme::DISABLED_OPACITY};
use rune::{Color, Cursor, El, Tx};
use std::time::Duration;

/// The action of a control that does not work yet: it renders disabled.
pub const DISABLED: Option<fn(&mut State)> = None;

/// Makes `e` clickable: `action` runs on press, `hover` is a translucent colour drawn over the
/// element's own fill. `None` renders the disabled state instead. A control that is already the
/// current choice passes `Color::TRANSPARENT` as `hover`.
pub fn clickable(e: El, hover: Color, action: Option<impl Fn(&mut State) + 'static>) -> El {
    let fade = Motion::fade(Motion::SHORT, Duration::ZERO);
    let e = e.opacity_motion(fade);
    match action {
        Some(action) => e
            .opacity(1.0)
            .cursor(Cursor::Pointer)
            .hover(hover)
            .hover_motion(fade, fade)
            .focusable(true)
            .on_press(action),
        None => e.opacity(DISABLED_OPACITY).disabled(true),
    }
}

/// [`clickable`] for an action that also needs the transaction (focus, scroll).
pub fn clickable_tx(
    e: El,
    hover: Color,
    action: Option<impl Fn(&mut State, &mut Tx) + 'static>,
) -> El {
    let fade = Motion::fade(Motion::SHORT, Duration::ZERO);
    let e = e.opacity_motion(fade);
    match action {
        Some(action) => e
            .opacity(1.0)
            .cursor(Cursor::Pointer)
            .hover(hover)
            .hover_motion(fade, fade)
            .focusable(true)
            .on_press(action),
        None => e.opacity(DISABLED_OPACITY).disabled(true),
    }
}
