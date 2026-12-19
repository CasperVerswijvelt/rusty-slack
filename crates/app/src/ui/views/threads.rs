//! The Threads view (D9): followed threads, unread first. An item is the conversation's name, the
//! thread's root and its latest replies; a click opens the conversation with the thread pane.
//! The list is virtual and asks for the next page when its end shows (once per page).

use super::{State, count_pill, error_line, footer_line, loading, message_line, not_ready};
use crate::ui::{clickable::clickable, messages, theme::*};
use rune::{El, GrowthSpec, Spring, TextStyle, col, el, row, spacer, text};
use slack_core::{Command, ThreadItem, ViewData, ViewKind, ViewStatus};
use std::borrow::Cow;

/// The view's content and its id: another id fades through.
pub(super) fn body(s: &State, data: &ViewData, t: &Theme) -> (&'static str, El) {
    let _ = s;
    let Some(list) = data.threads() else {
        return ("loading", loading(t));
    };
    if list.items.is_empty() {
        return match not_ready(data) {
            Some(ViewStatus::Error(msg)) => {
                ("error", error_line("view-error", msg, ViewKind::Threads, t))
            }
            Some(_) => ("loading", loading(t)),
            None => ("empty", message_line("view-empty", "No threads yet", t)),
        };
    }
    let t = *t;
    let growth = GrowthSpec {
        spring: Spring::NONE,
        ..GrowthSpec::default()
    };
    // The items, then a line while the next page loads.
    let more = list.loading_more;
    let n = list.items.len() + usize::from(more);
    let rows = col()
        .key("thread-rows")
        .w_full()
        .pb(LIST_BOTTOM_PAD)
        .growth(growth)
        .virtual_rows(
            n,
            VIEW_ITEM_EST,
            |s: &State, i| {
                let key = s
                    .view_state()
                    .view
                    .as_ref()
                    .and_then(|d| d.threads())
                    .map(|l| match l.items.get(i) {
                        Some(it) => format!("thread-item-{}-{}", it.channel, it.thread_ts),
                        None => "thread-more".to_string(),
                    });
                Cow::Owned(key.unwrap_or_default())
            },
            move |s: &State, i| {
                let Some(list) = s.view_state().view.as_ref().and_then(|d| d.threads()) else {
                    return el();
                };
                match list.items.get(i) {
                    Some(item) => card(s, item, &t),
                    None => footer_line("thread-more-line".into(), "Loading more", &t),
                }
            },
        );
    ("list", super::list_scroll("view-list").child(rows))
}

/// One followed thread: where it is, its root, its latest replies. The whole card opens it.
fn card(s: &State, item: &ThreadItem, t: &Theme) -> El {
    let mut title = row()
        .w_full()
        .h(VIEW_ITEM_TITLE_H)
        .px(GUTTER)
        .gap(z(8.0))
        .center_y()
        .child(
            text(item.title.clone())
                .font(TextStyle::new(
                    SECONDARY_FONT,
                    if item.unread > 0 { 700.0 } else { 400.0 },
                ))
                .color(if item.unread > 0 {
                    t.text_strong
                } else {
                    t.text_secondary
                })
                .truncate(),
        )
        .child(spacer());
    if item.unread > 0 {
        title = title.child(count_pill(
            format!("thread-unread-{}-{}", item.channel, item.thread_ts),
            item.unread,
            t.accent_blue,
            t,
        ));
    }
    let (channel, ts) = (item.channel.clone(), item.thread_ts.clone());
    let card = col()
        .w_full()
        .pb(z(6.0))
        .child(title)
        .child(messages::view_message(s, &item.root, t))
        .children(item.replies.iter().map(|m| messages::view_message(s, m, t)));
    col()
        .w_full()
        .child(
            clickable(
                card,
                t.row_hover,
                Some(move |s: &mut State| {
                    s.command(Command::OpenThreadFromView {
                        channel: channel.clone(),
                        ts: ts.clone(),
                    })
                }),
            )
            .w_full(),
        )
        .child(el().w_full().h(HAIRLINE).fill(t.divider))
}
