//! Side lists (D21): DMs and Activity drawn in the sidebar column in place of the channel
//! sidebar, on the same card, with their own header. The message pane keeps the conversation.
//! A swap between the channel sidebar and a list is instant, as opening a conversation is
//! (docs/motion.md); loading to content fades through.

use super::side_hold::{ACTIVITY, DMS, LATER};
use super::{State, activity, dms, later, side_controls};
use crate::ui::empty;
use crate::ui::{clickable::clickable, message_row, switcher, theme::*, tooltip};
use rune::{Color, El, ScrollSpec, TextStyle, col, el, row, spacer, text};
use slack_core::{ViewKind, ViewStatus};

/// The side list's column; `None` while the channel sidebar shows (or for a list not drawn yet).
pub(in crate::ui) fn column(s: &State, t: &Theme) -> Option<El> {
    let data = s.view.side.as_ref()?;
    let (key, title, (id, body)) = match data.kind {
        ViewKind::Dms => (DMS, "Direct messages", dms::body(s, data, t)),
        ViewKind::Activity(_) => (ACTIVITY, "Activity", activity::body(s, data, t)),
        ViewKind::Later(tab) => (LATER, "Later", later::body(data, tab, t)),
        _ => return None,
    };
    // Under the header: the DMs search field, or the tabs of Activity and Later.
    let under = match data.kind {
        ViewKind::Dms => Some(side_controls::find_field(s, t)),
        ViewKind::Activity(filter) => Some(activity::tabs(filter, t)),
        ViewKind::Later(tab) => Some(later::tabs(tab, t)),
        _ => None,
    };
    // A failed load over items kept from before: the list stays, under what went wrong.
    let kept = data.activity().is_some_and(|l| !l.items.is_empty());
    let failed = match &data.state {
        ViewStatus::Error(msg) if kept => Some(failed(msg, data.kind, t).pb(SEARCH_HEADER_GAP)),
        _ => None,
    };
    // In a narrow column the controls take a line of their own, so the title is not cut.
    let controls = row()
        .grow(1.0)
        .h(WORKSPACE_HEADER_H)
        .center_y()
        .child(spacer())
        .children(side_controls::header(s, data, t))
        .child(crate::ui::sidebar::compose_button(t));
    let header = row()
        .key("side-header")
        .w_full()
        .flex_wrap()
        .pl(WORKSPACE_NAME_INSET - SIDEBAR_MARGIN)
        .pr(COMPOSE_PAD_R)
        .child(
            row().min_w(0.0).h(WORKSPACE_HEADER_H).center_y().child(
                text(title)
                    .font(TextStyle::new(WORKSPACE_NAME_FONT, 700.0))
                    .color(t.sidebar_text_unread)
                    .truncate()
                    .min_w(0.0)
                    .shrink(),
            ),
        )
        .child(controls);
    let content = col()
        .w_full()
        .h_full()
        .fill(t.sidebar_bg)
        .px(SIDEBAR_MARGIN)
        .on_hover_change(State::side_pointer)
        .child(header)
        .children(under)
        .children(failed)
        .child(
            switcher::fade_through(id, body)
                .w_full()
                .grow(1.0)
                .min_h(0.0),
        );
    Some(switcher::instant(key, content).w_full().h_full())
}

/// The tabs `(slug, label, view)` of list `list` under its header, compact to fit the card: the
/// shown one is underlined and bold.
pub(super) fn tabs(list: &str, tabs: &[(&str, &str, ViewKind)], shown: ViewKind, t: &Theme) -> El {
    let cells = tabs.iter().map(|&(slug, label, kind)| {
        let selected = kind == shown;
        let ink = if selected {
            t.sidebar_text_unread
        } else {
            t.sidebar_text
        };
        let tab = col()
            .key(format!("{list}-tab-{slug}"))
            .role("tab")
            .label(label)
            .a11y_selected(selected)
            .h(SIDE_TABS_H)
            .px(SIDE_TAB_PAD_X)
            .items_center()
            .child(
                row().grow(1.0).center().child(
                    text(label)
                        .font(TextStyle::new(
                            SIDE_TAB_FONT,
                            if selected { 700.0 } else { 400.0 },
                        ))
                        .color(ink),
                ),
            )
            .child(el().w_full().h(SIDE_TAB_UNDERLINE).fill(if selected {
                t.sidebar_text_unread
            } else {
                Color::TRANSPARENT
            }));
        // The shown tab is the current place: nothing to press, and not dimmed like a disabled
        // control (as the rail's selected item).
        if selected {
            return tab.focusable(true);
        }
        let open = move |s: &mut State| s.open_view(kind);
        clickable(t.on_sidebar(tab), t.hover_sidebar, Some(open)).press_on_return()
    });
    col()
        .w_full()
        .child(
            row()
                .key(format!("{list}-tabs"))
                .role("tablist")
                .w_full()
                // Tabs that do not fit go to the next line.
                .flex_wrap()
                .px(SIDE_ROW_PAD_X - SIDE_TAB_PAD_X)
                .children(cells),
        )
        .child(
            hairline(t.sidebar_text)
                .w_full()
                .opacity(SIDEBAR_RULE_OPACITY),
        )
}

