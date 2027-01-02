//! The sidebar column: workspace name, then the sections and rows `slack-core` ordered; or a
//! side list (DMs, Activity; D21) in their place. The swap is instant.

use super::{
    State, arrange_drag, avatar,
    channel_browser::ADD_CHANNELS_KEY,
    clickable::{clickable, lit},
    fit, icons, profile,
    sidebar_hold::section_fold,
    sidebar_window::{Cursor, section_rows, shown_sections},
    theme::*,
};
use rune::{
    Color, El, Key, KeyEvent, Mods, ScrollSpec, TextStyle, Tx, col, el, icon, row, spacer, text,
};
use slack_core::shortcuts::{self, Action, Platform, WindowAction};
use slack_core::{
    ChannelKind, ChannelRow, SectionKind, Show, SidebarSection, Status, TopItem, TopSlot, ViewKind,
    ViewState, badge_text, composer_key,
    record::{Marker, composer_marker},
};

const PLACEHOLDER_ROWS: usize = 10;

pub(super) const MANAGE_KEY: &str = "sidebar-manage";
pub(super) const MANAGE_MENU: &str = "manage-menu";

/// The glyph column before a row's name (`CHANNEL_TEXT_INSET` less the row's own icon start).
const GLYPH_W: f32 = z(18.0);
/// Twice what the private channel lock is raised by, as a margin under a centred glyph.
const LOCK_LIFT: f32 = 2.0;
const BADGE_H: f32 = z(16.0);
/// The mark of a section with a filter of its own.
const SECTION_FILTER_SIZE: f32 = z(13.0);

pub(super) fn view(s: &State, t: &Theme) -> El {
    if let Some(side) = super::views::side_column(s, t) {
        s.sidebar_window.unmounted();
        return side;
    }
    let content = col()
        .w_full()
        .h_full()
        .fill(t.sidebar_bg)
        .px(SIDEBAR_MARGIN)
        // The header too: the way to "Manage my sidebar" must not fold the rows (D7).
        .on_hover_change(State::sidebar_pointer)
        .child(header(s, t))
        .child(rows(s, t));
    // A side list swaps in and out instantly, as opening a conversation does.
    super::switcher::instant("sidebar", content)
        .w_full()
        .h_full()
}

/// The workspace name with its chevron (opens the workspace menu), "Manage my sidebar" and the
/// compose icon (Cmd+N).
fn header(s: &State, t: &Theme) -> El {
    let v = s.view_state();
    let name = row()
        .key("workspace-header")
        .role("button")
        .label(v.workspace_name.clone())
        .has_popup(rune::HasPopup::Menu)
        .h(WORKSPACE_HEADER_H)
        .center_y()
        .px(WORKSPACE_NAME_INSET - SIDEBAR_MARGIN)
        .gap(z(4.0))
        .radius(SIDEBAR_ROW_RADIUS)
        .child(fit::name(
            v.workspace_name.clone(),
            TextStyle::new(WORKSPACE_NAME_FONT, 700.0),
            t.sidebar_text_unread,
        ))
        .child(icon(&icons::CHEVRON_DOWN_14, WORKSPACE_CHEVRON_SIZE).color(t.sidebar_text_unread));
    // The ring inside: the header is at the card's top edge, which would cut one around it.
    let name = clickable(
        t.sidebar_row(name, false),
        t.hover_sidebar,
        Some(|s: &mut State, tx: &mut Tx| {
            let team = s.view_state().team_id.clone();
            s.tile_pressed(&team, tx)
        }),
    );
    let compose = compose_button(t);
    row()
        .key("sidebar-header")
        .w_full()
        .h(WORKSPACE_HEADER_H)
        .center_y()
        .pr(COMPOSE_PAD_R)
        .child(fit::fit(name))
        .child(spacer())
        .child(manage_button(s, t))
        .child(compose)
}

