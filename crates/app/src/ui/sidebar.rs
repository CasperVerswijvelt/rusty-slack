//! The sidebar column: workspace name, then the sections and rows `slack-core` ordered; or a
//! side list (DMs, Activity; D21) in their place. The swap is instant.

use super::{
    State, avatar, channel_browser::ADD_CHANNELS_KEY, clickable::clickable, fit, folds::row_fold,
    icons, profile, theme::*, tooltip,
};
use rune::{Color, El, Mods, ScrollSpec, TextStyle, Tx, col, el, icon, row, spacer, text};
use slack_core::{
    ChannelKind, ChannelRow, SectionKind, SidebarSection, Status, TopItem, ViewKind, ViewState,
    badge_text,
};

const PLACEHOLDER_ROWS: usize = 10;

/// The glyph column before a row's name (`CHANNEL_TEXT_INSET` less the row's own icon start).
const GLYPH_W: f32 = z(18.0);
const BADGE_H: f32 = z(16.0);

pub(super) fn view(s: &State, t: &Theme) -> El {
    if let Some(side) = super::views::side_column(s, t) {
        return side;
    }
    let content = col()
        .w_full()
        .h_full()
        .fill(t.sidebar_bg)
        .px(SIDEBAR_MARGIN)
        .child(header(s, t))
        .child(rows(s, t));
    // A side list swaps in and out instantly, as opening a conversation does.
    super::switcher::instant("sidebar", content)
        .w_full()
        .h_full()
}

