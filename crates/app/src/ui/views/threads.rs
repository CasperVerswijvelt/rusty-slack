//! The Threads view (D9): followed threads, unread first. An item is the conversation's name, the
//! thread's root and its latest replies, with the rows' actions (`thread_cards.rs`); a press
//! elsewhere on it opens the conversation with the thread pane.
//! The list is virtual and asks for the next page when its end shows (once per page).

use super::thread_cards::{card_key, item_key};
use super::thread_reply;
use super::{State, conversation_name, error_line, footer_line, message_line, not_ready};
use crate::ui::{
    Pane, Slot, clickable::clickable, compact_row, ephemeral, icons, messages, motion::Motion,
    theme::*,
};
use rune::{El, GrowthSpec, Spring, TextStyle, Tx, col, el, icon, row, spacer, text};
use slack_core::{
    Command, MessageLayout, ThreadItem, ViewData, ViewKind, ViewStatus, composer_key,
};
use std::borrow::Cow;

const CARD_BOTTOM_PAD: f32 = z(6.0);

/// The view's content and its id: another id fades through.
pub(super) fn body(s: &State, data: &ViewData, t: &Theme) -> (&'static str, El) {
    let loading = || compact_row::placeholders(s, t).key("view-loading");
    let Some(list) = data.threads() else {
        return ("loading", loading());
    };
    if list.items.is_empty() {
        return match not_ready(data) {
            Some(ViewStatus::Error(msg)) => {
                ("error", error_line("view-error", msg, ViewKind::Threads, t))
            }
            Some(_) => ("loading", loading()),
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
            card_estimate(s),
            |s: &State, i| {
                let key = s
                    .view_state()
                    .view
                    .as_ref()
                    .and_then(|d| d.threads())
                    .map(|l| match l.items.get(i) {
                        Some(it) => item_key(&it.channel, &it.thread_ts),
                        None => "thread-more".to_string(),
                    });
                Cow::Owned(key.unwrap_or_default())
            },
            move |s: &State, i| {
                let Some(list) = s.view_state().view.as_ref().and_then(|d| d.threads()) else {
                    return el();
                };
                match list.items.get(i) {
                    Some(item) => card(s, item, i, &t),
                    None => footer_line("thread-more-line".into(), "Loading more…", &t),
                }
            },
        )
        .on_unmount({
            let (team, pane) = (s.view_state().team_id.clone(), s.pane(Slot::Card(0)));
            move |s: &mut State, tx: &mut Tx| {
                s.list_unmounted(&team, pane);
                tx.live_only();
            }
        })
        .on_visible_rows({
            let pane = s.pane(Slot::Card(0));
            move |s: &mut State, range| s.cards_shown(pane, range)
        });
    (
        "list",
        crate::ui::places::keep_view(s, super::list_scroll().child(rows), "thread-rows", ()),
    )
}

/// The height guessed for a card not drawn yet; compact: its title and three lines.
fn card_estimate(s: &State) -> f32 {
    match s.settings.layout {
        MessageLayout::Clean => VIEW_ITEM_EST,
        MessageLayout::Compact => {
            VIEW_ITEM_TITLE_H + 3.0 * compact_row::estimate(s, 0.0) + CARD_BOTTOM_PAD
        }
    }
}

/// The rows only you see in the thread of `item`.
fn answers(s: &State, item: &ThreadItem, pane: Pane, t: &Theme) -> Option<El> {
    let root = item.thread_ts.as_str();
    let mut rows = s.conv(pane).ephemerals.iter();
    let any = rows.any(|r| r.conversation == item.channel && r.thread.as_deref() == Some(root));
    any.then(|| ephemeral::rows(s, t, pane, Some(root)))
}

/// One followed thread (`index` in the list; a rule sits above every card after the first): where it is, its root, its latest replies. The whole card opens it.
fn card(s: &State, item: &ThreadItem, index: usize, t: &Theme) -> El {
    let mut title = row()
        .w_full()
        .h(VIEW_ITEM_TITLE_H)
        .px(GUTTER)
        .gap(z(8.0))
        .center_y()
        .child(conversation_name(
            s,
            item.kind,
            &item.title,
            item.avatar.as_ref(),
            t,
        ))
        .child(spacer());
    // Unread replies only: plain bold text, not a pill.
    if item.unread > 0 {
        title = title.child(
            text(slack_core::badge_text(item.unread))
                .key(format!("thread-unread-{}-{}", item.channel, item.thread_ts))
                .font(TextStyle::new(SECONDARY_FONT, 700.0))
                .color(t.text_strong),
        );
    }
    // The box has no draft mark here: only a recording shows.
    let recording = s.recording_unsent(&composer_key(&item.channel, Some(&item.thread_ts)));
    if recording {
        title = title.child(
            icon(&icons::MIC_16, z(13.0))
                .key(format!(
                    "thread-recording-{}-{}",
                    item.channel, item.thread_ts
                ))
                .role("img")
                .label("Unsent recording")
                .color(t.text_secondary),
        );
    }
    let (channel, ts) = (item.channel.clone(), item.thread_ts.clone());
    let pane = s.card_pane(&item.channel, &item.thread_ts);
    // Its rows are read and pressed on their own, so it is no button.
    let card = super::opening_row(col(), true)
        .key(card_key(&item.channel, &item.thread_ts))
        .label(item.a11y_label(recording))
        .w_full()
        .pb(CARD_BOTTOM_PAD)
        .child(title.a11y_hidden())
        .children(item.rows.iter().map(|m| messages::message(s, m, t, pane)));
    let row = col().w_full();
    // A box that closes shrinks its card smoothly; one that opens eases itself (`thread_reply`).
    let row = if s.has_box(pane) {
        row
    } else {
        row.fold_glide(Motion::row_growth())
    };
    row.children((index > 0).then(|| hairline(t.divider).w_full()))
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
        // Outside the card: a press here opens no thread.
        // A command's answer or error to the box of this card.
        .children(answers(s, item, pane, t))
        .children(thread_reply::area(s, item, pane, t))
}
