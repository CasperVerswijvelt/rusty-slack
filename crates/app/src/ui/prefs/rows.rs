//! The rows the sections share: a radio choice, an on and off switch and a text field.

use super::{FIELD_H, FONT, notifications::note};
use crate::ui::{State, checkbox::checkbox, clickable::clickable, switch, theme::*};
use rune::{Color, El, IntoPressHandler, Key, KeyEvent, Mods, TextStyle, Tx, col, el, row, text};

const ROW_H: f32 = 32.0;
const RADIO: f32 = 18.0;
const CHECK: f32 = 18.0;
const SWITCH_W: f32 = 36.0;
const SWITCH_H: f32 = 20.0;

/// One choice of a set: a ring with a dot when checked, and the label. A press runs `action`.
pub(super) fn radio_row<M>(
    key: &'static str,
    label: &'static str,
    checked: bool,
    action: impl IntoPressHandler<M>,
    t: &Theme,
) -> El {
    let ring = if checked {
        t.accent_blue
    } else {
        t.checkbox_border
    };
    let dot = el()
        .size(RADIO / 2.0, RADIO / 2.0)
        .radius(RADIO / 4.0)
        .fill(if checked {
            t.accent_blue
        } else {
            Color::TRANSPARENT
        });
    let mark = row()
        .size(RADIO, RADIO)
        .radius(RADIO / 2.0)
        .border(1.5, ring)
        .center()
        .child(dot);
    choice(key, "radio", label, checked, mark, Some(action), t).press_on_return()
}

/// One box of a list: ticked or not, and the label. A press runs `action`, `None` draws it
/// disabled.
pub(super) fn check_row<M>(
    key: &str,
    label: &str,
    checked: bool,
    action: Option<impl IntoPressHandler<M>>,
    t: &Theme,
) -> El {
    let mark = checkbox(checked, CHECK, t);
    choice(key, "checkbox", label, checked, mark, action, t).press_on_return()
}

/// The radio rows of the setting `name`, for a screen reader one group.
pub(super) fn radio_group(name: &str, radios: impl IntoIterator<Item = El>) -> El {
    col()
        .w_full()
        .gap(8.0)
        .role("radiogroup")
        .label(name.to_string())
        .children(radios)
}

/// A labelled on and off switch; a press runs `action`, `None` draws it disabled. `words` go
/// under it.
pub(super) fn switch_row<M>(
    key: &'static str,
    label: &'static str,
    on: bool,
    action: Option<impl IntoPressHandler<M>>,
    words: Option<&str>,
    t: &Theme,
) -> El {
    let fill = if on { t.accent_blue } else { t.checkbox_border };
    let track = switch::track(key, on, (SWITCH_W, SWITCH_H), fill);
    let row = choice(key, "switch", label, on, track, action, t).press_on_return();
    let under = words.map(|w| note(w, t).key(format!("{key}-note")).px(8.0).min_w(0.0));
    col().w_full().gap(4.0).child(row).children(under)
}

/// A full-width row: the `mark` of its state, then the label.
fn choice<M>(
    key: &str,
    role: &'static str,
    label: &str,
    checked: bool,
    mark: El,
    action: Option<impl IntoPressHandler<M>>,
    t: &Theme,
) -> El {
    clickable(
        row()
            .key(key.to_string())
            .role(role)
            .label(label.to_string())
            .checked(checked)
            .w_full()
            .min_h(ROW_H)
            .px(8.0)
            .gap(12.0)
            .center_y()
            .radius(6.0)
            .child(mark)
            .child(
                text(label.to_string())
                    .font(TextStyle::new(FONT, 400.0))
                    .color(t.text_strong)
                    .wrap()
                    .min_w(0.0)
                    .grow(1.0),
            ),
        t.hover_pane,
        action,
    )
}

/// The box around a text field of a section.
pub(super) fn input_box(error: bool, t: &Theme) -> El {
    row()
        .h(FIELD_H)
        .px(10.0)
        .radius(6.0)
        .fill(t.pane_bg)
        .border(
            if error { 2.0 } else { 1.0 },
            if error { t.danger } else { t.border_strong },
        )
        .center_y()
        .focus_visible_within_ring(z(0.8), 0.0, t.focus_ring)
}

/// A field's key preview: Escape closes Preferences.
pub(super) fn escape_closes_prefs(s: &mut State, ev: &KeyEvent, _: &mut Tx) -> bool {
    if ev.mods == Mods::NONE && ev.key == Key::Escape {
        s.close_prefs();
        return true;
    }
    false
}