/// The workspace name with its chevron (opens the workspace menu) and the compose icon (Cmd+N).
fn header(s: &State, t: &Theme) -> El {
    let v = s.view_state();
    let name = row()
        .key("workspace-header")
        .role("button")
        .label(v.workspace_name.clone())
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
        .child(icon(&icons::CHEVRON_DOWN, WORKSPACE_CHEVRON_SIZE).color(t.sidebar_text_unread));
    let name = clickable(
        name,
        t.hover_sidebar,
        Some(|s: &mut State, tx: &mut Tx| {
            let active = s.active;
            s.tile_pressed(active, tx)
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
        .child(compose)
}

/// The compose icon (Cmd+N) of the sidebar header and of a side list's header.
pub(super) fn compose_button(t: &Theme) -> El {
    clickable(
        row()
            .key("sidebar-compose")
            .role("button")
            .label("New message")
            .help("New message")
            .help_keys(tooltip::keycaps("⌘N"))
            .size(
                COMPOSE_ICON_SIZE + 2.0 * ICON_BUTTON_PAD,
                COMPOSE_ICON_SIZE + 2.0 * ICON_BUTTON_PAD,
            )
            .radius(SIDEBAR_ROW_RADIUS)
            .center()
            .child(icon(&icons::COMPOSE, COMPOSE_ICON_SIZE).color(t.sidebar_text_unread)),
        t.hover_sidebar,
        Some(|s: &mut State, tx: &mut Tx| s.open_new_message(tx)),
    )
}

/// The sections, in their own scroll container so the header stays fixed.
fn rows(s: &State, t: &Theme) -> El {
    let v = s.view_state();
    let list = col()
        .key("sidebar-rows")
        .w_full()
        .grow(1.0)
        .scroll(ScrollSpec::default());
    if v.sections.is_empty() && v.status == Status::Loading {
        return list.children((0..PLACEHOLDER_ROWS).map(|i| placeholder(i, t)));
    }
    if v.sections.is_empty() && v.status == Status::Ready {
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
    let selected = s.selected_row();
    list.children(top_group(s, t))
        .children(v.sections.iter().map(|sec| section(s, sec, selected, t)))
}

/// Unread messages, Threads and Later, then the divider.
fn top_group(s: &State, t: &Theme) -> Vec<El> {
    let v = s.view_state();
    let items = &v.top_items;
    if items.is_empty() {
        return Vec::new();
    }
    let shown = v.view.as_ref().map(|d| d.kind);
    let mut out: Vec<El> = items
        .iter()
        .map(|i| top_item(i, shown == Some(i.kind), t))
        .collect();
    out.push(
        col()
            .key("sidebar-rule")
            .w_full()
            .pt(SIDEBAR_RULE_GAP_ABOVE)
            .pb(SIDEBAR_RULE_GAP_BELOW)
            .px(SIDEBAR_RULE_INSET)
            .child(
                col()
                    .w_full()
                    .h(HAIRLINE)
                    .fill(t.sidebar_text)
                    .opacity(SIDEBAR_RULE_OPACITY),
            ),
    );
    out
}

/// The item's `count` is the red badge, its `plain` count plain text.
fn top_item(item: &TopItem, selected: bool, t: &Theme) -> El {
    let (slug, glyph) = match item.kind {
        ViewKind::Unreads => ("unreads", &icons::UNREADS),
        ViewKind::Threads => ("threads", &icons::THREADS),
        ViewKind::Later => ("later", &icons::BOOKMARK),
        ViewKind::Scheduled => ("scheduled", &icons::CLOCK),
        _ => ("view", &icons::HOME),
    };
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
        .label(item.title.clone())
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
        line = line.child(count_badge(item.count, t));
    }
    if item.plain > 0 {
        line = line.child(
            text(item.plain.to_string())
                .key("top-scheduled-count")
                .font(TextStyle::new(SIDEBAR_FONT, 400.0))
                .color(color),
        );
    }
    let hover = if selected {
        line = line.fill(t.sidebar_selected_bg);
        Color::TRANSPARENT
    } else {
        t.hover_sidebar
    };
    let item = clickable(line, hover, Some(move |s: &mut State| s.open_view(kind)));
    // F6 enters the sidebar on the selected row.
    if selected {
        item.landmark_entry()
    } else {
        item
    }
}

fn count_badge(count: u32, t: &Theme) -> El {
    row()
        .h(BADGE_H)
        .min_w(BADGE_H)
        .px(z(5.0))
        .radius(BADGE_H / 2.0)
        .fill(t.danger)
        .center()
        .child(
            text(badge_text(count))
                .font(TextStyle::new(z(10.0), 700.0))
                .color(t.sidebar_selected_text),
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

fn section(s: &State, sec: &SidebarSection, selected: Option<&str>, t: &Theme) -> El {
    // Section ids repeat between workspaces: a switch must not ease one into the other's.
    col()
        .key(format!("section-{}-{}", s.view_state().team_id, sec.id))
        .w_full()
        .child(section_header(s, sec, t))
        .child(
            col()
                .key(format!("section-rows-{}", sec.id))
                .w_full()
                .children(section_rows(s, sec, selected, t)),
        )
}

/// Each row with the run it sits in: the rows `in_run` says share a fold, named after the first.
/// `None`: the row has a fold of its own.
fn folds(
    sec: &SidebarSection,
    in_run: impl Fn(&ChannelRow) -> bool,
) -> impl Iterator<Item = (&ChannelRow, Option<&str>)> {
    let mut first = None;
    sec.rows.iter().map(move |r| {
        if in_run(r) {
            first.get_or_insert(r.id.as_str());
        } else {
            first = None;
        }
        (r, first)
    })
}

/// The section's rows in their folds. The folds are there while the section is open or shut too:
/// only one already in the tree can ease. A shut one that has closed is empty. A row that starts
/// or stops being kept in a shut section eases in its own. Rows that a collapse hides are in
/// runs; one it keeps, and one on the move, is on its own. While the section folds, the runs stay
/// as they were when it turned (`State::hold_runs`), so none splits under the rows below.
fn section_rows(s: &State, sec: &SidebarSection, selected: Option<&str>, t: &Theme) -> Vec<El> {
    let open = s.view_state().selected.as_deref();
    let shown = !sec.collapsed || s.fold_moving(&sec.id);
    let mut out = Vec::new();
    let mut run = Vec::new();
    let mut run_of = None;
    let close = |run: &mut Vec<El>, first: Option<&str>, out: &mut Vec<El>| {
        let key = format!("fold-{}-{}", sec.id, first.unwrap_or("add"));
        let rows = col().w_full().children(std::mem::take(run));
        out.push(super::switcher::fold(key, !sec.collapsed, rows));
    };
    let moving = |row: &str| !s.folding.is_empty() && s.fold_moving(&row_fold(&sec.id, row));
    let in_run = |r: &ChannelRow| match s.kept_apart.get(&sec.id) {
        Some(apart) => !apart.contains(&r.id),
        None => slack_core::hidden_when_collapsed(r, open) && !moving(&r.id),
    };
    for (r, fold) in folds(sec, in_run) {
        if fold != run_of {
            if run_of.is_some() {
                close(&mut run, run_of, &mut out);
            }
            run_of = fold;
        }
        let line = || channel_row(s, r, selected == Some(r.id.as_str()), t);
        match fold {
            None => {
                let kept = !slack_core::hidden_when_collapsed(r, open);
                let waits = s.fold_waits(&row_fold(&sec.id, &r.id));
                out.push(super::switcher::fold(
                    format!("fold-row-{}-{}", sec.id, r.id),
                    !sec.collapsed || kept != waits,
                    col().w_full().child(line()),
                ));
            }
            Some(_) if shown => run.push(line()),
            Some(_) => {}
        }
    }
    // Slack ends the Channels section with its "Add channels" row, which folds too.
    let adds = sec.kind == SectionKind::Channels;
    if adds && shown {
        run.push(add_channels_row(s, t));
    }
    if adds || run_of.is_some() {
        close(&mut run, run_of, &mut out);
    }
    out
}

/// A row that moves into, out of or between folds is a new element to Rune, which would drop
/// the keyboard focus on it: asks for the focus again.
pub(super) fn keep_focus(before: &ViewState, after: &ViewState, tx: &mut Tx) {
    let Some(id) = tx.focused().map(str::to_string) else {
        return;
    };
    let place = |v: &ViewState| {
        v.sections.iter().find_map(|sec| {
            let open = v.selected.as_deref();
            let mut rows = folds(sec, |r| slack_core::hidden_when_collapsed(r, open));
            let (_, fold) = rows.find(|(r, _)| r.id == id)?;
            Some((sec.id.clone(), fold.map(str::to_string)))
        })
    };
    if let (Some(a), Some(b)) = (place(before), place(after))
        && a != b
    {
        tx.focus(id, tx.focus_visible());
    }
}

/// "+ Add channels": opens the menu with Create a new channel and Browse channels.
fn add_channels_row(s: &State, t: &Theme) -> El {
    let mut line = row()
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
        .child(
            row()
                .w(GLYPH_W)
                .center_y()
                .pl(z(1.5))
                .child(icon(&icons::PLUS, z(11.0)).color(t.sidebar_text)),
        )
        .child(
            text("Add channels")
                .font(TextStyle::new(SIDEBAR_FONT, 400.0))
                .color(t.sidebar_text)
                .truncate(),
        );
    if s.menu_target() == Some(ADD_CHANNELS_KEY) {
        line = line.fill(t.hover_sidebar);
    }
    clickable(
        line,
        t.hover_sidebar,
        Some(|s: &mut State| s.open_add_channels_menu()),
    )
}

/// Chevron and title. Click collapses or expands, Option-click does it for every section,
/// right-click opens the header menu.
fn section_header(s: &State, sec: &SidebarSection, t: &Theme) -> El {
    let (id, collapsed) = (sec.id.clone(), sec.collapsed);
    let glyph = match sec.kind {
        SectionKind::Starred => &icons::STAR,
        SectionKind::Channels => &icons::CHANNELS,
        SectionKind::DirectMessages => &icons::DMS,
        SectionKind::Custom | SectionKind::Apps | SectionKind::Other => &icons::FOLDER,
    };
    // The section's icon at rest, the caret on hover (and while its menu is open).
    let menu_open = s.menu_target() == Some(sec.id.as_str());
    let (rest, hover) = if menu_open { (0.0, 1.0) } else { (1.0, 0.0) };
    let mut line = row()
        .hover_group_pointer()
        .key(format!("section-header-{}", sec.id))
        .role("button")
        .label(sec.title.clone())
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
                    icon(glyph, SIDEBAR_ICON_SIZE)
                        .color(t.sidebar_text)
                        .group_opacity(rest, hover),
                )
                .child(
                    super::switcher::caret(SIDEBAR_ICON_SIZE, collapsed)
                        .absolute(0.0, 0.0)
                        .color(t.sidebar_text)
                        .group_opacity(hover, rest),
                ),
        )
        .child(fit::name(
            sec.title.clone(),
            TextStyle::new(SIDEBAR_FONT, 400.0),
            t.sidebar_text,
        ));
    if menu_open {
        line = line.fill(t.hover_sidebar);
    }
    let press_id = id.clone();
    let menu_id = id.clone();
    clickable(
        line,
        t.hover_sidebar,
        Some(move |s: &mut State| s.toggle_section(&press_id, collapsed)),
    )
    .on_press_with(Mods::ALT, move |s: &mut State| {
        s.set_all_collapsed(!collapsed)
    })
    .on_secondary_press(move |s: &mut State, p, _: &mut Tx| {
        s.open_header_menu(&menu_id, (p.x, p.y))
    })
}

/// The glyph column before a channel's name: one fixed width, the glyph (`#` or lock) centred in
/// it, so names start at the same x and the two glyphs sit on one centre.
fn glyph_slot(glyph: El) -> El {
    row().w(GLYPH_W).min_w(GLYPH_W).center().child(glyph)
}

fn channel_row(s: &State, r: &ChannelRow, selected: bool, t: &Theme) -> El {
    let color = match (selected, r.unread) {
        (true, _) => t.sidebar_selected_text,
        (false, true) => t.sidebar_text_unread,
        (false, false) => t.sidebar_text,
    };
    let weight = if r.unread { 900.0 } else { 400.0 };
    let glyph_size = z(13.0);
    // A muted row's text is dimmed (not its avatar); a selected row keeps its white.
    let dim = if r.muted && !selected {
        MUTED_OPACITY
    } else {
        1.0
    };
    let glyph = match r.kind {
        ChannelKind::Channel => text("#")
            .font(TextStyle::new(SIDEBAR_FONT, weight))
            .color(color)
            .opacity(dim),
        ChannelKind::PrivateChannel => icon(&icons::LOCK, glyph_size).color(color).opacity(dim),
        ChannelKind::Im | ChannelKind::Mpim => {
            let label = r.tile_label();
            let colors = if selected {
                (t.sidebar_selected_text, t.rail_selected_tile)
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
                size: PRESENCE_DOT,
                ring: 0.0,
                ring_color: behind,
                away_ink: color,
            };
            avatar::with_presence(&r.id, tile, glyph_size, r.presence, d, t)
        }
    };
    // `#` and the lock share one centred slot; avatars keep the slot's left edge.
    let slot = match r.kind {
        ChannelKind::Channel | ChannelKind::PrivateChannel => glyph_slot(glyph),
        ChannelKind::Im | ChannelKind::Mpim => row().w(GLYPH_W).center_y().child(glyph),
    };
    let id = r.id.clone();
    let mut line = row()
        .key(r.id.clone())
        .role("button")
        .label(r.a11y_label.clone())
        .a11y_selected(selected)
        .w_full()
        .h(SIDEBAR_ROW_H)
        .center_y()
        .pl(CHANNEL_TEXT_INSET - GLYPH_W)
        .pr(z(8.0))
        .radius(SIDEBAR_ROW_RADIUS)
        .child(slot)
        .child(
            text(r.name.clone())
                .font(TextStyle::new(SIDEBAR_FONT, weight))
                .color(color)
                .opacity(dim)
                .truncate(),
        )
        .children(
            r.status
                .as_ref()
                .map(|e| profile::status_chip(s, e, format!("status-{}", r.id), t).ml(z(3.2))),
        )
        .child(spacer());
    // A row whose context menu is open keeps its hover fill.
    let hover = if selected {
        line = line.fill(t.sidebar_selected_bg);
        Color::TRANSPARENT
    } else {
        if s.menu_target() == Some(r.id.as_str()) {
            line = line.fill(t.hover_sidebar);
        }
        t.hover_sidebar
    };
    let menu_id = id.clone();
    line = clickable(line, hover, Some(move |s: &mut State| s.open_channel(&id)))
        .on_secondary_press(move |s: &mut State, p, _: &mut Tx| {
            s.open_row_menu(&menu_id, (p.x, p.y))
        });
    // F6 enters the sidebar on the selected row.
    if selected {
        line = line.landmark_entry();
    }
    if r.mentions == 0 && r.has_draft {
        // Slack's pencil at the right of the row; a badge takes its place.
        line = line.child(
            icon(&icons::PENCIL, glyph_size)
                .key(format!("draft-{}", r.id))
                .color(color),
        );
    }
    if r.mentions > 0 {
        line = line.child(count_badge(r.mentions, t));
    }
    line
}
