//! Preferences > General: the tray (menu bar) icon, and the switch row the panes share.

use super::{FONT, PAD, Prefs, heading};
use crate::ui::{State, clickable::clickable, theme::*};
use rune::{Color, El, TextStyle, col, el, row, spacer, text};
use slack_core::tray_setting_label;

const SWITCH_W: f32 = 36.0;
const SWITCH_H: f32 = 20.0;
const ROW_H: f32 = 32.0;

/// A labelled on and off switch; a press runs `action`.
pub(super) fn switch_row(
    key: &'static str,
    label: &'static str,
    on: bool,
    action: impl Fn(&mut State) + 'static,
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
    clickable(
        row()
            .key(key)
            .role("switch")
            .label(label)
            .checked(on)
            .w_full()
            .h(ROW_H)
            .px(8.0)
            .gap(12.0)
            .center_y()
            .radius(6.0)
            .child(track)
            .child(
                text(label)
                    .font(TextStyle::new(FONT, 400.0))
                    .color(t.text_strong),
            ),
        t.hover_pane,
        Some(action),
    )
}

pub(super) fn pane(s: &State, _: &Prefs, t: &Theme) -> El {
    let on = s.settings.tray_icon;
    col()
        .w_full()
        .h_full()
        .px(PAD)
        .py(PAD)
        .gap(12.0)
        .child(heading(t, "General"))
        .child(switch_row(
            "prefs-tray-icon",
            tray_setting_label(cfg!(target_os = "macos")),
            on,
            move |s: &mut State| s.set_tray_icon(!on),
            t,
        ))
}
