//! The workspace rail: a tile per workspace and the "+" add tile, then Home, DMs, Activity, Files
//! and More.

use super::{
    State,
    clickable::{DISABLED, clickable},
    icons,
    theme::*,
};
use rune::{Color, El, Icon, Image, SurfaceFit, TextStyle, col, el, icon, row, text};
use slack_core::{ViewState, count_label, initial};

/// What one workspace tile draws, built from that workspace's view.
pub(super) struct TileData {
    pub team_id: String,
    pub name: String,
    pub icon: Option<Image>,
    /// The white dot: an unread conversation that is not muted.
    pub unread: bool,
    /// The red count, which wins over the dot.
    pub mentions: u32,
    /// Slack ended this workspace's session: the tile is dimmed.
    pub signed_out: bool,
}

impl TileData {
    pub(super) fn new(v: &ViewState, icon: Option<Image>) -> TileData {
        let badge = v.rail_badge();
        TileData {
            team_id: v.team_id.clone(),
            name: v.workspace_name.clone(),
            icon,
            unread: badge.unread,
            mentions: badge.mentions,
            signed_out: matches!(v.status, slack_core::Status::SignedOut { by_user: false }),
        }
    }
}

/// Key of workspace `team`'s tile: the menu anchors to it.
pub(super) fn tile_key(team: &str) -> String {
    format!("workspace-tile-{team}")
}

pub(super) fn view(tiles: &[TileData], active: usize, can_add: bool, t: &Theme) -> El {
    let mut stack = col()
        .w_full()
        .pl(RAIL_TILE_X)
        .pt(RAIL_TILES_TOP)
        .pb(z(6.0))
        .gap(RAIL_TILE_PITCH - RAIL_TILE_H)
        .items_start();
    for (i, tile) in tiles.iter().enumerate() {
        stack = stack.child(workspace_tile(i, tile, i == active, t));
    }
    stack = stack.child(add_tile(can_add, t));
    col()
        .key("rail")
        .w(RAIL_W)
        .h_full()
        .fill(t.frame)
        .items_start()
        .child(stack)
        .child(item(t, "Home", &icons::HOME, true))
        .child(item(t, "DMs", &icons::DMS, false))
        .child(item(t, "Activity", &icons::ACTIVITY, false))
        .child(item(t, "Files", &icons::FILES, false))
        .child(item(t, "More", &icons::MORE, false))
}

/// One workspace: its icon (or initial), the ring when active, then the dot or count. A press on
/// another workspace switches to it; on the active one it opens the workspace menu.
fn workspace_tile(i: usize, tile: &TileData, active: bool, t: &Theme) -> El {
    let mut face = el()
        .key(format!("tile-face-{}", tile.team_id))
        .w(RAIL_TILE_W)
        .h(RAIL_TILE_H)
        .radius(RAIL_TILE_RADIUS)
        .center();
    face = match &tile.icon {
        Some(img) => face.pixels_fit(img.pixels(), SurfaceFit::Fill),
        None => face.fill(t.rail_selected_tile).child(
            text(initial(&tile.name))
                .font(TextStyle::new(RAIL_LABEL_FONT * 1.6, 700.0))
                .color(t.sidebar_selected_text),
        ),
    };
    if tile.signed_out {
        face = face.opacity(DISABLED_OPACITY);
    }
    let mut outer = el()
        .key(tile_key(&tile.team_id))
        .role("button")
        .label(tile.name.clone())
        .w(RAIL_TILE_W)
        .h(RAIL_TILE_H)
        .radius(RAIL_TILE_RADIUS)
        .child(face);
    if active {
        outer = outer.child(
            el().key(format!("tile-ring-{}", tile.team_id))
                .absolute(0.0, 0.0)
                .w(RAIL_TILE_W)
                .h(RAIL_TILE_H)
                .radius(RAIL_TILE_RADIUS)
                .border(1.0, t.rail_selected_tile),
        );
    }
    if tile.mentions > 0 {
        outer = outer.child(count_badge(&tile.team_id, tile.mentions, t));
    } else if tile.unread {
        outer = outer.child(unread_dot(&tile.team_id, t));
    }
    clickable(
        outer,
        t.hover_rail,
        Some(move |s: &mut State| s.tile_pressed(i)),
    )
}

/// The white dot at the tile's top right, ringed in the rail colour.
fn unread_dot(team: &str, t: &Theme) -> El {
    let size = RAIL_DOT + 2.0 * RAIL_DOT_RING;
    el().key(format!("rail-dot-{team}"))
        .pin(None, Some(-RAIL_BADGE_OUT), Some(-RAIL_BADGE_OUT), None)
        .size(size, size)
        .radius(size / 2.0)
        .fill(t.frame)
        .center()
        .child(
            el().size(RAIL_DOT, RAIL_DOT)
                .radius(RAIL_DOT / 2.0)
                .fill(Color::WHITE),
        )
}

/// The red mention count at the tile's top right.
fn count_badge(team: &str, mentions: u32, t: &Theme) -> El {
    row()
        .key(format!("rail-badge-{team}"))
        .pin(None, Some(-RAIL_BADGE_OUT), Some(-RAIL_BADGE_OUT), None)
        .min_w(RAIL_BADGE_W)
        .h(RAIL_BADGE_H)
        .px(z(3.0))
        .radius(RAIL_BADGE_H / 2.0)
        .fill(t.danger)
        .center()
        .child(
            text(count_label(mentions))
                .font(TextStyle::new(RAIL_BADGE_FONT, 700.0))
                .color(Color::WHITE),
        )
}

/// The "+" under the last tile: adds a workspace through the sign-in helper.
fn add_tile(can_add: bool, t: &Theme) -> El {
    let tile = el()
        .key("rail-add")
        .role("button")
        .label("Add a workspace")
        .w(RAIL_TILE_W)
        .h(RAIL_TILE_H)
        .radius(RAIL_TILE_RADIUS)
        .center()
        .child(icon(&icons::PLUS, RAIL_LABEL_FONT * 1.7).color(t.sidebar_selected_text));
    let action = can_add.then_some(|s: &mut State| s.add_workspace());
    clickable(tile, t.hover_rail, action)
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
