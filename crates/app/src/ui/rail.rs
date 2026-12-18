//! The workspace rail: workspace tile, then Home, DMs, Activity, Files and More.

use super::{
    clickable::{DISABLED, clickable},
    icons,
    theme::*,
};
use rune::{Color, El, Icon, TextStyle, col, el, icon, text};
use slack_core::{ViewState, initial};

pub(super) fn view(v: &ViewState, t: &Theme) -> El {
    let tile = col()
        .key("workspace-tile")
        .w(RAIL_TILE_W)
        .h(RAIL_TILE_H)
        .radius(RAIL_TILE_RADIUS)
        .border(1.0, t.rail_selected_tile)
        .center()
        .child(
            text(initial(&v.workspace_name))
                .font(TextStyle::new(RAIL_LABEL_FONT * 1.6, 700.0))
                .color(t.sidebar_selected_text),
        );
    // Nothing behind it yet (a workspace switcher comes later).
    let tile = clickable(tile, t.hover_rail, DISABLED);
    col()
        .key("rail")
        .w(RAIL_W)
        .h_full()
        .fill(t.frame)
        .items_start()
        .child(col().w_full().h(RAIL_ITEM_PITCH).center().child(tile))
        .child(item(t, "Home", &icons::HOME, true))
        .child(item(t, "DMs", &icons::DMS, false))
        .child(item(t, "Activity", &icons::ACTIVITY, false))
        .child(item(t, "Files", &icons::FILES, false))
        .child(item(t, "More", &icons::MORE, false))
}

/// Home is the current view, so it has nothing to press. The others are not built yet: disabled.
fn item(t: &Theme, label: &'static str, glyph: &'static Icon, selected: bool) -> El {
    let mut tile = el()
        .w(RAIL_TILE_W)
        .h(RAIL_TILE_H)
        .radius(RAIL_TILE_RADIUS)
        .center()
        .child(icon(glyph, RAIL_LABEL_FONT * 1.7).color(t.sidebar_selected_text));
    if selected {
        tile = tile.fill(t.rail_selected_tile);
    }
    let mut name = text(label)
        .font(TextStyle::new(RAIL_LABEL_FONT, 400.0))
        .color(t.sidebar_selected_text);
    if !selected {
        tile = clickable(tile, t.hover_rail, DISABLED);
        name = clickable(name, Color::TRANSPARENT, DISABLED);
    }
    col()
        .key(format!("rail-{label}"))
        .w_full()
        .h(RAIL_ITEM_PITCH)
        .center()
        .gap(2.0)
        .child(tile)
        .child(name)
}
