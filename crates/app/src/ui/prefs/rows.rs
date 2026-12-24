//! The rows the sections share: a radio choice, an on and off switch and a text field.

use super::{FIELD_H, FONT};
use crate::ui::{State, clickable::clickable, theme::*};
use rune::{
    Color, El, IntoPressHandler, Key, KeyEvent, Mods, TextStyle, Tx, el, row, spacer, text,
};

const ROW_H: f32 = 32.0;
const RADIO: f32 = 18.0;
const SWITCH_W: f32 = 36.0;
const SWITCH_H: f32 = 20.0;

/// One choice of a set: a ring with a dot when checked, and the label. A press runs `action`.
pub(super) fn radio_row(
    key: &'static str,
    label: &'static str,
    checked: bool,
    action: impl Fn(&mut State) + 'static,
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
    choice(key, "radio", label, checked, mark, action, t)
}

/// A labelled on and off switch; a press runs `action`.
pub(super) fn switch_row<M>(
    key: &'static str,
    label: &'static str,
    on: bool,
    action: impl IntoPressHandler<M>,
    t: &Theme,
) -> El {
    let knob = el()
        .size(SWITCH_H - 4.0, SWITCH_H - 4.0)
        .radius(SWITCH_H / 2.0 - 2.0)
        .fill(Color::WHITE);
    let track = row()
        .w(SWITCH_W)
        .h(SWITCH_H)
        .px(2.0)
        .radius(SWITCH_H / 2.0)
        .center_y()
        .fill(if on { t.accent_blue } else { t.checkbox_border });
    let track = if on {
        track.child(spacer()).child(knob)
    } else {
        track.child(knob).child(spacer())
    };
    choice(key, "switch", label, on, track, action, t).press_on_return()
}

/// A full-width row: the `mark` of its state, then the label.
fn choice<M>(
    key: &'static str,
    role: &'static str,
    label: &'static str,
    checked: bool,
    mark: El,
    action: impl IntoPressHandler<M>,
    t: &Theme,
) -> El {
    clickable(
        row()
            .key(key)
            .role(role)
            .label(label)
            .checked(checked)
            .w_full()
            .h(ROW_H)
            .px(8.0)
            .gap(12.0)
            .center_y()
            .radius(6.0)
            .child(mark)
            .child(
                text(label)
                    .font(TextStyle::new(FONT, 400.0))
                    .color(t.text_strong),
            ),
        t.hover_pane,
        Some(action),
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
        .focus_visible_within_ring(z(0.8), 0.0, t.accent_blue)
}

/// A field's key preview: Escape closes Preferences.
pub(super) fn escape_closes_prefs(s: &mut State, ev: &KeyEvent, _: &mut Tx) -> bool {
    if ev.mods == Mods::NONE && ev.key == Key::Escape {
        s.close_prefs();
        return true;
    }
    false
}