/// Slack's "Manage my sidebar" (filter and hide muted), with an accent while one of them is on.
fn manage_button(s: &State, t: &Theme) -> El {
    let v = s.view_state();
    let on = v.show != Show::All || v.hide_muted;
    let (color, hover) = if on {
        (t.sidebar_selected_text, Color::TRANSPARENT)
    } else {
        (t.sidebar_text_unread, t.hover_sidebar)
    };
    let button = header_button(MANAGE_KEY, "Manage my sidebar")
        .has_popup(rune::HasPopup::Menu)
        .a11y_selected(on)
        .child(icon(&icons::FILTER_20, COMPOSE_ICON_SIZE).color(color));
    let (button, hover) = if on {
        (button.fill(t.sidebar_selected_bg), hover)
    } else {
        lit(button, s.menu_is_keyed(MANAGE_MENU), hover)
    };
    clickable(
        t.on_sidebar(button),
        hover,
        Some(|s: &mut State| s.open_manage_menu()),
    )
}

/// An icon button of a sidebar header, with its name as the tooltip.
pub(super) fn header_button(key: &str, name: &str) -> El {
    row()
        .key(key.to_string())
        .role("button")
        .label(name.to_string())
        .help(name.to_string())
        .size(COMPOSE_BUTTON, COMPOSE_BUTTON)
        .radius(SIDEBAR_ROW_RADIUS)
        .center()
}

/// The compose icon (Cmd+N) of the sidebar header and of a side list's header.
pub(super) fn compose_button(t: &Theme) -> El {
    let button = header_button("sidebar-compose", "New message")
        .help_keys(shortcuts::keycaps(
            Platform::here(),
            Action::Window(WindowAction::NewMessage),
        ))
        .child(icon(&icons::COMPOSE_20, COMPOSE_ICON_SIZE).color(t.sidebar_text_unread));
    clickable(
        t.on_sidebar(button),
        t.hover_sidebar,
        Some(|s: &mut State, tx: &mut Tx| s.open_new_message(tx)),
    )
}

/// The sections, in their own scroll container so the header stays fixed.
fn rows(s: &State, t: &Theme) -> El {
    let v = s.view_state();
    let list = col()
        .key("sidebar-rows")
        .role("list")
        .label("Conversations")
        .w_full()
        .grow(1.0)
        // One Tab stop: the arrows move in it, from the last row or else the open one.
        .focus_group()
        .focus_group_memory(true)
        .scroll(ScrollSpec::default())
        .on_scroll_offset_state(State::sidebar_scrolled)
        .on_key(State::sidebar_typed);
    if v.sections.is_empty() && v.status == Status::Loading {
        return list.children((0..PLACEHOLDER_ROWS).map(|i| placeholder(i, t)));
    }
    // A section gone from the view stays listed until core next wakes us: only a moving one counts.
    let folding = (s.hold.gone_sections.iter()).any(|g| s.fold_moving(&whole_fold(s, &g.section)));
    if v.sections.is_empty() && !folding && v.status == Status::Ready {
        return list.child(
            row()
                .key("sidebar-empty")
                .w_full()
                .h(SIDEBAR_ROW_H)
                .center_y()
                .pl(CHANNEL_TEXT_INSET - GLYPH_W)
                .child(
                    text("No conversations yet")
                        .font(TextStyle::new(SIDEBAR_FONT, 400.0))
                        .color(t.sidebar_text),
                ),
        );
    }
    list.children(top_group(s, t)).children(sections(s, t))
}

/// The fold of `sec` as a whole.
pub(super) fn whole_fold(s: &State, sec: &SidebarSection) -> String {
    section_fold(s.drawn_as(&sec.id))
}

fn sections(s: &State, t: &Theme) -> Vec<El> {
    let selected = s.selected_row();
    let mut at = Cursor::new(s.view_state(), s.sidebar_window.band());
    (shown_sections(s).into_iter())
        .map(|(sec, there)| {
            let selected = selected.filter(|_| there);
            section(s, sec, selected, there, &mut at, t)
        })
        .collect()
}

/// The fold of the top item named `title`; a slot's own item is named by its label.
fn top_fold(title: &str) -> String {
    format!("top:{title}")
}

/// Where the item of `kind` stands among the slots.
fn top_place(kind: ViewKind) -> Option<usize> {
    let slot = TopSlot::of(kind)?;
    TopSlot::ALL.iter().position(|s| *s == slot)
}

/// The fold of the divider under the top items.
const TOP_RULE: &str = "top:rule";

