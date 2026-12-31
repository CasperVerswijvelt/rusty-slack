//! The Later list in the sidebar column (D7, D21): tabs In progress, Archived and Completed, then
//! the tab's saved messages (in progress: reminders first). An item is
//! the conversation's name, its due label (red and bold once overdue), and the message: its author's
//! avatar and name, then up to two lines of its words. A click
//! opens the message; on hover the item offers its tab's moves and Remove from Later. A move that
//! is not built shows disabled.

use super::side;
use super::side_hold::LATER_ROWS;
use super::{State, footer_line, not_ready};
use crate::ui::empty;
use crate::ui::{
    avatar,
    clickable::{DISABLED, clickable, hover_action},
    icons,
    menu::{Anchor, Menu},
    motion::Motion,
    saving::remind_items,
    sidebar::opens_on,
    theme::*,
};
use rune::{El, GrowthSpec, Spring, TextStyle, col, el, row, text};
use rune_kit::Placement;
use slack_core::{Command, LaterTab, SavedItem, ViewData, ViewKind};
use std::borrow::Cow;
use std::time::Duration;

const TABS: [(&str, &str, LaterTab); 3] = [
    ("progress", "In progress", LaterTab::InProgress),
    ("archived", "Archived", LaterTab::Archived),
    ("completed", "Completed", LaterTab::Completed),
];

/// The tabs under the header.
pub(super) fn tabs(shown: LaterTab, t: &Theme) -> El {
    let tabs = TABS.map(|(slug, label, tab)| (slug, label, ViewKind::Later(tab)));
    side::tabs("later", &tabs, ViewKind::Later(shown), t)
}

/// The list and its id: another id fades through.
pub(super) fn body(s: &State, data: &ViewData, tab: LaterTab, t: &Theme) -> (&'static str, El) {
    let items = data.later().unwrap_or_default();
    if items.is_empty() {
        let state = not_ready(data);
        if state.is_some() {
            return side::not_listed(state, "", data.kind, t);
        }
        return ("empty", empty(tab, t));
    }
    let more = data.later_list().is_some_and(|l| l.more);
    let n = items.len() + usize::from(more);
    let t = *t;
    let growth = GrowthSpec {
        spring: Spring::NONE,
        ..GrowthSpec::default()
    };
    let rows = col()
        .key(LATER_ROWS)
        .w_full()
        .pb(LIST_BOTTOM_PAD)
        .growth(growth)
        .virtual_rows(
            n,
            SIDE_ROW_TALL_H,
            |s: &State, i| {
                let key = s
                    .view_state()
                    .side
                    .as_ref()
                    .and_then(|d| d.later()?.get(i).map(item_key));
                Cow::Owned(key.unwrap_or_else(|| "later-more".into()))
            },
            move |s: &State, i| match s.view_state().side.as_ref().and_then(|d| d.later()?.get(i)) {
                Some(it) => item(s, it, tab, &t),
                None if more => {
                    let t = t.for_sidebar();
                    footer_line("later-more-line".into(), "Older items are not shown", &t)
                }
                None => el(),
            },
        );
    let list = side::scroll("Later").child(rows);
    let list = crate::ui::places::keep_view(s, list, LATER_ROWS, tab);
    ("list", crate::ui::places::tabbed(list, tab))
}

fn item_id(i: &SavedItem) -> String {
    format!("{}-{}", i.channel, i.ts)
}

pub(super) fn item_key(i: &SavedItem) -> String {
    format!("later-item-{}", item_id(i))
}

