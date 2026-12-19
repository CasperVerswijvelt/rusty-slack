//! The sidebar: workspace name, then the sections and rows `slack-core` ordered.

use super::{State, avatar, clickable::clickable, icons, theme::*};
use rune::{Color, El, ScrollSpec, TextStyle, col, el, icon, row, spacer, text};
use slack_core::{ChannelKind, ChannelRow, SidebarSection, Status, badge_text};

const PLACEHOLDER_ROWS: usize = 10;

/// The glyph column before a row's name (`CHANNEL_TEXT_INSET` less the row's own icon start).
const GLYPH_W: f32 = z(18.0);
const BADGE_H: f32 = z(16.0);

pub(super) fn view(s: &State, t: &Theme) -> El {
    let v = s.view_state();
    col()
        .key("sidebar")
        .w_full()
        .h_full()
        .fill(t.sidebar_bg)
        .px(SIDEBAR_MARGIN)
        .child(
            row()
                .key("workspace-header")
                .w_full()
                .h(WORKSPACE_HEADER_H)
                .center_y()
                .pl(WORKSPACE_NAME_INSET - SIDEBAR_MARGIN)
                .child(
                    text(v.workspace_name.clone())
                        .font(TextStyle::new(WORKSPACE_NAME_FONT, 700.0))
                        .color(t.sidebar_text_unread),
                ),
        )
        .child(rows(s, t))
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
    list.children(
        v.sections
            .iter()
            .map(|sec| section(s, sec, v.selected.as_deref(), t)),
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
    col()
        .key(format!("section-{}", sec.title))
        .w_full()
        .child(
            row()
                .w_full()
                .h(SECTION_HEADER_H)
                .mt(SECTION_HEADER_GAP)
                .center_y()
                .pl(CHANNEL_TEXT_INSET - GLYPH_W)
                .child(
                    text(sec.title.clone())
                        .font(TextStyle::new(SIDEBAR_FONT, 400.0))
                        .color(t.sidebar_text),
                ),
        )
        .children(
            sec.rows
                .iter()
                .map(|r| channel_row(s, r, selected == Some(r.id.as_str()), t)),
        )
}

fn channel_row(s: &State, r: &ChannelRow, selected: bool, t: &Theme) -> El {
    let color = match (selected, r.unread) {
        (true, _) => t.sidebar_selected_text,
        (false, true) => t.sidebar_text_unread,
        (false, false) => t.sidebar_text,
    };
    let glyph_size = z(13.0);
    // A muted row's text is dimmed (not its avatar); a selected row keeps its white.
    let dim = if r.muted && !selected {
        MUTED_OPACITY
    } else {
        1.0
    };
    let glyph = match r.kind {
        ChannelKind::Channel => text("#")
            .font(TextStyle::new(SIDEBAR_FONT, 400.0))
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
                ring: PRESENCE_RING,
                ring_color: behind,
                away_ink: color,
            };
            avatar::with_presence(&r.id, tile, glyph_size, r.presence, d, t)
        }
    };
    let id = r.id.clone();
    let mut line = row()
        .key(r.id.clone())
        .role("button")
        .w_full()
        .h(SIDEBAR_ROW_H)
        .center_y()
        .pl(CHANNEL_TEXT_INSET - GLYPH_W)
        .pr(z(8.0))
        .radius(SIDEBAR_ROW_RADIUS)
        .child(row().w(GLYPH_W).center_y().child(glyph))
        .child(
            text(r.name.clone())
                .font(TextStyle::new(
                    SIDEBAR_FONT,
                    if r.unread { 700.0 } else { 400.0 },
                ))
                .color(color)
                .opacity(dim)
                .truncate(),
        )
        .child(spacer());
    let hover = if selected {
        line = line.fill(t.sidebar_selected_bg);
        Color::TRANSPARENT
    } else {
        t.hover_sidebar
    };
    line = clickable(line, hover, Some(move |s: &mut State| s.open_channel(&id)));
    if r.mentions == 0 && r.has_draft {
        // Slack's pencil at the right of the row; a badge takes its place.
        line = line.child(
            icon(&icons::PENCIL, glyph_size)
                .key(format!("draft-{}", r.id))
                .color(color),
        );
    }
    if r.mentions > 0 {
        line = line.child(
            row()
                .h(BADGE_H)
                .min_w(BADGE_H)
                .px(z(5.0))
                .radius(BADGE_H / 2.0)
                .fill(t.danger)
                .center()
                .child(
                    text(badge_text(r.mentions))
                        .font(TextStyle::new(z(10.0), 700.0))
                        .color(t.sidebar_selected_text),
                ),
        );
    }
    line
}