/// One row of a side list: the face, then the title and the time, an optional line under them,
/// then the preview. Bold while unread, white on the selection fill when `selected`, the hover
/// fill while `focused`.
pub(super) struct Line {
    pub key: String,
    pub label: String,
    pub face: El,
    /// Pinned in the row's left inset, centred on the row: an Activity item's unread dot.
    pub lead: Option<El>,
    pub title: El,
    /// Kept whole after the title, which truncates: the person's status.
    pub mark: Option<El>,
    pub time: String,
    /// The tooltip of `time`; empty for none.
    pub full_time: String,
    /// A line between the title and the preview, its parts left to right; the last truncates.
    pub middle: Vec<El>,
    pub preview: String,
    pub badge: Option<El>,
    pub unread: bool,
    pub selected: bool,
    /// Said as selected with no fill of its own: the Activity row that was opened.
    pub open: bool,
    pub focused: bool,
    /// The arrows are on it: a screen reader is there.
    pub reader: bool,
}

/// The colours of a row: (title, secondary).
pub(super) fn inks(unread: bool, selected: bool, t: &Theme) -> (Color, Color) {
    match (selected, unread) {
        (true, _) => (t.sidebar_selected_text, t.sidebar_selected_text),
        (false, true) => (t.sidebar_text_unread, t.sidebar_text),
        (false, false) => (t.sidebar_text, t.sidebar_text),
    }
}

/// The title font of a row.
pub(super) fn title_font(bold: bool) -> TextStyle {
    TextStyle::new(SIDEBAR_FONT, if bold { 700.0 } else { 400.0 })
}

pub(super) fn line(l: Line, action: impl Fn(&mut State) + 'static, t: &Theme) -> El {
    let (_, soft) = inks(l.unread, l.selected, t);
    let height = if l.middle.is_empty() {
        SIDE_ROW_H
    } else {
        SIDE_ROW_TALL_H
    };
    let middle = (!l.middle.is_empty()).then(|| {
        let parts = l.middle.len();
        let mut out = row().w_full().min_w(0.0).gap(z(3.0)).center_y();
        for (i, part) in l.middle.into_iter().enumerate() {
            out = out.child(if i + 1 == parts {
                part.w(0.0).grow(1.0).truncate()
            } else {
                part
            });
        }
        out
    });
    let title = match l.mark {
        Some(mark) => row()
            .w(0.0)
            .grow(1.0)
            .min_w(0.0)
            .gap(8.0)
            .center_y()
            .child(l.title.shrink().min_w(0.0).truncate())
            .child(mark),
        None => l.title.w(0.0).grow(1.0).truncate(),
    };
    let time = text(l.time)
        .font(TextStyle::new(TIMESTAMP_FONT, 400.0))
        .color(soft);
    let time = match l.full_time.is_empty() {
        true => time,
        false => tooltip::tip(time, l.full_time, Vec::new()),
    };
    let top = row()
        .w_full()
        .gap(z(6.0))
        .center_y()
        .child(title)
        .child(time);
    let bottom = row()
        .w_full()
        .gap(z(6.0))
        .center_y()
        .child(
            text(l.preview)
                .font(TextStyle::new(SECONDARY_FONT, 400.0))
                .color(soft)
                .opacity(if l.selected { 1.0 } else { t.preview_opacity })
                .w(0.0)
                .grow(1.0)
                .truncate(),
        )
        .children(l.badge);
    let mut out = row()
        .key(l.key)
        .role("button")
        .label(l.label)
        .w_full()
        .h(height)
        .px(SIDE_ROW_PAD_X)
        .gap(z(8.0))
        .center_y()
        .radius(SIDEBAR_ROW_RADIUS)
        .a11y_selected(l.selected || l.open)
        // The label says what the row shows.
        .children(l.lead.map(|e| e.a11y_hidden()))
        .child(l.face.a11y_hidden())
        .child(
            col()
                .a11y_hidden()
                .w(0.0)
                .grow(1.0)
                .min_w(0.0)
                .gap(z(3.0))
                .child(top)
                .children(middle)
                .child(bottom),
        );
    if l.focused {
        let color = if l.selected {
            t.selected_ring
        } else {
            t.sidebar_ring
        };
        out = message_row::keyed(out, l.reader, color);
    }
    let hover = if l.selected {
        out = out.fill(t.sidebar_selected_bg);
        Color::TRANSPARENT
    } else {
        if l.focused {
            out = out.fill(t.hover_sidebar);
        }
        t.hover_sidebar
    };
    clickable(t.sidebar_row(out, l.selected), hover, Some(action))
        .press_on_return()
        .w_full()
}

