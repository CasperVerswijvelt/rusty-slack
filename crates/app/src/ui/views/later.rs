//! The Later list in the sidebar column (D7, D21): saved messages, reminders first. An item is
//! the conversation's name, its due label (red and bold once overdue), and the message: its author's
//! avatar and name, then up to two lines of its words. A click
//! opens the message; on hover the item offers Complete, Remind me and Remove from Later.

use super::side;
use super::{State, not_ready};
use crate::ui::{
    avatar,
    clickable::clickable,
    icons,
    menu::{Anchor, Menu},
    motion::Motion,
    saving::remind_items,
    theme::*,
};
use rune::{El, GrowthSpec, Icon, Spring, TextStyle, col, el, icon, row, text};
use rune_kit::Placement;
use slack_core::{Command, SavedItem, ViewData, ViewKind, initial};
use std::borrow::Cow;
use std::time::Duration;

/// The list and its id: another id fades through.
pub(super) fn body(data: &ViewData, t: &Theme) -> (&'static str, El) {
    let items = data.later().unwrap_or_default();
    if items.is_empty() {
        let state = not_ready(data);
        if state.is_some() {
            return side::not_listed(state, "", ViewKind::Later, t);
        }
        return ("empty", empty(t));
    }
    let t = *t;
    let growth = GrowthSpec {
        spring: Spring::NONE,
        ..GrowthSpec::default()
    };
    let rows = col()
        .key("later-rows")
        .w_full()
        .pb(LIST_BOTTOM_PAD)
        .growth(growth)
        .virtual_rows(
            items.len(),
            SIDE_ROW_TALL_H,
            |s: &State, i| {
                let key = s
                    .view_state()
                    .side
                    .as_ref()
                    .and_then(|d| d.later()?.get(i).map(item_key));
                Cow::Owned(key.unwrap_or_default())
            },
            move |s: &State, i| match s.view_state().side.as_ref().and_then(|d| d.later()?.get(i)) {
                Some(it) => item(s, it, &t),
                None => el(),
            },
        );
    ("list", side::scroll("side-list").child(rows))
}

fn item_id(i: &SavedItem) -> String {
    format!("{}-{}", i.channel, i.ts)
}

fn item_key(i: &SavedItem) -> String {
    format!("later-item-{}", item_id(i))
}

/// Nothing saved: Slack's heading and how to save.
fn empty(t: &Theme) -> El {
    col()
        .key("side-empty")
        .w_full()
        .grow(1.0)
        .center()
        .gap(z(4.0))
        .px(SIDE_ROW_PAD_X)
        .child(
            text("Nothing saved yet")
                .font(TextStyle::new(VIEW_GROUP_FONT, 700.0))
                .color(t.sidebar_text_unread),
        )
        .child(
            text("Save a message with the bookmark on its toolbar.")
                .font(TextStyle::new(SECONDARY_FONT, 400.0))
                .color(t.sidebar_text),
        )
}

fn item(s: &State, i: &SavedItem, t: &Theme) -> El {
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
            (t.danger, 700.0)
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
        let face = avatar::tile(
            s,
            m.avatar.as_ref(),
            initial(&m.author),
            LATER_AVATAR,
            LATER_AVATAR / 4.0,
            z(8.0),
            (t.badge_text, t.badge_bg),
        );
        let words = col()
            .w(0.0)
            .grow(1.0)
            .min_w(0.0)
            .child(
                text(m.author.clone())
                    .font(TextStyle::new(SIDEBAR_FONT, 700.0))
                    .color(t.sidebar_text_unread)
                    .truncate(),
            )
            .child(
                text(i.preview.clone())
                    .font(TextStyle::new(SECONDARY_FONT, 400.0))
                    .color(t.sidebar_text)
                    .wrap()
                    .max_lines(LATER_PREVIEW_LINES),
            );
        lines = lines.child(row().w_full().gap(z(6.0)).child(face).child(words));
    }
    let (channel, ts) = (i.channel.clone(), i.ts.clone());
    let content = clickable(
        row()
            .key(item_key(i))
            .role("button")
            .label(i.title.clone())
            .w_full()
            .px(SIDE_ROW_PAD_X)
            .py(z(7.0))
            .radius(SIDEBAR_ROW_RADIUS)
            .child(lines),
        t.hover_sidebar,
        Some(move |s: &mut State| {
            s.command(Command::OpenSavedItem {
                channel: channel.clone(),
                ts: ts.clone(),
            })
        }),
    )
    .w_full();
    let fade = Motion::fade(Motion::SHORT, Duration::ZERO);
    let mut actions = row()
        .key(format!("later-actions-{id}"))
        .pin(None, Some(z(4.0)), Some(z(6.0)), None)
        .padding(TOOLBAR_PAD)
        .radius(TOOLBAR_RADIUS)
        .fill(t.popup_bg)
        .border(TOOLBAR_RING, t.popup_ring)
        .group_opacity(0.0, 1.0)
        .group_motion(Motion::fade(Motion::INSTANT, Duration::ZERO), fade)
        .child(action(
            format!("later-complete-{id}"),
            "Complete",
            &icons::CHECK,
            t,
            {
                let (c, ts) = (i.channel.clone(), i.ts.clone());
                move |s: &mut State| {
                    s.command(Command::CompleteSaved {
                        channel: c.clone(),
                        ts: ts.clone(),
                    })
                }
            },
        ))
        .child(action(
            format!("later-remind-{id}"),
            "Remind me",
            &icons::CLOCK,
            t,
            {
                let (c, ts, due) = (i.channel.clone(), i.ts.clone(), i.due.is_some());
                let id = id.clone();
                move |s: &mut State| {
                    let items = remind_items(s, &c, &ts, due);
                    let anchor = Anchor::Element {
                        key: format!("later-remind-{id}"),
                        placement: Placement::BottomStart,
                        gap: MENU_GAP,
                    };
                    s.open_menu(Menu::new("later-remind-menu", anchor, items).target(&id));
                }
            },
        ))
        .child(action(
            format!("later-remove-{id}"),
            "Remove from Later",
            &icons::CLOSE,
            t,
            {
                let (c, ts) = (i.channel.clone(), i.ts.clone());
                move |s: &mut State| {
                    s.command(Command::UnsaveMessage {
                        channel: c.clone(),
                        ts: ts.clone(),
                    })
                }
            },
        ));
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

fn action(
    key: String,
    label: &'static str,
    glyph: &'static Icon,
    t: &Theme,
    press: impl Fn(&mut State) + 'static,
) -> El {
    clickable(
        row()
            .key(key)
            .role("button")
            .label(label)
            .size(LATER_ACTION, LATER_ACTION)
            .radius(TOOLBAR_BUTTON_RADIUS)
            .center()
            .child(icon(glyph, LATER_ACTION_GLYPH).color(t.toolbar_glyph)),
        t.hover_pane,
        Some(press),
    )
}
