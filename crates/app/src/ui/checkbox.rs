//! The drawn checkbox and radio button. The row around one carries the role and the press.

use super::{icons, motion::Motion, theme::*};
use rune::{El, el, icon, row};
use std::time::Duration;

/// A square box, ticked or not. The ticked look fades in over the empty one.
pub(super) fn checkbox(on: bool, size: f32, t: &Theme) -> El {
    boxed(
        on,
        size,
        CHECKBOX_RADIUS,
        icon(&icons::CHECK, size * 0.8).color(t.send_text),
        t,
    )
}

/// The round one of a group that takes one choice.
pub(super) fn radio(on: bool, size: f32, t: &Theme) -> El {
    let dot = el()
        .size(size * 0.4, size * 0.4)
        .radius(size * 0.2)
        .fill(t.send_text);
    boxed(on, size, size / 2.0, dot, t)
}

fn boxed(on: bool, size: f32, radius: f32, mark: El, t: &Theme) -> El {
    let fade = Motion::fade(Motion::SHORT, Duration::ZERO);
    el().size(size, size)
        .radius(radius)
        .fill(t.checkbox_fill)
        .border(1.0, t.checkbox_border)
        .child(
            row()
                .pin(Some(-1.0), Some(-1.0), Some(-1.0), Some(-1.0))
                .radius(radius)
                .fill(t.accent_blue)
                .center()
                .opacity(if on { 1.0 } else { 0.0 })
                .opacity_motion(fade)
                .child(mark),
        )
}