impl State {
    /// A top item hidden or shown folds, and the divider with the last one.
    pub(super) fn fold_top(&mut self, before: &ViewState, tx: &mut Tx) {
        // Whether `v` draws `slot`; `None` when it has no such item at all.
        let drawn = |v: &ViewState, slot| {
            let is = |i: &TopItem| TopSlot::of(i.kind) == Some(slot);
            let shown = v.top_items.iter().any(is);
            (shown || v.hidden_top_items.iter().any(is)).then_some(shown)
        };
        let after = self.view.clone();
        let mut turned = false;
        for slot in TopSlot::ALL {
            if let (Some(was), Some(now)) = (drawn(before, slot), drawn(&after, slot))
                && was != now
            {
                self.fold_flips(&top_fold(slot.label()), tx);
                turned = true;
            }
        }
        if turned && before.top_items.is_empty() != after.top_items.is_empty() {
            self.fold_flips(TOP_RULE, tx);
        }
    }
}

/// The top items that are not hidden, then the divider; nothing when all are. Each in a fold,
/// and one just hidden stays until its fold has shut.
fn top_group(s: &State, t: &Theme) -> Vec<El> {
    let v = s.view_state();
    let open = v.view.as_ref().map(|d| d.kind);
    let fold = |id: &str, there: bool, content: El| {
        let content = if there { content } else { content.inert() };
        super::switcher::fold(format!("fold-{id}"), there != s.fold_waits(id), content)
    };
    let mut items: Vec<(&TopItem, bool)> = v.top_items.iter().map(|i| (i, true)).collect();
    for gone in &v.hidden_top_items {
        if s.fold_moving(&top_fold(&gone.title)) {
            let after = |(i, _): &(&TopItem, bool)| top_place(i.kind) > top_place(gone.kind);
            let at = items.iter().position(after).unwrap_or(items.len());
            items.insert(at, (gone, false));
        }
    }
    let mut out: Vec<El> = (items.into_iter())
        .map(|(item, there)| {
            let row = top_item(s, item, open == Some(item.kind), t);
            fold(&top_fold(&item.title), there, row)
        })
        .collect();
    let there = !v.top_items.is_empty();
    if there || s.fold_moving(TOP_RULE) {
        let rule = col()
            .key("sidebar-rule")
            .w_full()
            .pt(SIDEBAR_RULE_GAP_ABOVE)
            .pb(SIDEBAR_RULE_GAP_BELOW)
            .px(SIDEBAR_RULE_INSET)
            .child(
                hairline(t.sidebar_text)
                    .w_full()
                    .opacity(SIDEBAR_RULE_OPACITY),
            );
        out.push(fold(TOP_RULE, there, rule));
    }
    out
}

/// The key's name and the glyph of a top item.
pub(super) fn top_look(kind: ViewKind) -> (&'static str, &'static rune::Icon) {
    match kind {
        ViewKind::Unreads => ("unreads", &icons::UNREADS_16),
        ViewKind::Threads => ("threads", &icons::THREADS_16),
        ViewKind::Later(_) => ("later", &icons::BOOKMARK_16),
        ViewKind::Scheduled => ("scheduled", &icons::CLOCK_16),
        ViewKind::Drafts(_) => ("drafts", &icons::PENCIL_16),
        ViewKind::People => ("people", &icons::PEOPLE_16),
        _ => ("view", &icons::HOME_16),
    }
}

