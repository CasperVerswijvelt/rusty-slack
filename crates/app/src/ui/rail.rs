//! The workspace rail: a tile per workspace and the "+" add tile, then the tabs shown (Home, DMs,
//! Activity, Later, Files, as Preferences > Navigation has them) and More.

use super::{
    State, avatar,
    clickable::clickable,
    icons,
    menu::{Anchor, Item, Menu},
    motion::Motion,
    rail_icons::{self, Glyph},
    theme::*,
    tooltip,
};
use rune::{
    Color, El, Icon, Image, ScrollSpec, SurfaceFit, TextStyle, Transition, Tx, col, el, icon, row,
    spacer, text,
};
use rune_kit::Placement;
use slack_core::{
    Presence, RailTab, ViewKind, ViewState, count_label, initial, later_item_label,
    more_item_label, rail_item_label, rail_self_label, rail_split, tile_badge,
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
/// The space between the add tile and Home.
const TILES_GAP: f32 = z(6.0);
/// The least the workspace tiles shrink to: the first one and the add tile.
const TILES_MIN_H: f32 = 2.0 * RAIL_TILE_PITCH;

/// What scrolls in a window `window_h` high: the title bar and the tiles pinned at the bottom
/// take the rest.
fn scroll_h(window_h: f32) -> f32 {
    let create = RAIL_TILE_H + z(10.0);
    let me = RAIL_SELF_SIZE + RAIL_SELF_BOTTOM;
    window_h - TITLE_BAR_H - create - me
}

/// The height the tabs and More have, with the workspace tiles at their least. The last item's
/// bottom padding is empty, so it may be cut.
fn items_room(window_h: f32) -> f32 {
    scroll_h(window_h) - (RAIL_TILES_TOP - TILE_GAP + TILES_MIN_H) + RAIL_ITEM_PAD_B
}

/// The height of `tiles` tiles and the add tile where `items` tabs leave no room for all, on a
/// whole tile, and the gap under it (out of the last item's empty bottom). None if all fit.
fn tiles_max(window_h: f32, tiles: usize, items: usize) -> Option<(f32, f32)> {
    // The tiles give way to the whole of every item, its empty bottom too.
    let items_h = items as f32 * RAIL_ITEM_PITCH;
    let room = scroll_h(window_h) - (RAIL_TILES_TOP - TILE_GAP) - items_h;
    let all = (tiles + 1) as f32 * RAIL_TILE_PITCH + TILES_GAP;
    let h = (room / RAIL_TILE_PITCH).floor().max(2.0) * RAIL_TILE_PITCH;
    let gap = (room + RAIL_ITEM_PAD_B - h).clamp(0.0, TILES_GAP);
    (window_h > 0.0 && room < all).then_some((h, gap))
}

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
    pub count: u32,
    /// Slack ended this workspace's session: the tile is dimmed.
    pub signed_out: bool,
}

