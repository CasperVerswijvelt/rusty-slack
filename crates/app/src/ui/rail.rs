//! The workspace rail: a tile per workspace and the "+" add tile, then Home, DMs, Activity, Files
//! and More.

use super::{
    State, avatar,
    clickable::clickable,
    icons,
    menu::{Anchor, Item, Menu},
    motion::Motion,
    profile,
    rail_icons::{self, Glyph},
    theme::*,
    tooltip,
};
use rune::{
    Color, El, Icon, Image, ScrollSpec, SurfaceFit, TextStyle, Tx, col, el, icon, row, spacer, text,
};
use rune_kit::Placement;
use slack_core::{
    ActivityFilter, LaterTab, Presence, ViewKind, ViewState, count_label, initial, tile_badge,
};
use std::time::Duration;

// Rail items, measured against Slack's rail (docs/reference/slack-ui.md, "Rail glyphs"). Real pt,
// not scaled by `z`: the build zoom already makes our pt match Slack's at 100%.
/// Item tile, square.
const RAIL_ITEM_TILE: f32 = 35.0;
/// Item tile corner radius (Slack's measures 7.7 to 8).
const RAIL_ITEM_RADIUS: f32 = 8.0;
/// Glyph box: the 24 grid's 3.5 to 20.5 drawing plus its stroke fills about 17 pt of it.
const RAIL_ICON: f32 = 22.0;
const RAIL_ITEM_LABEL_FONT: f32 = 10.4;
/// Tile bottom to label box.
const RAIL_ITEM_GAP: f32 = 4.4;
/// Keeps the tile where it was in the pitch.
const RAIL_ITEM_PAD_B: f32 = 11.8;

/// What one workspace tile draws, built from that workspace's view.
pub(super) struct TileData {
    pub team_id: String,
    pub name: String,
    /// What a screen reader says: the name and the unread state.
    pub label: String,
    pub icon: Option<Image>,
    /// The white dot: an unread conversation that is not muted.
    pub unread: bool,
    /// The red count, which wins over the dot.
    pub mentions: u32,
    /// Slack ended this workspace's session: the tile is dimmed.
    pub signed_out: bool,
}

impl TileData {
    pub(super) fn new(v: &ViewState, icon: Option<Image>, active: bool) -> TileData {
        let badge = tile_badge(v.rail_badge(), active);
        TileData {
            team_id: v.team_id.clone(),
            name: v.workspace_name.clone(),
            label: slack_core::rail_tile_label(
                &v.workspace_name,
                badge.unread,
                badge.mentions,
                v.status.session_ended(),
            ),
            icon,
            unread: badge.unread,
            mentions: badge.mentions,
            signed_out: v.status.session_ended(),
        }
    }
}

/// You, at the bottom of the rail: your avatar and presence.
#[derive(Default)]
pub(super) struct SelfTile {
    pub avatar: Option<Image>,
    /// Shown until the avatar is there.
    pub initial: String,
    pub presence: Option<Presence>,
    /// Notifications are paused: the zzz badge replaces the presence dot.
    pub paused: bool,
    /// Your name, for the tooltip; empty until your profile is loaded.
    pub name: String,
    /// The open profile card hangs from the avatar.
    pub opened_profile: bool,
}

/// The avatar's element key: its menus and your profile card hang from it.
pub(super) const SELF_KEY: &str = "rail-self";

/// Key of workspace `team`'s tile: the menu anchors to it.
pub(super) fn tile_key(team: &str) -> String {
    format!("workspace-tile-{team}")
}