/// The item's `count` is the red badge, its `plain` count plain text.
fn top_item(s: &State, item: &TopItem, selected: bool, t: &Theme) -> El {
    let (slug, glyph) = top_look(item.kind);
    // Bold with unread, white on the selection fill while its view is open.
    let kind = item.kind;
    let bold = item.bold && !selected;
    let color = match (selected, bold) {
        (true, _) => t.sidebar_selected_text,
        (false, true) => t.sidebar_text_unread,
        (false, false) => t.sidebar_text,
    };
    let mut line = row()
        .key(format!("top-{slug}"))
        .role("button")
        .a11y_selected(selected)
        .label(slack_core::top_item_label(
            &item.title,
            item.count,
            item.plain,
        ))
        .w_full()
        .h(SIDEBAR_ROW_H)
        .center_y()
        .pl(SIDEBAR_ICON_INSET)
        .pr(z(8.0))
        .radius(SIDEBAR_ROW_RADIUS)
        .child(
            row()
                .w(TOP_TEXT_INSET - SIDEBAR_ICON_INSET)
                .center_y()
                .child(icon(glyph, SIDEBAR_ICON_SIZE).color(color)),
        )
        .child(
            text(item.title.clone())
                .font(TextStyle::new(
                    SIDEBAR_FONT,
                    if bold { 900.0 } else { 400.0 },
                ))
                .color(color)
                .truncate(),
        )
        .child(spacer());
    if item.count > 0 {
        line = line.child(count_badge(item.count, t).a11y_hidden());
    }
    if item.plain > 0 {
        line = line.child(
            text(item.plain.to_string())
                .key(format!("top-{slug}-count"))
                .font(TextStyle::new(SIDEBAR_FONT, 400.0))
                .color(color)
                .a11y_hidden(),
        );
    }
    let (line, hover) = if selected {
        (line.fill(t.sidebar_selected_bg), Color::TRANSPARENT)
    } else {
        lit(line, s.menu_target() == Some(slug), t.hover_sidebar)
    };
    let item = clickable(
        t.sidebar_row(line, selected),
        hover,
        Some(move |s: &mut State, tx: &mut Tx| match kind {
            ViewKind::People => s.open_people(tx),
            _ => s.open_view(kind),
        }),
    )
    .press_on_return()
    .on_secondary_press(move |s: &mut State, p, tx: &mut Tx| {
        s.open_top_menu(kind, (p.x, p.y), tx.by_keys())
    });
    // F6 and Tab enter the sidebar on the selected row.
    if selected {
        opens_on(s, item.landmark_entry().focus_selected(true))
    } else {
        item
    }
}

/// The selected row, which the list shown over the messages opens on.
pub(super) fn opens_on(s: &State, row: El) -> El {
    if s.list_over.is_none() {
        return row;
    }
    row.autofocus()
}

fn count_badge(count: u32, t: &Theme) -> El {
    row()
        .h(BADGE_H)
        .min_w(BADGE_H)
        .px(z(5.0))
        .radius(BADGE_H / 2.0)
        .fill(t.count_bg)
        .center()
        .child(
            text(badge_text(count))
                .font(TextStyle::new(z(10.0), 700.0))
                .color(t.count_text),
        )
}

fn placeholder(i: usize, t: &Theme) -> El {
    row()
        .key(format!("sidebar-placeholder-{i}"))
        .w_full()
        .h(SIDEBAR_ROW_H)
        .center_y()
        .pl(CHANNEL_TEXT_INSET - GLYPH_W)
        .child(
            el().w(z(60.0 + 20.0 * (i % 4) as f32))
                .h(z(9.0))
                .radius(z(4.0))
                .fill(t.badge_bg)
                .opacity(0.3),
        )
}

/// A section in a fold of its own, shut once it is not `there` in the view.
fn section(
    s: &State,
    sec: &SidebarSection,
    selected: Option<&str>,
    there: bool,
    at: &mut Cursor,
    t: &Theme,
) -> El {
    // Section ids repeat between workspaces: a switch must not ease one into the other's.
    let team = &s.view_state().team_id;
    let id = s.drawn_as(&sec.id);
    let content = col()
        .key(format!("section-{team}-{id}"))
        .role("group")
        .label(sec.title.clone())
        .w_full()
        .child(arrange_drag::header_source(
            s,
            sec,
            section_header(s, sec, t),
        ))
        .child(
            col()
                .key(format!("section-rows-{id}"))
                .w_full()
                .children(section_rows(s, sec, selected, at, t)),
        );
    // Out of reach from the start, also while the fold waits to turn.
    let content = if there { content } else { content.inert() };
    let fold = super::switcher::fold(
        format!("fold-section-{team}-{id}"),
        there != s.fold_waits(&whole_fold(s, sec)),
        content,
    );
    arrange_drag::section_item(s, &sec.id, there, fold, t)
}