/// A tab with nothing: its heading, and in progress how to save.
fn empty(tab: LaterTab, t: &Theme) -> El {
    let heading = match tab {
        LaterTab::InProgress => "Nothing in progress",
        LaterTab::Archived => "Nothing archived",
        LaterTab::Completed => "Nothing completed yet",
    };
    let hint = (tab == LaterTab::InProgress).then(|| {
        empty::line(
            "Save a message with the bookmark on its toolbar.",
            TextStyle::new(SECONDARY_FONT, 400.0),
            t.sidebar_text,
        )
    });
    empty::block("side-empty")
        .px(SIDE_ROW_PAD_X)
        .gap(z(4.0))
        .child(empty::line(
            heading,
            TextStyle::new(VIEW_GROUP_FONT, 700.0),
            t.sidebar_text_unread,
        ))
        .children(hint)
}

/// A hover action that sends `command` for item `i`.
fn send_action(
    i: &SavedItem,
    slug: &str,
    label: &'static str,
    glyph: &'static rune::Icon,
    command: fn(String, String) -> Command,
    t: &Theme,
) -> El {
    let (channel, ts) = (i.channel.clone(), i.ts.clone());
    hover_action(
        format!("later-{slug}-{}", item_id(i)),
        label,
        glyph,
        t,
        Some(move |s: &mut State| s.command(command(channel.clone(), ts.clone()))),
    )
}

/// A move that is not built.
fn unbuilt(
    i: &SavedItem,
    slug: &str,
    label: &'static str,
    glyph: &'static rune::Icon,
    t: &Theme,
) -> El {
    let key = format!("later-{slug}-{}", item_id(i));
    hover_action(key, label, glyph, t, DISABLED)
}

fn remind_action(i: &SavedItem, t: &Theme) -> El {
    let (c, ts, due) = (i.channel.clone(), i.ts.clone(), i.due.is_some());
    let id = item_id(i);
    hover_action(
        format!("later-remind-{id}"),
        "Remind me",
        &icons::CLOCK_16,
        t,
        Some(move |s: &mut State| {
            let items = remind_items(s, &c, &ts, due);
            let anchor = Anchor::Element {
                key: format!("later-remind-{id}"),
                placement: Placement::BottomStart,
                gap: MENU_GAP,
            };
            s.open_menu(Menu::new("later-remind-menu", anchor, items).target(&id));
        }),
    )
}

/// What the item offers on `tab`, left to right.
fn actions(i: &SavedItem, tab: LaterTab, t: &Theme) -> Vec<El> {
    const BACK: &str = "Move to in progress";
    let mut out = match tab {
        LaterTab::InProgress => vec![
            send_action(
                i,
                "complete",
                "Complete",
                &icons::DONE_16,
                |channel, ts| Command::CompleteSaved { channel, ts },
                t,
            ),
            remind_action(i, t),
            unbuilt(i, "archive", "Archive", &icons::FOLDER_16, t),
        ],
        LaterTab::Completed => vec![send_action(
            i,
            "uncomplete",
            BACK,
            &icons::ROTATE_16,
            |channel, ts| Command::UncompleteSaved { channel, ts },
            t,
        )],
        LaterTab::Archived => vec![unbuilt(i, "uncomplete", BACK, &icons::ROTATE_16, t)],
    };
    out.push(send_action(
        i,
        "remove",
        "Remove from Later",
        &icons::CLOSE_16,
        |channel, ts| Command::UnsaveMessage { channel, ts },
        t,
    ));
    out
}

/// The row the list's cursor is on: the one focused last, else the first.
fn is_current(s: &State, i: &SavedItem) -> bool {
    let items = s.view_state().side.as_ref().and_then(|d| d.later());
    let Some(items) = items else {
        return false;
    };
    let at = s.side_ui.focus_id.as_deref();
    let at = at.and_then(|k| items.iter().position(|x| item_key(x) == k));
    items.get(at.unwrap_or(0)).map(item_key) == Some(item_key(i))
}