/// The scroll container of the side list `name`: one Tab stop, Up and Down move among its rows.
/// Reports its end for the next page.
pub(super) fn scroll(name: &'static str) -> El {
    col()
        .w_full()
        .grow(1.0)
        .role("list")
        .label(name)
        .focus_group()
        .focus_group_memory(true)
        .scroll(ScrollSpec::default())
        // Reports on a change only, and never rebuilds the view.
        .on_at_bottom_if(|s: &mut State, at| {
            s.side_ui.at_end = at;
            // After a failed load, coming back to the end asks again.
            let side = s.view.side.as_ref();
            if !at && side.is_some_and(|d| matches!(d.state, ViewStatus::Error(_))) {
                s.side_ui.asked = None;
            }
            s.activity_page_if_needed();
            false
        })
}

/// A list without rows: loading bars, one line of copy, or the error with Try again.
pub(super) fn not_listed(
    state: Option<&ViewStatus>,
    empty_line: &str,
    kind: ViewKind,
    t: &Theme,
) -> (&'static str, El) {
    match state {
        Some(ViewStatus::Error(msg)) => ("error", failed(msg, kind, t).grow(1.0).center()),
        Some(_) => ("loading", loading(t)),
        None => (
            "empty",
            empty::block("side-empty")
                .px(SIDE_ROW_PAD_X)
                .child(copy(empty_line, t)),
        ),
    }
}

/// What went wrong, and Try again.
fn failed(msg: &str, kind: ViewKind, t: &Theme) -> El {
    // The button is drawn on the sidebar, not on the pane its words are made for.
    let on_side = Theme {
        text_strong: t.read_on_sidebar(t.text_strong, t.hover_sidebar, 4.5),
        hover_pane: t.hover_sidebar,
        ..*t
    };
    col()
        .key("side-error")
        .w_full()
        .min_w(0.0)
        .items_center()
        .px(SIDE_ROW_PAD_X)
        .gap(SEARCH_HEADER_GAP)
        .child(copy(msg, t))
        .child(t.on_sidebar(empty::retry_button(
            "side-retry",
            &on_side,
            Some(move |s: &mut State| s.open_view(kind)),
        )))
}

fn copy(line: &str, t: &Theme) -> El {
    empty::line(line, TextStyle::new(SIDEBAR_FONT, 400.0), t.sidebar_text)
}

/// Row-shaped placeholders while the first page loads.
pub(super) fn loading(t: &Theme) -> El {
    let bar = |w: f32| {
        el().w(w)
            .h(z(8.0))
            .radius(z(4.0))
            .fill(t.badge_bg)
            .opacity(0.3)
    };
    col().key("side-loading").w_full().children((0..8).map(|i| {
        row()
            .w_full()
            .h(SIDE_ROW_H)
            .px(SIDE_ROW_PAD_X)
            .gap(z(8.0))
            .center_y()
            .child(
                el().size(SIDE_AVATAR, SIDE_AVATAR)
                    .radius(SIDE_AVATAR_RADIUS)
                    .fill(t.badge_bg)
                    .opacity(0.3),
            )
            .child(
                col()
                    .gap(z(6.0))
                    .child(bar(z(70.0 + 15.0 * (i % 3) as f32)))
                    .child(bar(z(120.0))),
            )
    }))
}