/// "+ Add channels": opens the menu with Create a new channel and Browse channels.
pub(super) fn add_channels_row(s: &State, t: &Theme) -> El {
    let line = row()
        .key(ADD_CHANNELS_KEY)
        .role("button")
        .label("Add channels")
        .has_popup(rune::HasPopup::Menu)
        .w_full()
        .h(SIDEBAR_ROW_H)
        .center_y()
        .pl(CHANNEL_TEXT_INSET - GLYPH_W)
        .pr(z(8.0))
        .radius(SIDEBAR_ROW_RADIUS)
        .child(glyph_slot(
            icon(&icons::PLUS_14, z(11.0)).color(t.sidebar_text),
        ))
        .child(
            text("Add channels")
                .font(TextStyle::new(SIDEBAR_FONT, 400.0))
                .color(t.sidebar_text)
                .truncate(),
        );
    let open = s.menu_target() == Some(ADD_CHANNELS_KEY);
    let (line, hover) = lit(line, open, t.hover_sidebar);
    clickable(
        t.sidebar_row(line, false),
        hover,
        Some(|s: &mut State| s.open_add_channels_menu()),
    )
    .press_on_return()
}

/// Chevron and title. Click collapses or expands, Option-click does it for every section,
/// right-click opens the header menu.
pub(super) fn section_header(s: &State, sec: &SidebarSection, t: &Theme) -> El {
    if sec.kind == SectionKind::Vip {
        return fixed_header(sec, t);
    }
    let (id, collapsed) = (sec.id.clone(), sec.collapsed);
    let glyph = match sec.kind {
        SectionKind::Starred => &icons::STAR_16,
        SectionKind::Channels => &icons::CHANNELS_16,
        SectionKind::DirectMessages => &icons::DMS_16,
        SectionKind::Vip | SectionKind::Custom | SectionKind::Apps | SectionKind::Other => {
            &icons::FOLDER_16
        }
    };
    // The section's icon at rest, the caret on hover (and while its menu is open).
    let menu_open = s.menu_target() == Some(sec.id.as_str());
    // During a drag no caret: nothing folds, and the preview draws both halves of the swap.
    let dragging = s.arrange.dragging();
    let (rest, hover) = match (menu_open, dragging) {
        (_, true) => (1.0, 1.0),
        (true, false) => (0.0, 1.0),
        (false, false) => (1.0, 0.0),
    };
    // Its own filter, not the sidebar's: that one shows on the Manage button.
    let filter = match sec.show {
        Some(Show::Unreads) => Some("unreads only"),
        Some(Show::Mentions) => Some("mentions only"),
        Some(Show::Active) => Some("active only"),
        Some(Show::All) | None => None,
    };
    let label = match filter {
        Some(f) => format!("{}, {f}", sec.title),
        None => sec.title.clone(),
    };
    let folds = s.fold_waits(s.drawn_as(&sec.id));
    let line = row()
        .hover_group_pointer()
        .key(format!("section-header-{}", sec.id))
        .role("button")
        .label(label)
        .expanded(!collapsed)
        .w_full()
        .h(SECTION_HEADER_H)
        .mt(SECTION_HEADER_GAP)
        .center_y()
        .pl(SIDEBAR_ICON_INSET)
        .radius(SIDEBAR_ROW_RADIUS)
        .child(
            row()
                .w(TOP_TEXT_INSET - SIDEBAR_ICON_INSET)
                .center_y()
                .child(
                    super::section_menus::section_icon(s, sec, glyph, t).group_opacity(rest, hover),
                )
                .child(
                    super::switcher::caret(SIDEBAR_ICON_SIZE, collapsed != folds)
                        .absolute(0.0, 0.0)
                        .color(t.sidebar_text)
                        .group_opacity(hover, rest)
                        .opacity(if dragging { 0.0 } else { 1.0 }),
                ),
        )
        .child(fit::name(
            sec.title.clone(),
            TextStyle::new(SIDEBAR_FONT, 400.0),
            t.sidebar_text,
        ))
        .children(filter.map(|_| {
            icon(&icons::FILTER_16, SECTION_FILTER_SIZE)
                .key(format!("section-filtered-{}", sec.id))
                .color(t.sidebar_text)
                .ml(z(6.0))
        }))
        .child(spacer())
        .child(find_button(sec, menu_open && !dragging, t));
    let (line, hover) = lit(line, menu_open, t.hover_sidebar);
    let press_id = id.clone();
    let menu_id = id.clone();
    let arrow_id = id.clone();
    clickable(
        t.sidebar_row(line, false),
        hover,
        Some(move |s: &mut State| s.toggle_section(&press_id, collapsed)),
    )
    .press_on_return()
    .on_press_with(Mods::ALT, move |s: &mut State| {
        s.set_all_collapsed(!collapsed)
    })
    .on_secondary_press(move |s: &mut State, p, tx: &mut Tx| {
        s.open_header_menu(&menu_id, (p.x, p.y), tx.by_keys())
    })
    // Left folds and Right unfolds, as in a tree.
    .on_key(move |s: &mut State, ev: &KeyEvent, _: &mut Tx| {
        let fold = match ev.key {
            Key::Left => true,
            Key::Right => false,
            _ => return false,
        };
        if ev.mods != Mods::NONE {
            return false;
        }
        if fold != collapsed {
            s.toggle_section(&arrow_id, collapsed);
        }
        true
    })
}