fn item(s: &State, i: &SavedItem, tab: LaterTab, t: &Theme) -> El {
    let id = item_id(i);
    let mut lines = col().w_full().min_w(0.0).gap(z(3.0)).child(
        text(i.title.clone())
            .font(TextStyle::new(SIDEBAR_FONT, 700.0))
            .color(t.sidebar_text_unread)
            .truncate(),
    );
    // Only an overdue label stands out.
    if let Some(label) = &i.due_label {
        let (ink, weight) = if i.overdue {
            (t.sidebar_danger, 700.0)
        } else {
            (t.sidebar_text, 400.0)
        };
        lines = lines.child(
            text(label.clone())
                .key(format!("later-due-{id}"))
                .font(TextStyle::new(SECONDARY_FONT, weight))
                .color(ink)
                .truncate(),
        );
    }
    if let Some(m) = &i.message {
        // An emoji with no picture draws its name in the body colour.
        let on_sidebar = Theme {
            text_body: t.sidebar_text,
            ..*t
        };
        let face = avatar::of_message(s, m, LATER_AVATAR, LATER_AVATAR / 4.0, z(8.0), &on_sidebar);
        let mut words = col().w(0.0).grow(1.0).min_w(0.0);
        if !i.author().is_empty() {
            words = words.child(
                text(i.author().to_string())
                    .font(TextStyle::new(SIDEBAR_FONT, 700.0))
                    .color(t.sidebar_text_unread)
                    .truncate(),
            );
        }
        let words = words.child(
            text(i.preview.clone())
                .font(TextStyle::new(SECONDARY_FONT, 400.0))
                .color(t.sidebar_text)
                .wrap()
                .max_lines(LATER_PREVIEW_LINES),
        );
        lines = lines.child(row().w_full().gap(z(6.0)).child(face).child(words));
    }
    let (channel, ts) = (i.channel.clone(), i.ts.clone());
    let key = item_key(i);
    let open = s.is_opened(&key, &i.channel);
    let line = row()
        .key(key.clone())
        .role("button")
        .label(i.a11y_label())
        .a11y_selected(open)
        .w_full()
        .px(SIDE_ROW_PAD_X)
        .py(z(7.0))
        .radius(SIDEBAR_ROW_RADIUS)
        .child(lines.a11y_hidden());
    let content = clickable(
        t.sidebar_row(line, false),
        t.hover_sidebar,
        Some(move |s: &mut State| {
            s.row_opened(&key);
            s.command(Command::OpenSavedItem {
                channel: channel.clone(),
                ts: ts.clone(),
            })
        }),
    )
    .w_full();
    let content = match open {
        true => opens_on(s, content),
        false => content,
    };
    // The list is one Tab stop: only the row the arrows are on offers its actions to Tab.
    let current = is_current(s, i);
    let key = item_key(i);
    let content = content.on_focus_change(move |s: &mut State, focused, tx| {
        if focused && tx.focus_visible() {
            s.side_ui.focus_id = Some(key.clone());
        } else {
            tx.live_only();
        }
    });
    let actions_of_row = self::actions(i, tab, t).into_iter().map(|a| {
        a.size(LATER_ROW_ACTION, LATER_ROW_ACTION)
            .focus_group_item(false)
            .focusable(current)
    });
    let fade = Motion::fade(Motion::SHORT, Duration::ZERO);
    let mut actions = row()
        .key(format!("later-actions-{id}"))
        .pin(None, Some(z(1.6)), Some(z(6.0)), None)
        .padding(z(1.6))
        .radius(TOOLBAR_RADIUS)
        .fill(t.popup_bg)
        .border(TOOLBAR_RING, t.popup_ring)
        // A press on a disabled action must not open the message under it.
        .on_press(|_: &mut State| {})
        .role("group")
        .group_opacity(0.0, 1.0)
        .group_motion(Motion::fade(Motion::INSTANT, Duration::ZERO), fade)
        .children(actions_of_row);
    // Kept while its Remind me menu is open.
    if s.menu_target() == Some(id.as_str()) {
        actions = actions.group_opacity(1.0, 1.0);
    }
    col()
        .w_full()
        .hover_group()
        .hover_motion(fade, fade)
        .child(content)
        .child(actions)
}
