//! What the lists that pick people, places or options share: the row, its mark and the chip of a
//! pick. Used by forward, add people and the menus of app controls.

use super::{
    State, avatar,
    clickable::{clickable, roomy},
    icons,
    theme::*,
};
use rune::{Color, El, IntoPressHandler, TextStyle, icon, row, text};
use slack_core::{JumpKind, MediaKey};

pub(super) const ROW_H: f32 = 40.0;
pub(super) const ROW_AVATAR: f32 = 28.0;
pub(super) const CHIP_H: f32 = 28.0;
pub(super) const CHIP_AVATAR: f32 = 20.0;
pub(super) const TEXT_SIZE: f32 = 15.0;

/// The chip's sizes as they are written.
pub(super) fn plain(v: f32) -> f32 {
    v
}

/// The frame of one row of a list.
pub(super) fn row_line(key: String) -> El {
    row()
        .key(key)
        .role("option")
        .w_full()
        .h(ROW_H)
        .px(MENU_ITEM_PAD_X)
        .gap(z(10.0))
        .radius(MENU_ITEM_RADIUS)
        .center_y()
}

/// Marks `el`, a row or cell of a list under a text field: `active` is the one Enter takes. A
/// screen reader is on it while the field keeps the real focus (`field_focused`).
pub(super) fn active_option(el: El, active: bool, field_focused: bool) -> El {
    let el = el.a11y_selected(active);
    if active && field_focused {
        el.a11y_focused()
    } else {
        el
    }
}

/// A row under the list's field: `current` is the highlighted one, `None` disables it.
pub(super) fn option<M>(
    line: El,
    current: bool,
    field_focused: bool,
    action: Option<impl IntoPressHandler<M>>,
    t: &Theme,
) -> El {
    let mut line = active_option(line, current, field_focused);
    if current {
        line = line.fill(t.hover_pane);
    }
    let hover = if current {
        Color::TRANSPARENT
    } else {
        t.hover_pane
    };
    // Not focusable: a press must not take the focus from the field.
    clickable(line, hover, action).focusable(false)
}

/// A destination's mark, as the quick switcher draws it: `#` for a public channel, a lock for a
/// private one, the picture (or tile text) for a person or a group.
pub(super) fn mark(
    s: &State,
    kind: JumpKind,
    avatar: Option<&MediaKey>,
    label: &str,
    // Names the mark's key: `{prefix}-hash-{id}`.
    (prefix, id): (&str, &str),
    size: f32,
    t: &Theme,
) -> El {
    let boxed = |key: &str, inner: El| {
        row()
            .key(format!("{prefix}-{key}-{id}"))
            .size(size, size)
            .center()
            .child(inner)
    };
    match kind {
        JumpKind::Channel => boxed(
            "hash",
            text("#")
                .font(TextStyle::new(size * 0.8, 400.0))
                .color(t.text_secondary),
        ),
        JumpKind::PrivateChannel => boxed(
            "lock",
            icon(&icons::LOCK, size * 0.8).color(t.text_secondary),
        ),
        JumpKind::Dm | JumpKind::GroupDm => avatar::tile(
            s,
            avatar,
            label.to_string(),
            size,
            4.0,
            SECONDARY_FONT,
            (t.badge_text, t.badge_bg),
        ),
    }
}

/// A pick: its mark when it has one, its name and a remove button. The field keeps the focus.
/// `scale` sizes the padding and the button, as the dialog around it does.
pub(super) fn chip<M>(
    key: String,
    remove_key: String,
    name: &str,
    lead: Option<El>,
    scale: fn(f32) -> f32,
    remove: impl IntoPressHandler<M>,
    t: &Theme,
) -> El {
    let pl = if lead.is_some() { 2.0 } else { 6.0 };
    row()
        .key(key)
        .h(CHIP_H)
        .max_w_full()
        .pl(scale(pl))
        .pr(scale(6.0))
        .gap(scale(6.0))
        .radius(4.0)
        .fill(t.tile_bg)
        .center_y()
        .children(lead)
        .child(
            text(name.to_string())
                .font(TextStyle::new(TEXT_SIZE, 600.0))
                .color(t.text_strong)
                .truncate()
                .min_w(0.0)
                .shrink(),
        )
        .child(
            roomy(
                row()
                    .key(remove_key)
                    .role("button")
                    .label(format!("Remove {name}"))
                    .help(format!("Remove {name}")),
                row()
                    .size(scale(16.0), scale(16.0))
                    .radius(scale(8.0))
                    .center()
                    .child(icon(&icons::CLOSE_11, scale(9.0)).color(t.text_secondary)),
                (scale(4.0), scale(4.0)),
                t.hover_pane,
                Some(remove),
            )
            // A press leaves the focus in the field; Tab still comes here.
            .keyboard_focus_only(),
        )
}
