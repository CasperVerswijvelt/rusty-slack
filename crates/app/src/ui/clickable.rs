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

/// What [`tall`] adds above and below.
const TALL_PAD: f32 = 4.0;

/// How far a press area reaches beyond what is drawn, on each side. It only grows into empty
/// space, never over a text or another control.
#[derive(Clone, Copy)]
pub struct Grow {
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
}

impl From<(f32, f32)> for Grow {
    /// The same at both sides, and the same above as below.
    fn from((x, y): (f32, f32)) -> Grow {
        Grow {
            left: x,
            right: x,
            top: y,
            bottom: y,
        }
    }
}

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

/// [`clickable`] with a press area that reaches `grow` px around what is drawn. `target` carries
/// the key, role and label; it takes no room of its own, so the layout stays that of `drawn`,
/// which shows the hover while the pointer or the focus is anywhere on the target.
pub fn roomy<M>(
    target: El,
    drawn: El,
    grow: impl Into<Grow>,
    hover: Color,
    action: Option<impl IntoPressHandler<M>>,
) -> El {
    let drawn = if action.is_some() {
        let fade = Motion::fade(Motion::SHORT, Duration::ZERO);
        drawn.group_fill(hover).group_motion(fade, fade)
    } else {
        drawn
    };
    press_area(target.hover_group(), drawn, grow, action)
}

/// [`roomy`] where only `drawn` itself lights under the pointer, not on focus, and `target` opens
/// no hover group: what is inside keeps following the row around it.
pub fn roomy_inner<M>(
    target: El,
    drawn: El,
    grow: impl Into<Grow>,
    radius: f32,
    hover: Color,
    action: Option<impl IntoPressHandler<M>>,
) -> El {
    let fade = Motion::fade(Motion::SHORT, Duration::ZERO);
    let drawn = drawn.radius(radius).hover(hover).hover_motion(fade, fade);
    press_area(target.radius(radius), drawn, grow, action)
}

fn press_area<M>(
    target: El,
    drawn: El,
    grow: impl Into<Grow>,
    action: Option<impl IntoPressHandler<M>>,
) -> El {
    clickable(grown(target, drawn, grow), Color::TRANSPARENT, action)
}

/// `target` around `drawn`, `grow` px larger, taking no room of its own.
pub fn grown(target: El, drawn: El, grow: impl Into<Grow>) -> El {
    let g: Grow = grow.into();
    target
        .pl(g.left)
        .pr(g.right)
        .pt(g.top)
        .pb(g.bottom)
        .ml(-g.left)
        .mr(-g.right)
        .mt(-g.top)
        .mb(-g.bottom)
        .child(drawn)
}

/// [`roomy_inner`] where `drawn` takes the target's width and shrinks with it.
pub fn roomy_line<M>(
    target: El,
    drawn: El,
    grow: impl Into<Grow>,
    radius: f32,
    hover: Color,
    action: Option<impl IntoPressHandler<M>>,
) -> El {
    let drawn = drawn.grow(1.0).shrink().min_w(0.0);
    roomy_inner(target, drawn, grow, radius, hover, action)
}

/// The [`roomy`] reach that makes a line of secondary text 24 pt high.
pub fn tall() -> Grow {
    (0.0, z(TALL_PAD)).into()
}

/// [`tall`] all downwards, for a line with a text or a control above it.
pub fn tall_below() -> Grow {
    Grow {
        left: 0.0,
        right: 0.0,
        top: 0.0,
        bottom: z(2.0 * TALL_PAD),
    }
}

/// [`tall`] all upwards, for a line with a text or a control below it.
pub fn tall_above() -> Grow {
    Grow {
        left: 0.0,
        right: 0.0,
        top: z(2.0 * TALL_PAD),
        bottom: 0.0,
    }
}

/// The fill and the hover of a row that can hold its hover fill (the arrows are on it, or its
/// menu is open). Lit, it takes no overlay: two layers would pass the one the colours are
/// fitted to.
pub fn lit(e: El, lit: bool, hover: Color) -> (El, Color) {
    if lit {
        (e.fill(hover), Color::TRANSPARENT)
    } else {
        (e, hover)
    }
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
