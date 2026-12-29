//! One tab of a tab bar: its label over an underline that marks the open one.

use super::{clickable::clickable, motion::Motion, theme::*};
use rune::{El, IntoPressHandler, col, el};
use std::time::Duration;

/// The tab `name`, `h` tall, drawn as `label`; `on` is the open one, a press runs `act`.
pub(super) fn tab<M>(
    key: String,
    name: impl Into<String>,
    on: bool,
    h: f32,
    label: El,
    act: impl IntoPressHandler<M>,
    t: &Theme,
) -> El {
    tab_opt(key, name, on, h, label, Some(act), t)
}

/// [`tab`] that may be off: `None` disables it.
pub(super) fn tab_opt<M>(
    key: String,
    name: impl Into<String>,
    on: bool,
    h: f32,
    label: El,
    act: Option<impl IntoPressHandler<M>>,
    t: &Theme,
) -> El {
    // The underline stays in the tree and fades in and out.
    let underline = el()
        .h(SEARCH_TAB_UNDERLINE)
        .w_full()
        .fill(t.tab_underline)
        .opacity(if on { 1.0 } else { 0.0 })
        .opacity_motion(Motion::fade(Motion::SHORT, Duration::ZERO));
    let tab = col()
        .key(key)
        .role("tab")
        .label(name)
        .a11y_selected(on)
        .h(h)
        .child(label)
        .child(underline);
    clickable(tab, t.hover_pane, act)
}