impl TileData {
    pub(super) fn new(v: &ViewState, icon: Option<Image>, active: bool) -> TileData {
        let badge = tile_badge(v.rail_badge(), active);
        TileData {
            team_id: v.team_id.clone(),
            name: v.workspace_name.clone(),
            label: slack_core::rail_tile_label(&v.workspace_name, badge, v.status.session_ended()),
            icon,
            unread: badge.unread,
            count: badge.count(),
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
}

/// The avatar's element key: its menus hang from it.
pub(super) const SELF_KEY: &str = "rail-self";

/// Where you are and what the items show.
pub(super) struct Nav {
    pub pane: Option<ViewKind>,
    pub side: Option<ViewKind>,
    pub activity_unread: u32,
    pub later_due: u32,
    pub more_open: bool,
    pub shown: Vec<RailTab>,
    pub hidden: Vec<RailTab>,
    /// The window's height less the clip bar's, in view points, 0 before it is laid out.
    pub window_h: f32,
}

impl Nav {
    pub(super) fn new(s: &State) -> Nav {
        let room = items_room(s.card_bottom());
        let (shown, hidden) = rail_split(&s.settings, room, RAIL_ITEM_PITCH);
        Nav {
            pane: s.view_kind(),
            side: s.side_kind(),
            activity_unread: s.view_state().activity_unread,
            later_due: s.view_state().later_due,
            more_open: s.more_menu_open(),
            shown,
            hidden,
            window_h: s.card_bottom(),
        }
    }

    /// The current place is the tab's: Home is the channel sidebar, DMs, Activity and Later their
    /// lists, Files its view (D21). None is while another pane view covers the conversation.
    fn on(&self, tab: RailTab) -> bool {
        let pane = self.pane.is_none();
        match tab {
            RailTab::Home => pane && self.side.is_none(),
            RailTab::Dms => pane && self.side == Some(ViewKind::Dms),
            RailTab::Activity => pane && matches!(self.side, Some(ViewKind::Activity(_))),
            RailTab::Later => pane && matches!(self.side, Some(ViewKind::Later(_))),
            RailTab::Files => self.pane == Some(ViewKind::Files),
        }
    }

    /// Activity's and Later's count, on the tab; on More while the tab is hidden.
    fn count(&self, tab: RailTab) -> u32 {
        match tab {
            RailTab::Activity => self.activity_unread,
            RailTab::Later => self.later_due,
            _ => 0,
        }
    }
}

pub(super) fn glyph(tab: RailTab) -> &'static Glyph {
    match tab {
        RailTab::Home => &rail_icons::HOME,
        RailTab::Dms => &rail_icons::DMS,
        RailTab::Activity => &rail_icons::ACTIVITY,
        RailTab::Later => &rail_icons::LATER,
        RailTab::Files => &rail_icons::FILES,
    }
}

/// A rail child that eases to its new place after a move.
fn glides(e: El) -> El {
    e.frame_motion(Motion::size(Motion::MEDIUM))
}

/// The space between two tiles.
pub(super) const TILE_GAP: f32 = RAIL_TILE_PITCH - RAIL_TILE_H;

/// Tile `e` of workspace `team` with the space above it, which the drop line is drawn in.
pub(super) fn tile_place(team: &str, e: El) -> El {
    col()
        .key(format!("workspace-place-{team}"))
        .pt(TILE_GAP)
        .child(e)
}

/// Key of workspace `team`'s tile: the menu anchors to it.
pub(super) fn tile_key(team: &str) -> String {
    format!("workspace-tile-{team}")
}

pub(super) fn view(
    tiles: &[TileData],
    active: usize,
    can_add: bool,
    me: &SelfTile,
    nav: &Nav,
    place: impl Fn(&str, El) -> El,
    t: &Theme,
) -> El {
    // The tiles scroll when there are too many for the rail; Home and the items stay in place.
    let mut stack = col()
        .key("rail-tiles")
        .w_full()
        // Never under the first tile and the add tile.
        .min_h(TILES_MIN_H)
        .shrink()
        .scroll(ScrollSpec::default())
        .pl(RAIL_TILE_X)
        // The first tile's own space is part of the distance to the top.
        .mt(RAIL_TILES_TOP - TILE_GAP)
        .items_start();
    stack = match tiles_max(nav.window_h, tiles.len(), nav.shown.len() + 1) {
        Some((h, gap)) => {
            let inside = gap.min(RAIL_RING_GAP);
            let stack = stack.shrink_by(0.0).max_h(h + inside);
            stack.pb(inside).mb(gap - inside)
        }
        None => stack.pb(TILES_GAP),
    };
    for (i, tile) in tiles.iter().enumerate() {
        let item = place(&tile.team_id, workspace_tile(tile, i == active, t));
        stack = stack.child(fixed(glides(item)));
    }
    let add = col().pt(TILE_GAP).child(add_tile(can_add, t));
    stack = stack.child(fixed(glides(add)));
    // All above the create and avatar tiles scrolls in a short rail.
    let mut scrolling = col()
        .key("rail-scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .items_start()
        .scroll(ScrollSpec::default())
        .child(stack);
    let fade = Motion::fade(Motion::SHORT, Duration::ZERO);
    for &tab in &nav.shown {
        let item = RailItem::new(tab.label(), glyph(tab), nav.on(tab), RailPress::Tab(tab))
            .badge(nav.count(tab))
            .view(t);
        scrolling = scrolling.child(
            glides(item)
                .transition(Transition::opacity())
                .transition_opacity_motion(fade, fade),
        );
    }
    // Selected while its menu is open or a tab it lists is, and pressable for the latter.
    let hidden_on = nav.hidden.iter().any(|&tab| nav.on(tab));
    let mut more = RailItem::new(
        "More",
        &rail_icons::MORE,
        nav.more_open || hidden_on,
        RailPress::More,
    )
    .badge(nav.hidden.iter().map(|&tab| nav.count(tab)).sum())
    .due((nav.hidden.contains(&RailTab::Later)).then(|| nav.count(RailTab::Later)))
    .opens_menu()
    .current(hidden_on);
    more.pressable = !nav.more_open;
    let scrolling = scrolling.child(glides(more.view(t))).child(spacer());
    col()
        .key("rail")
        .role("navigation")
        .label("Workspaces")
        // One Tab stop: the arrows move in it.
        .focus_group()
        .focus_group_memory(true)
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
    /// The More menu beside the rail's More item (Ctrl+0, Alt+0 off macOS): the tabs hidden
    /// from the rail or folded for its height, then the views that have no item of their own.
    pub(super) fn open_more_menu(&mut self) {
        let open = |kind: ViewKind| move |s: &mut State, _: &mut Tx| s.open_view(kind);
        let nav = Nav::new(self);
        let mut items: Vec<Item> = (nav.hidden.iter())
            .map(|&tab| {
                Item::new(format!("more-{}", tab.id()), tab.label())
                    .icon(glyph(tab).outline)
                    .count(nav.count(tab))
                    .on(open(tab.view()))
            })
            .collect();
        if !items.is_empty() {
            items.push(Item::separator());
        }
        items.extend([
            Item::new("more-unreads", "Unread messages")
                .icon(&icons::UNREADS)
                .on(open(ViewKind::Unreads)),
            Item::new("more-threads", "Threads")
                .icon(&icons::THREADS)
                .on(open(ViewKind::Threads)),
            Item::new("more-browse", "Browse channels")
                .icon(&icons::CHANNELS)
                .on(|s, tx| s.open_browser(tx)),
        ]);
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
    let button = clickable(
        t.on_frame(tile),
        t.hover_rail,
        Some(|s: &mut State| s.open_create_menu()),
    );
    row()
        .w_full()
        .pl(RAIL_TILE_X)
        .pb(z(10.0))
        .child(button.press_on_return())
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
                    .color(t.frame_text)
                    .transition(Transition::none()),
            ),
    };
    let d = avatar::Dot {
        place: avatar::Place::Rail,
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
        .label(rail_self_label(name, me.presence, me.paused))
        .has_popup(rune::HasPopup::Menu)
        // Return on a button goes to the window otherwise.
        .press_on_return()
        .size(RAIL_SELF_SIZE, RAIL_SELF_SIZE)
        .radius(RAIL_TILE_RADIUS)
        .child(tile);
    let button = clickable(
        t.on_frame(tooltip::tip(button, name, Vec::new())),
        t.hover_rail,
        Some(|s: &mut State| s.toggle_profile_menu()),
    );
    row()
        .w_full()
        .pl(RAIL_TILE_X)
        .pb(RAIL_SELF_BOTTOM)
        .child(button)
}

/// The zzz badge at the avatar's bottom right, ringed in the rail colour.
fn paused_badge(t: &Theme) -> El {
    let out = -RAIL_PAUSED_BADGE / 4.0;
    el().key("rail-paused")
        // The avatar's name says it.
        .a11y_hidden()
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
pub(super) fn workspace_tile(tile: &TileData, active: bool, t: &Theme) -> El {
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
                .color(t.frame_text)
                // Gone as the icon lands, as the avatar's initial.
                .transition(Transition::none())
                .a11y_hidden(),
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
    if tile.count > 0 {
        outer = outer.child(count_badge(
            format!("rail-badge-{}", tile.team_id),
            tile.count,
            -RAIL_BADGE_OUT,
            t,
        ));
    } else if tile.unread {
        outer = outer.child(unread_dot(&tile.team_id, t));
    }
    let team = tile.team_id.clone();
    clickable(
        t.on_frame(outer),
        t.hover_rail,
        Some(move |s: &mut State, tx: &mut Tx| s.tile_pressed(&team, tx)),
    )
    .press_on_return()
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
    // The item's name says the count.
    count_pill(key, mentions, t)
        .pin(None, Some(top), Some(-RAIL_BADGE_OUT), None)
        .a11y_hidden()
}

/// The red count of the rail and of a menu's item.
pub(super) fn count_pill(key: String, count: u32, t: &Theme) -> El {
    row()
        .key(key)
        .min_w(RAIL_BADGE_W)
        .h(RAIL_BADGE_H)
        .px(z(3.0))
        .radius(RAIL_BADGE_H / 2.0)
        .fill(t.count_bg)
        .center()
        .child(
            text(count_label(count))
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
    let button = clickable(t.on_frame(tile), t.hover_rail, action);
    if can_add {
        button.press_on_return()
    } else {
        button
    }
}

/// A rail item. The selected item is the current place, so it has nothing to press. The tile is
/// the one button; its caption presses the same for the pointer only.
struct RailItem {
    label: &'static str,
    glyph: &'static Glyph,
    selected: bool,
    /// What a screen reader says is selected: not More for its open menu.
    current: bool,
    pressable: bool,
    press: RailPress,
    /// A red count at the icon's top right; 0 draws none.
    badge: u32,
    /// How much of More's count is reminders due.
    due: u32,
    /// A press opens a menu.
    opens_menu: bool,
}

#[derive(Clone, Copy)]
enum RailPress {
    Tab(RailTab),
    More,
}

impl RailItem {
    fn new(label: &'static str, glyph: &'static Glyph, selected: bool, press: RailPress) -> Self {
        Self {
            label,
            glyph,
            selected,
            current: selected,
            pressable: !selected,
            press,
            badge: 0,
            due: 0,
            opens_menu: false,
        }
    }

    fn badge(mut self, count: u32) -> Self {
        self.badge = count;
        self
    }

    fn due(mut self, due: Option<u32>) -> Self {
        self.due = due.unwrap_or(0);
        self
    }

    fn current(mut self, current: bool) -> Self {
        self.current = current;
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
            current,
            pressable,
            press,
            badge,
            due,
            opens_menu,
        } = self;
        let action = move |s: &mut State, tx: &mut Tx| match press {
            RailPress::Tab(tab) => s.open_view(tab.view()),
            RailPress::More => {
                // The menu gives the focus back here: a click alone leaves none.
                tx.focus("rail-tile-More", false);
                s.open_more_menu();
            }
        };
        let name = match press {
            RailPress::Tab(RailTab::Later) => later_item_label(label, badge),
            RailPress::More => more_item_label(badge, due),
            _ => rail_item_label(label, badge),
        };
        let mut tile = el()
            .key(format!("rail-tile-{label}"))
            .role("button")
            .label(name)
            .a11y_selected(current)
            // A click leaves the focus where a click on the rail does.
            .keyboard_focus_only()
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
            .font(TextStyle::new(RAIL_ITEM_LABEL_FONT, 400.0))
            .color(t.frame_text);
        // Tab enters the rail on the open item.
        tile = tile.focus_selected(current);
        if pressable {
            tile = clickable(t.on_frame(tile), t.hover_rail, Some(action)).press_on_return();
            name = clickable(name, Color::TRANSPARENT, Some(action)).focusable(false);
        } else {
            tile = t.on_frame(tile).focusable(true);
        }
        let name = name.a11y_hidden();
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
    use slack_core::{Settings, shown_tabs};

    fn tiles(n: usize) -> Vec<TileData> {
        (0..n)
            .map(|i| TileData {
                team_id: format!("T{i}"),
                name: format!("Team {i}"),
                label: format!("Team {i}"),
                icon: None,
                unread: false,
                count: 0,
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
                    &Nav {
                        pane: None,
                        side: None,
                        activity_unread: 0,
                        later_due: 0,
                        more_open: false,
                        shown: shown_tabs(&Settings::default()),
                        hidden: Vec::new(),
                        window_h: 600.0,
                    },
                    tile_place,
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
