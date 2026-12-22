//! A name in a row. It stays on one line and ends in an ellipsis when the row is short; whatever
//! sits beside it (a time, a count, a button, an icon) keeps its size and its place.

use rune::{Color, El, TextStyle, text};

/// A single-line name: it shrinks first and truncates with an ellipsis.
pub(super) fn name(label: impl Into<String>, font: TextStyle, color: Color) -> El {
    text(label.into()).font(font).color(color).truncate()
}

/// A box around names (a row of a name and its status): it may shrink below its content, so the
/// names inside truncate instead of pushing their siblings out.
pub(super) fn fit(e: El) -> El {
    e.shrink().min_w(0.0)
}
