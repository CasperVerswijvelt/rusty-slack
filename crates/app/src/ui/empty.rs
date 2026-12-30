//! Empty states and centred messages (no messages, no results, the new-message hint), and a
//! load that failed. Every one is built here so its text wraps inside the pane, with side padding, and stays
//! centred: a line never takes its natural width, which ran past a narrow pane.

use super::{clickable::roomy_inner, clickable::tall, theme::*};
use rune::{Align, Color, El, IntoPressHandler, TextStyle, col, row, text};

/// Space kept free at each side of the pane.
const SIDE_PAD: f32 = z(16.0);
/// The widest a line of copy grows before it wraps.
const LINE_MAX_W: f32 = z(420.0);

/// The pane's remaining height with its content centred, `key` on it. Chain `.gap(..)`, `.pt(..)`
/// or `.children(..)` on it as needed.
pub(super) fn block(key: &str) -> El {
    top(key).center()
}

/// The same, with the content centred across but starting at the top.
pub(super) fn top(key: &str) -> El {
    col()
        .key(key.to_string())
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

/// A load that failed: what went wrong and "Try again". On a `page` they are centred, one under
/// the other. Else they share a line inside a list or a popover, which wraps. `again` is `None`
/// while the load is asked.
pub(super) fn failed<M>(
    key: &str,
    retry_key: &str,
    msg: &str,
    page: bool,
    again: Option<impl IntoPressHandler<M>>,
    t: &Theme,
) -> El {
    let (e, font) = if page {
        (block(key), BODY_FONT)
    } else {
        let line = row().key(key.to_string()).w_full().min_w(0.0).flex_wrap();
        (line.center_y(), SECONDARY_FONT)
    };
    let words = line(msg, TextStyle::new(font, 400.0), t.text_tertiary).role("alert");
    e.gap(SEARCH_HEADER_GAP)
        .child(words)
        .child(retry_button(retry_key, t, again))
}

/// "Try again": `again` asks once more.
pub(super) fn retry_button<M>(key: &str, t: &Theme, again: Option<impl IntoPressHandler<M>>) -> El {
    let outline = row()
        .px(SEARCH_RETRY_PAD_X)
        .py(SEARCH_RETRY_PAD_Y)
        .border(SEARCH_RETRY_BORDER, t.border_strong)
        .child(
            text("Try again")
                .font(TextStyle::new(SECONDARY_FONT, 600.0))
                .color(t.text_strong)
                .a11y_hidden(),
        );
    let enabled = again.is_some();
    // Named here and its text not read: a line holding the button would take it for its own.
    let button = roomy_inner(
        row().key(key.to_string()).role("button").label("Try again"),
        outline,
        tall(),
        SEARCH_RETRY_RADIUS,
        t.hover_pane,
        again,
    );
    if enabled {
        button.press_on_return()
    } else {
        button
    }
}