pub(super) fn view(
    tiles: &[TileData],
    active: usize,
    can_add: bool,
    me: &SelfTile,
    (pane, side): (Option<ViewKind>, Option<ViewKind>),
    (activity_unread, more_open): (u32, bool),
    t: &Theme,
) -> El {
    // The tiles scroll when there are too many for the rail; Home and the items stay in place.
    let mut stack = col()
        .key("rail-tiles")
        .w_full()
        // At least the first tile and the add tile show: a rail shorter than its items scrolls as a
        // whole, nothing in it shrinks.
        .min_h(RAIL_TILES_TOP + 2.0 * RAIL_TILE_PITCH + z(6.0))
        .shrink()
        .scroll(ScrollSpec::default())
        .pl(RAIL_TILE_X)
        .pt(RAIL_TILES_TOP)
        .pb(z(6.0))
        .gap(RAIL_TILE_PITCH - RAIL_TILE_H)
        .items_start();
    for (i, tile) in tiles.iter().enumerate() {
        stack = stack.child(fixed(workspace_tile(i, tile, i == active, t)));
    }
    stack = stack.child(fixed(add_tile(can_add, t)));
    // Everything above the create and avatar tiles scrolls when the rail is short; the two tiles
    // stay pinned at the bottom.
    let scrolling = col()
        .key("rail-scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .items_start()
        .scroll(ScrollSpec::default())
        .child(stack)
        // The current place is selected: Home is the channel sidebar, DMs, Activity and Later their
        // lists, Files its view (D21). None is while a pane view covers the conversation; a press returns from it.
        .child(
            RailItem::new(
                "Home",
                &rail_icons::HOME,
                pane.is_none() && side.is_none(),
                Some(|s: &mut State| s.open_view(ViewKind::Home)),
            )
            .view(t),
        )
        .child(
            RailItem::new(
                "DMs",
                &rail_icons::DMS,
                pane.is_none() && side == Some(ViewKind::Dms),
                Some(|s: &mut State| s.open_view(ViewKind::Dms)),
            )
            .view(t),
        )
        .child(
            RailItem::new(
                "Activity",
                &rail_icons::ACTIVITY,
                pane.is_none() && matches!(side, Some(ViewKind::Activity(_))),
                Some(|s: &mut State| s.open_view(ViewKind::Activity(ActivityFilter::All))),
            )
            .badge(activity_unread)
            .view(t),
        )
        .child(
            RailItem::new(
                "Later",
                &rail_icons::LATER,
                pane.is_none() && matches!(side, Some(ViewKind::Later(_))),
                Some(|s: &mut State| s.open_view(ViewKind::Later(LaterTab::InProgress))),
            )
            .view(t),
        )
        .child(
            RailItem::new(
                "Files",
                &rail_icons::FILES,
                pane == Some(ViewKind::Files),
                Some(|s: &mut State| s.open_view(ViewKind::Files)),
            )
            .view(t),
        )
        // Selected while its menu is open.
        .child(
            RailItem::new(
                "More",
                &rail_icons::MORE,
                more_open,
                Some(|s: &mut State| s.open_more_menu()),
            )
            .opens_menu()
            .view(t),
        )
        .child(spacer());
    col()
        .key("rail")
        .role("navigation")
        .label("Workspaces")
        .w(RAIL_W)
        .h_full()
        .fill(t.frame)
        .items_start()
        .child(scrolling)
        .child(fixed(create_tile(t)))
        .child(fixed(self_tile(me, t)))
}

/// A rail child that keeps its size when the rail is short.
fn fixed(e: El) -> El {
    e.shrink_by(0.0)
}

impl State {
    /// The More menu beside the rail's More item (Ctrl+0, Alt+0 off macOS): the views that have no item of their
    /// own (every rail tab is shown, so nothing else is hidden).
    pub(super) fn open_more_menu(&mut self) {
        let open = |kind: ViewKind| move |s: &mut State, _: &mut Tx| s.open_view(kind);
        let items = vec![
            Item::new("more-unreads", "Unread messages")
                .icon(&icons::UNREADS)
                .on(open(ViewKind::Unreads)),
            Item::new("more-threads", "Threads")
                .icon(&icons::THREADS)
                .on(open(ViewKind::Threads)),
            Item::new("more-browse", "Browse channels")
                .icon(&icons::CHANNELS)
                .on(|s, tx| s.open_browser(tx)),
        ];
        let anchor = Anchor::Element {
            key: "rail-tile-More".into(),
            placement: Placement::RightStart,
            gap: z(8.0),
        };
        self.open_menu(Menu::new("rail-more-menu", anchor, items).target(MORE_TARGET));
    }

    /// The Create new menu beside the rail's "+" above your avatar.
    pub(super) fn open_create_menu(&mut self) {
        let items = vec![
            Item::new("create-message", "New message")
                .icon(&icons::COMPOSE)
                .on(|s, tx| s.open_new_message(tx)),
            Item::new("create-channel", "Create channel")
                .icon(&icons::CHANNELS)
                .on(|s, tx| s.open_create_channel(tx)),
        ];
        let anchor = Anchor::Element {
            key: "rail-create".into(),
            placement: Placement::RightEnd,
            gap: z(8.0),
        };
        self.open_menu(Menu::new("rail-create-menu", anchor, items));
    }

    /// The More menu is open.
    pub(super) fn more_menu_open(&self) -> bool {
        self.menu_target() == Some(MORE_TARGET)
    }
}

/// What the More menu is about: the rail item shows selected while it is open.
const MORE_TARGET: &str = "rail-more";

/// The "+" above your avatar: Create new, a menu of New message and Create channel.
fn create_tile(t: &Theme) -> El {
    let tile = el()
        .key("rail-create")
        .role("button")
        .label("Create new")
        .help("Create new")
        .has_popup(rune::HasPopup::Menu)
        .w(RAIL_TILE_W)
        .h(RAIL_TILE_H)
        .radius(RAIL_TILE_RADIUS)
        .fill(t.rail_selected_tile)
        .center()
        .child(icon(&icons::PLUS, RAIL_LABEL_FONT * 1.7).color(t.frame_text));
    row().w_full().pl(RAIL_TILE_X).pb(z(10.0)).child(clickable(
        tile,
        t.hover_rail,
        Some(|s: &mut State| s.open_create_menu()),
    ))
}

/// Your avatar (29 square, x 13.5) with the presence dot at its bottom right. A press opens the
/// profile menu.
fn self_tile(me: &SelfTile, t: &Theme) -> El {
    let face = el()
        .key("rail-self-face")
        .size(RAIL_SELF_SIZE, RAIL_SELF_SIZE)
        .radius(RAIL_TILE_RADIUS);
    let face = match &me.avatar {
        Some(img) => face.pixels_fit(img.pixels(), SurfaceFit::Fill),
        // A visible fallback on the rail: your initial on a light fill with a 1 px edge.
        None => face
            .fill(t.rail_selected_tile)
            .border(1.0, t.frame_text)
            .center()
            .child(
                text(me.initial.clone())
                    .font(TextStyle::new(RAIL_SELF_SIZE * 0.5, 700.0))
                    .color(t.frame_text),
            ),
    };
    let d = avatar::Dot {
        place: avatar::Place::Nav,
        size: RAIL_SELF_DOT,
        ring: RAIL_DOT_RING / 2.0,
        ring_color: t.frame,
        away_ink: t.frame_text,
    };
    let tile = avatar::with_presence(
        "self",
        face,
        RAIL_SELF_SIZE,
        me.presence.filter(|_| !me.paused),
        d,
        t,
    );
    let tile = if me.paused {
        el().size(RAIL_SELF_SIZE, RAIL_SELF_SIZE)
            .child(tile)
            .child(paused_badge(t))
    } else {
        tile
    };
    let name = match me.name.as_str() {
        "" => "You",
        name => name,
    };
    let button = el()
        .key(SELF_KEY)
        .role("button")
        .label(name.to_string())
        .has_popup(rune::HasPopup::Menu)
        // Return on a button goes to the window otherwise.
        .press_on_return()
        .size(RAIL_SELF_SIZE, RAIL_SELF_SIZE)
        .radius(RAIL_TILE_RADIUS)
        .child(tile);
    let button = clickable(
        tooltip::tip(button, name, Vec::new()),
        t.hover_rail,
        Some(|s: &mut State| s.toggle_profile_menu()),
    );
    row()
        .w_full()
        .pl(RAIL_TILE_X)
        .pb(RAIL_SELF_BOTTOM)
        .child(profile::report_anchor(button, me.opened_profile))
}

/// The zzz badge at the avatar's bottom right, ringed in the rail colour.
fn paused_badge(t: &Theme) -> El {
    let out = -RAIL_PAUSED_BADGE / 4.0;
    el().key("rail-paused")
        .role("img")
        .label("Notifications paused")
        .pin(None, None, Some(out), Some(out))
        .size(RAIL_PAUSED_BADGE, RAIL_PAUSED_BADGE)
        .radius(RAIL_PAUSED_BADGE / 2.0)
        .fill(t.frame)
        .center()
        .child(icon(&icons::ZZZ, RAIL_PAUSED_BADGE - 2.0).color(t.frame_text))
}

/// One workspace: its icon (or initial), the ring when active, then the dot or count (not on the
/// active one). A press on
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
                .color(t.frame_text),
        ),
    };
    if tile.signed_out {
        face = face.opacity(DISABLED_OPACITY);
    }
    let mut outer = el()
        .key(tile_key(&tile.team_id))
        .role("button")
        .label(tile.label.clone())
        .a11y_selected(active)
        .w(RAIL_TILE_W)
        .h(RAIL_TILE_H)
        .radius(RAIL_TILE_RADIUS)
        .child(face);
    if active {
        outer = outer.child(
            // Outside the tile, so it shows on initial tiles too.
            el().key(format!("tile-ring-{}", tile.team_id))
                .absolute(-RAIL_RING_GAP, -RAIL_RING_GAP)
                .w(RAIL_TILE_W + 2.0 * RAIL_RING_GAP)
                .h(RAIL_TILE_H + 2.0 * RAIL_RING_GAP)
                .radius(RAIL_RING_RADIUS)
                .border(RAIL_RING_W, t.frame_text.alpha(0.6)),
        );
    }
    if tile.mentions > 0 {
        outer = outer.child(count_badge(
            format!("rail-badge-{}", tile.team_id),
            tile.mentions,
            -RAIL_BADGE_OUT,
            t,
        ));
    } else if tile.unread {
        outer = outer.child(unread_dot(&tile.team_id, t));
    }
    clickable(
        outer,
        t.hover_rail,
        Some(move |s: &mut State, tx: &mut Tx| s.tile_pressed(i, tx)),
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

/// The red count at the tile's top right.
fn count_badge(key: String, mentions: u32, top: f32, t: &Theme) -> El {
    row()
        .key(key)
        .pin(None, Some(top), Some(-RAIL_BADGE_OUT), None)
        .min_w(RAIL_BADGE_W)
        .h(RAIL_BADGE_H)
        .px(z(3.0))
        .radius(RAIL_BADGE_H / 2.0)
        .fill(t.count_bg)
        .center()
        .child(
            text(count_label(mentions))
                .font(TextStyle::new(RAIL_BADGE_FONT, 700.0))
                .color(t.count_text),
        )
}

/// The "+" under the last tile: adds a workspace through the sign-in helper.
fn add_tile(can_add: bool, t: &Theme) -> El {
    let tile = el()
        .key("rail-add")
        .role("button")
        .label("Add a workspace")
        .help("Add a workspace")
        .w(RAIL_TILE_W)
        .h(RAIL_TILE_H)
        .radius(RAIL_TILE_RADIUS)
        .center()
        .child(icon(&icons::PLUS, RAIL_LABEL_FONT * 1.7).color(t.frame_text));
    let action = can_add.then_some(|s: &mut State| s.add_workspace());
    clickable(tile, t.hover_rail, action)
}

/// A rail item. The selected item is the current place, so it has nothing to press. Items
/// without an action are not built yet: disabled.
struct RailItem {
    label: &'static str,
    glyph: &'static Glyph,
    selected: bool,
    action: Option<fn(&mut State)>,
    /// A red count at the icon's top right; 0 draws none.
    badge: u32,
    /// A press opens a menu.
    opens_menu: bool,
}

impl RailItem {
    fn new(
        label: &'static str,
        glyph: &'static Glyph,
        selected: bool,
        action: Option<fn(&mut State)>,
    ) -> Self {
        Self {
            label,
            glyph,
            selected,
            action,
            badge: 0,
            opens_menu: false,
        }
    }

    fn badge(mut self, count: u32) -> Self {
        self.badge = count;
        self
    }

    fn opens_menu(mut self) -> Self {
        self.opens_menu = true;
        self
    }

    fn view(self, t: &Theme) -> El {
        let Self {
            label,
            glyph,
            selected,
            action,
            badge,
            opens_menu,
        } = self;
        let mut tile = el()
            .key(format!("rail-tile-{label}"))
            .role("button")
            .label(label)
            .w(RAIL_ITEM_TILE)
            .h(RAIL_ITEM_TILE)
            .radius(RAIL_ITEM_RADIUS)
            .center()
            .child(glyph_stack(glyph, selected, t));
        if opens_menu {
            tile = tile.has_popup(rune::HasPopup::Menu);
        }
        if selected {
            tile = tile.fill(t.rail_selected_tile);
        }
        if badge > 0 {
            tile = tile.child(count_badge(
                format!("rail-{}-badge", label.to_lowercase()),
                badge,
                RAIL_ITEM_BADGE_TOP,
                t,
            ));
        }
        let mut name = text(label)
            .role("button")
            .label(label)
            .font(TextStyle::new(RAIL_ITEM_LABEL_FONT, 400.0))
            .color(t.frame_text);
        if !selected {
            tile = clickable(tile, t.hover_rail, action);
            name = clickable(name, Color::TRANSPARENT, action);
        }
        col()
            .key(format!("rail-{label}"))
            .w_full()
            .h(RAIL_ITEM_PITCH)
            .center()
            .gap(RAIL_ITEM_GAP)
            .pb(RAIL_ITEM_PAD_B)
            .child(tile)
            .child(name)
            .shrink_by(0.0)
    }
}

/// The outline and the filled glyph, one over the other: selecting fades the one into the other
/// over `SHORT`. An item with one glyph for both (More) draws it once.
fn glyph_stack(g: &Glyph, selected: bool, t: &Theme) -> El {
    let fade = Motion::fade(Motion::SHORT, Duration::ZERO);
    let layer = |ic: &'static Icon, shown: bool| {
        icon(ic, RAIL_ICON)
            .color(t.frame_text)
            .opacity(if shown { 1.0 } else { 0.0 })
            .opacity_motion(fade)
    };
    let stack = el().size(RAIL_ICON, RAIL_ICON);
    if std::ptr::eq(g.outline, g.filled) {
        return stack.child(icon(g.outline, RAIL_ICON).color(t.frame_text));
    }
    stack
        .child(layer(g.outline, !selected))
        .child(layer(g.filled, selected).absolute(0.0, 0.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};

    fn tiles(n: usize) -> Vec<TileData> {
        (0..n)
            .map(|i| TileData {
                team_id: format!("T{i}"),
                name: format!("Team {i}"),
                label: format!("Team {i}"),
                icon: None,
                unread: false,
                mentions: 0,
                signed_out: false,
            })
            .collect()
    }

    /// With many workspaces the tiles scroll: Home and the items below stay inside the window.
    #[test]
    fn many_tiles_scroll_and_keep_the_items_reachable() {
        let height = 600.0;
        let mut rt = Runtime::new(
            tiles(9),
            |tiles: &Vec<TileData>, _| {
                view(
                    tiles,
                    0,
                    true,
                    &SelfTile::default(),
                    (None, None),
                    (0, false),
                    &Theme::new(false),
                )
            },
            (200.0, height),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.frame(1.0 / 60.0);
        for label in ["Home", "More"] {
            let e = rt
                .elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some(&format!("rail-{label}")))
                .expect("item");
            assert!(e.rect[1] + e.rect[3] <= height + 0.5, "{label} is in view");
        }
    }
}
