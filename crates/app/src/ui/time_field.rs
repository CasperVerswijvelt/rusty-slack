//! The select-style field and the quarter-hour menu, for the dialogs that take a time.

use super::{State, clickable::clickable, icons, menu, theme::*};
use rune::{El, TextStyle, Tx, icon, row, spacer, text};
use rune_kit::Placement;
use slack_core::menu_value_label;
use slack_core::{HourClock, quarter_hours};

const FIELD_H: f32 = 44.0;
const FIELD_RADIUS: f32 = 8.0;
const TEXT_SIZE: f32 = 15.0;
/// The quarter-hour menu scrolls inside this height.
const TIME_MENU_H: f32 = 264.0;

/// A select-style field: the value and a chevron, opening something on a click. The caller
/// sizes it.
pub(super) fn select_field(
    key: &'static str,
    label: &'static str,
    value: String,
    popup: rune::HasPopup,
    t: &Theme,
    open: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    clickable(
        row()
            .key(key)
            .role("button")
            .has_popup(popup)
            .label(menu_value_label(&value, label))
            .h(FIELD_H)
            .px(12.0)
            .radius(FIELD_RADIUS)
            .border(z(0.8), t.composer_border)
            .center_y()
            .child(
                text(value)
                    .font(TextStyle::new(TEXT_SIZE, 400.0))
                    .color(t.text_strong)
                    .truncate()
                    .min_w(0.0)
                    .shrink(),
            )
            .child(spacer())
            .child(icon(&icons::CHEVRON_DOWN_16, z(12.0)).color(t.text_tertiary)),
        t.hover_pane,
        Some(open),
    )
}

/// How a picked time reads: "9:15".
pub(super) fn time_label(clock: HourClock, time: (u32, u32)) -> String {
    quarter_hours(clock)
        .into_iter()
        .find(|(h, m, _)| (*h, *m) == time)
        .map(|(_, _, l)| l)
        .unwrap_or_default()
}

/// The menu of quarter hours under `anchor`, keyed `key`; a pick goes to `set`.
pub(super) fn time_menu(
    key: &str,
    anchor: &'static str,
    current: (u32, u32),
    clock: HourClock,
    width: f32,
    set: fn(&mut State, (u32, u32)),
) -> menu::Menu {
    let items = quarter_hours(clock)
        .into_iter()
        .enumerate()
        .map(|(i, (hour, minute, label))| {
            menu::Item::new(format!("{key}-{i}"), label)
                .checked((hour, minute) == current)
                .on(move |s: &mut State, _: &mut Tx| set(s, (hour, minute)))
        })
        .collect();
    menu::Menu::new(
        key,
        menu::Anchor::Element {
            key: anchor.into(),
            placement: Placement::BottomStart,
            gap: 4.0,
        },
        items,
    )
    .width(width)
    .max_height(TIME_MENU_H)
}
