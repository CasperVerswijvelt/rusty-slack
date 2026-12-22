//! Empty states and centred messages (no messages, no results, an error line, the new-message
//! hint). Every one is built here so its text wraps inside the pane, with side padding, and stays
//! centred: a line never takes its natural width, which ran past a narrow pane.

use super::theme::*;
use rune::{Align, Color, El, TextStyle, col, text};

/// Space kept free at each side of the pane.
const SIDE_PAD: f32 = z(16.0);
/// The widest a line of copy grows before it wraps.
const LINE_MAX_W: f32 = z(420.0);

/// The pane's remaining height with its content centred, `key` on it. Chain `.gap(..)`, `.pt(..)`
/// or `.children(..)` on it as needed.
pub(super) fn block(key: &'static str) -> El {
    top(key).center()
}

/// The same, with the content centred across but starting at the top.
pub(super) fn top(key: &'static str) -> El {
    col()
        .key(key)
        .w_full()
        .min_w(0.0)
        .grow(1.0)
        .items_center()
        .px(SIDE_PAD)
}

/// One run of copy: wraps at the block's width, at most [`LINE_MAX_W`] wide.
pub(super) fn line(copy: impl Into<String>, font: TextStyle, color: Color) -> El {
    text(copy.into())
        .font(font)
        .color(color)
        .wrap()
        .align(Align::Center)
        .min_w(0.0)
        .max_w(LINE_MAX_W)
}

/// A centred line of body copy in the pane's tertiary colour.
pub(super) fn message(key: &'static str, copy: &str, t: &Theme) -> El {
    block(key).child(line(
        copy,
        TextStyle::new(BODY_FONT, 400.0),
        t.text_tertiary,
    ))
}
