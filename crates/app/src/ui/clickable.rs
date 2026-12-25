//! The one wrapper every clickable element goes through. With an action: a hover background that
//! fades in over `Motion::SHORT`, the macOS pointing-hand cursor, focus and the press handler.
//! Without one (`None`, or [`DISABLED`]): the control is dimmed, with no hover, the arrow cursor and
//! no press handling. The element stays in the tree, so enabling and disabling fades over
//! `Motion::SHORT`. Colours and the dimming are theme tokens.

use super::{
    State,
    motion::Motion,
    theme::{DISABLED_OPACITY, LATER_ACTION, LATER_ACTION_GLYPH, TOOLBAR_BUTTON_RADIUS, Theme, z},
};
use rune::{Color, Cursor, El, Icon, IntoPressHandler, icon, row};
use std::time::Duration;

/// The action of a control that does not work yet: it renders disabled.
pub const DISABLED: Option<fn(&mut State)> = None;

/// What a [`tall_clickable`] adds above and below: a line of secondary text becomes 24 pt.
const TALL_PAD: f32 = 4.0;

/// Makes `e` clickable: `action` runs on press, `hover` is a translucent colour drawn over the
/// element's own fill. The action takes `&mut State`, or `&mut State` and the transaction (focus,
/// scroll). `None` renders the disabled state instead. A control that is already the current
/// choice passes `Color::TRANSPARENT` as `hover`.
pub fn clickable<M>(e: El, hover: Color, action: Option<impl IntoPressHandler<M>>) -> El {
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

/// [`clickable`] for a one line control lower than 24 pt: `outer` (the key and role) takes the
/// press over a taller area, `inner` is drawn and hovered as before, and nothing moves.
pub fn tall_clickable<M>(
    outer: El,
    inner: El,
    hover: Color,
    radius: f32,
    action: Option<impl IntoPressHandler<M>>,
) -> El {
    let inner = inner.grow(1.0).shrink().min_w(0.0);
    tall_button(outer, inner, hover, radius, action)
}

/// [`tall_clickable`] for a button that keeps its own width: in a centred column an `inner` that
/// may shrink is squeezed to its padding.
pub fn tall_button<M>(
    outer: El,
    inner: El,
    hover: Color,
    radius: f32,
    action: Option<impl IntoPressHandler<M>>,
) -> El {
    let fade = Motion::fade(Motion::SHORT, Duration::ZERO);
    let pad = z(TALL_PAD);
    let inner = inner.radius(radius).hover(hover).hover_motion(fade, fade);
    let outer = outer.py(pad).my(-pad).radius(radius).child(inner);
    clickable(outer, Color::TRANSPARENT, action)
}

/// [`clickable`] with a press area that reaches `grow` px around what is drawn. `target` carries
/// the key, role and label; it takes no room of its own, so the layout stays that of `drawn`,
/// which shows the hover.
pub fn roomy<M>(
    target: El,
    drawn: El,
    grow: f32,
    hover: Color,
    action: Option<impl IntoPressHandler<M>>,
) -> El {
    let drawn = if action.is_some() {
        let fade = Motion::fade(Motion::SHORT, Duration::ZERO);
        drawn.group_fill(hover).group_motion(fade, fade)
    } else {
        drawn
    };
    let target = target
        .px(grow)
        .py(grow)
        .mx(-grow)
        .my(-grow)
        .hover_group()
        .child(drawn);
    clickable(target, Color::TRANSPARENT, action)
}

/// A control that waits for its app: it keeps its place in the Tab order and the focus, is read
/// as unavailable and takes no press. The caller dims it.
pub fn waiting(e: El) -> El {
    e.opacity_motion(Motion::fade(Motion::SHORT, Duration::ZERO))
        .focusable(true)
        .aria_disabled(true)
}

/// A row's hover action: a small glyph button (Later, Scheduled). `None` renders it disabled.
pub fn hover_action<M>(
    key: String,
    label: &'static str,
    glyph: &'static Icon,
    t: &Theme,
    press: Option<impl IntoPressHandler<M>>,
) -> El {
    clickable(
        row()
            .key(key)
            .role("button")
            .label(label)
            .help(label)
            .size(LATER_ACTION, LATER_ACTION)
            .radius(TOOLBAR_BUTTON_RADIUS)
            .center()
            .child(icon(glyph, LATER_ACTION_GLYPH).color(t.toolbar_glyph)),
        t.hover_pane,
        press,
    )
}