/// The header's magnifier, under the pointer and while its menu is open. The keys reach the
/// same through that menu, so it takes no stop in the column's arrows.
fn find_button(sec: &SidebarSection, shown: bool, t: &Theme) -> El {
    let id = sec.id.clone();
    let button = row()
        .key(format!("section-find-{}", sec.id))
        .role("button")
        .label(format!("Find in {}", sec.title))
        .help("Find in section")
        .size(SECTION_HEADER_H, SECTION_HEADER_H)
        .min_w(SECTION_HEADER_H)
        .radius(SIDEBAR_ROW_RADIUS)
        .center()
        .child(icon(&icons::SEARCH_16, SECTION_FILTER_SIZE).color(t.sidebar_text))
        .group_opacity(if shown { 1.0 } else { 0.0 }, 1.0);
    // A header lit by its menu already has the hover fill: a second layer would darken it.
    let hover = if shown {
        Color::TRANSPARENT
    } else {
        t.hover_sidebar
    };
    clickable(
        button,
        hover,
        Some(move |s: &mut State, tx: &mut Tx| s.open_section_find(&id, tx)),
    )
    .focusable(false)
}

/// The header of "VIP unreads": no fold, menu or press, so no control at all.
fn fixed_header(sec: &SidebarSection, t: &Theme) -> El {
    row()
        .key(format!("section-header-{}", sec.id))
        .role("heading")
        .label(sec.title.clone())
        .w_full()
        .h(SECTION_HEADER_H)
        .mt(SECTION_HEADER_GAP)
        .center_y()
        .pl(SIDEBAR_ICON_INSET)
        .child(
            row()
                .w(TOP_TEXT_INSET - SIDEBAR_ICON_INSET)
                .center_y()
                .child(icon(&icons::STAR_FILLED_16, SIDEBAR_ICON_SIZE).color(t.sidebar_text)),
        )
        .child(fit::name(
            sec.title.clone(),
            TextStyle::new(SIDEBAR_FONT, 400.0),
            t.sidebar_text,
        ))
}

/// The glyph column before a channel's name: one fixed width, the glyph (`#` or lock) centred in
/// it, so names start at the same x and the two glyphs sit on one centre.
fn glyph_slot(glyph: El) -> El {
    row().w(GLYPH_W).min_w(GLYPH_W).center().child(glyph)
}

pub(super) fn channel_row(s: &State, r: &ChannelRow, selected: bool, t: &Theme) -> El {
    let color = match (selected, r.unread) {
        (true, _) => t.sidebar_selected_text,
        (false, true) => t.sidebar_text_unread,
        (false, false) => t.sidebar_text,
    };
    let weight = if r.unread { 900.0 } else { 400.0 };
    let glyph_size = z(13.0);
    // A muted row's `#` and name are dimmed (not its avatar) until it is hovered or its menu is
    // open; a selected row keeps its white.
    let dimmed = r.muted && !selected && s.menu_target() != Some(r.id.as_str());
    let dim = |e: El| {
        if dimmed {
            e.group_opacity(t.muted_opacity, 1.0)
        } else {
            e
        }
    };
    let glyph = match r.kind {
        ChannelKind::Channel => dim(text("#")
            .font(TextStyle::new(SIDEBAR_FONT, weight))
            .color(color)),
        // The lock's weight is low in its box: raised to sit on the row like the "#".
        ChannelKind::PrivateChannel => {
            dim(icon(&icons::LOCK_16, glyph_size).color(color)).mb(LOCK_LIFT)
        }
        ChannelKind::Im | ChannelKind::Mpim => {
            let label = r.tile_label();
            let colors = if selected {
                (t.sidebar_selected_text, t.selected_tile)
            } else {
                (t.badge_text, t.badge_bg)
            };
            let tile = avatar::tile(
                s,
                r.avatar.as_ref(),
                label,
                glyph_size,
                z(3.0),
                z(9.0),
                colors,
            );
            let behind = if selected {
                t.sidebar_selected_bg
            } else {
                t.sidebar_bg
            };
            let d = avatar::Dot {
                place: avatar::Place::Nav,
                size: PRESENCE_DOT,
                ring: 0.0,
                ring_color: behind,
                away_ink: color,
            };
            let d = d.on_blue(selected, r.presence, t.selected_cut);
            avatar::with_presence(&r.id, tile, glyph_size, r.presence, d, t)
        }
    };
    // `#` and the lock share one centred slot; avatars keep the slot's left edge.
    let slot = match r.kind {
        ChannelKind::Channel | ChannelKind::PrivateChannel => glyph_slot(glyph),
        ChannelKind::Im | ChannelKind::Mpim => row().w(GLYPH_W).center_y().child(glyph),
    };
    let id = r.id.clone();
    let recording = s.recording_unsent(&composer_key(&r.id, None));
    let mut line = row()
        .key(r.id.clone())
        .role("button")
        .label(r.spoken_label(recording))
        .a11y_selected(selected)
        .w_full()
        .h(SIDEBAR_ROW_H)
        .center_y()
        .pl(CHANNEL_TEXT_INSET - GLYPH_W)
        .pr(z(8.0))
        .radius(SIDEBAR_ROW_RADIUS)
        .child(slot.a11y_hidden())
        .child(dim(text(r.name.clone())
            .font(TextStyle::new(SIDEBAR_FONT, weight))
            .color(color)
            .truncate()))
        .children(
            r.status
                .as_ref()
                .map(|c| {
                    // An emoji with no picture draws its name in the body colour.
                    let t = Theme {
                        text_body: color,
                        ..*t
                    };
                    profile::name_chip(s, c, format!("status-{}", r.id), &t).ml(z(3.2))
                })
                .map(El::a11y_hidden),
        )
        .child(spacer());
    if dimmed {
        line = line.hover_group();
    }
    // A row whose context menu is open keeps its hover fill.
    let (line, hover) = if selected {
        (line.fill(t.sidebar_selected_bg), Color::TRANSPARENT)
    } else {
        lit(
            line,
            s.menu_target() == Some(r.id.as_str()),
            t.hover_sidebar,
        )
    };
    let line = t.sidebar_row(line, selected);
    let line = clickable(line, hover, Some(move |s: &mut State| s.sidebar_open(&id)));
    let mut line = conversation_row(line.press_on_return(), &r.id);
    // F6 and Tab enter the sidebar on the selected row.
    if selected {
        line = opens_on(s, line.landmark_entry().focus_selected(true));
    }
    // Slack's pencil at the right of the row, or the microphone.
    let marker = composer_marker(r.mentions, r.has_draft, recording).map(|m| match m {
        Marker::Draft => (&icons::PENCIL_16, "draft"),
        Marker::Recording => (&icons::MIC_16, "recording"),
    });
    if let Some((glyph, name)) = marker {
        line = line.child(
            icon(glyph, glyph_size)
                .key(format!("{name}-{}", r.id))
                .color(color),
        );
    }
    if r.mentions > 0 {
        line = line.child(count_badge(r.mentions, t).a11y_hidden());
    }
    line
}

/// What a row of conversation `id` does beside opening it: Cmd or Ctrl click opens it in a window
/// of its own, a secondary press its menu.
pub(super) fn conversation_row(line: El, id: &str) -> El {
    let (menu_id, window_id) = (id.to_string(), id.to_string());
    line.on_press_with(
        super::keys::NEW_WINDOW_CLICK,
        move |s: &mut State, tx: &mut Tx| s.open_in_window(&window_id, tx),
    )
    .on_secondary_press(move |s: &mut State, p, tx: &mut Tx| {
        s.open_row_menu(&menu_id, (p.x, p.y), tx.by_keys())
    })
}
