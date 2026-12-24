//! The thread pane, right of the channel: header, the root and its replies, and the reply
//! composer. Numbers in `slack-ui.md` ("Thread side pane"). The pane itself (width, drag, open and
//! close motion) is the `SplitView` inspector in `mod.rs`.

use super::{
    Pane, State, clickable::clickable, compact_row, composer, day_chip, ephemeral, icons, messages,
    motion::Motion, pending_files, switcher::fade_through, theme::*,
};
use rune::{El, GrowthSpec, ScrollSpec, Spring, TextStyle, Tx, col, el, icon, row, spacer, text};
use slack_core::{ListItem, ThreadView, header_items, list_items, reply_label};
use std::borrow::Cow;
use std::sync::Arc;

/// Key of the reply list's scroll viewport: one per thread, so each opens at its newest reply.
pub(super) fn list_key(root: &str) -> String {
    format!("thread-list-{root}")
}

/// The pane's content. It stays while the pane closes (the thread that just closed is drawn),
/// and is empty until the first thread opens.
pub(super) fn view(s: &State, t: &Theme) -> El {
    // Mounting in the other place (beside the channel, over it) keeps the reply composer's focus.
    let team = s.view_state().team_id.clone();
    let pane = col()
        .key(scope_key())
        .w_full()
        .h_full()
        .fill(t.pane_bg)
        .on_mount(|s: &mut State, tx: &mut Tx| s.thread_mounted(tx))
        .on_unmount(move |s: &mut State, tx: &mut Tx| s.thread_unmounted(&team, tx.frame_id()));
    let Some(thread) = s.thread_shown() else {
        return pane;
    };
    let pane = pane
        .child(header(thread, t))
        .child(el().w_full().h(THREAD_HEADER_RULE).fill(t.divider))
        .child(body(s, thread, t))
        .children(composer::thread_view(s, t));
    pending_files::drop_target(s, t, Pane::Thread, pane)
}

/// "Thread" in bold, the conversation after it in the secondary colour, and the close button.
fn header(thread: &ThreadView, t: &Theme) -> El {
    row()
        .key("thread-header")
        .w_full()
        .h(THREAD_HEADER_H)
        .px(THREAD_HEADER_PAD_X)
        .gap(z(8.0))
        .center_y()
        .child(
            text("Thread")
                .font(TextStyle::new(THREAD_TITLE_FONT, 700.0))
                .color(t.text_strong),
        )
        .child(
            text(thread.title.clone())
                .font(TextStyle::new(THREAD_CHANNEL_FONT, 400.0))
                .color(t.text_secondary)
                .truncate(),
        )
        .child(spacer())
        .child(clickable(
            row()
                .key("thread-close")
                .role("button")
                .label("Close thread")
                .help("Close thread")
                .size(THREAD_CLOSE_BUTTON, THREAD_CLOSE_BUTTON)
                .radius(TOOLBAR_BUTTON_RADIUS)
                .center()
                .child(icon(&icons::CLOSE_16, THREAD_CLOSE_GLYPH).color(t.toolbar_glyph)),
            t.hover_pane,
            Some(|s: &mut State| {
                s.close_thread();
            }),
        ))
}

/// The root and the replies. Until the replies are in, the root alone (from the channel list);
/// the replies fade in when they arrive.
fn body(s: &State, thread: &ThreadView, t: &Theme) -> El {
    let (id, content) = if thread.rows.is_empty() {
        let root = s
            .view_state()
            .messages
            .iter()
            .find(|m| m.ts == thread.root_ts);
        let rows = col().w_full().children(root.into_iter().flat_map(|m| {
            // Nothing scrolls yet, so the day's chip is no sticky row but its line is drawn.
            let chip = m
                .day_label(s.today)
                .map(|label| day_chip::sticky_row(day_chip::key(Pane::Thread, &m.ts), &label, t));
            chip.into_iter()
                .chain([messages::message(s, m, t, Pane::Thread).key(row_key(&m.ts))])
        }));
        ("loading".to_string(), rows)
    } else {
        // The swap re-keys its content with this id: the list keeps its own key.
        (
            list_key(&thread.root_ts),
            list(s, &thread.root_ts, thread.rows.len(), t),
        )
    };
    let slot = fade_through(id, content).w_full().grow(1.0).min_h(0.0);
    composer::under_box(slot, THREAD_COMPOSER_MARGIN_TOP)
}

/// Key of the pane: the scope the jump centres a reply in.
pub(super) fn scope_key() -> &'static str {
    "thread"
}

pub(super) fn row_key(ts: &str) -> String {
    format!("thread-{ts}")
}

fn list(s: &State, root: &str, count: usize, t: &Theme) -> El {
    let t = *t;
    let growth = GrowthSpec {
        spring: Spring::NONE,
        ..GrowthSpec::default()
    };
    let rows = s.thread_shown().map(|th| th.rows.as_slice()).unwrap_or(&[]);
    debug_assert_eq!(rows.len(), count);
    let items = Arc::new(list_items(rows));
    let own_reply = s
        .view_state()
        .ephemerals
        .iter()
        .any(|r| r.thread.as_deref() == Some(root));
    let owned_root = root.to_string();
    let bottom_root = root.to_string();
    let (end_pad, clearance) = messages::list_end(s);
    let headers = header_items(&items);
    col()
        .w_full()
        .grow(1.0)
        .key(list_key(root))
        .on_layout(|s: &mut State, r: [f32; 4]| s.list_moved(Pane::Thread, r))
        .scroll_margin(day_chip::CLEAR_OF_CHIP)
        .scroll(ScrollSpec::stick_bottom())
        .on_mount(|s: &mut State, tx: &mut Tx| s.flash_list_mounted(Pane::Thread, tx))
        // Reports on a change only, and never rebuilds the view. Kept by root: a list that comes
        // back during its exit fade does not report again.
        .on_at_bottom_if(move |s: &mut State, at| {
            s.thread_bottoms.insert(bottom_root.clone(), at);
            false
        })
        .child(
            col()
                .key("thread-rows")
                .w_full()
                .pb(end_pad)
                .growth(growth)
                .selection_group(true)
                .virtual_rows(
                    items.len() + usize::from(own_reply),
                    compact_row::estimate(s, MESSAGE_HEADER_H),
                    {
                        let items = items.clone();
                        move |s: &State, i| {
                            let Some(th) = s.thread_shown() else {
                                return Cow::Borrowed("");
                            };
                            let Some(&item) = items.get(i) else {
                                return Cow::Owned(ephemeral::key(Pane::Thread));
                            };
                            match item {
                                ListItem::Message(r) => Cow::Owned(row_key(&th.rows[r].ts)),
                                ListItem::Day { row, .. } => {
                                    Cow::Owned(day_chip::key(Pane::Thread, &th.rows[row].ts))
                                }
                            }
                        }
                    },
                    {
                        let items = items.clone();
                        move |s: &State, i| {
                            let Some(th) = s.thread_shown() else {
                                return el();
                            };
                            let Some(&item) = items.get(i) else {
                                return ephemeral::rows(s, &t, Pane::Thread, Some(&owned_root));
                            };
                            match item {
                                ListItem::Day { row, .. } => day_chip::sticky_row(
                                    day_chip::key(Pane::Thread, &th.rows[row].ts),
                                    &items[i].chip_label(s.today).unwrap_or_default(),
                                    &t,
                                ),
                                ListItem::Message(r) => {
                                    let row = messages::message(s, &th.rows[r], &t, Pane::Thread);
                                    // The count of replies sits between the root and them.
                                    if r == 0 && th.rows.len() > 1 {
                                        let c = col()
                                            .w_full()
                                            .child(row)
                                            .child(separator(th.rows.len() as u32 - 1, &t));
                                        // The list eases its own rows, not one inside them.
                                        if s.saved_glide.contains(&th.rows[r].ts) {
                                            c.fold_glide(Motion::row_growth())
                                        } else {
                                            c
                                        }
                                    } else {
                                        row
                                    }
                                }
                            }
                        }
                    },
                )
                .virtual_sticky_headers(headers)
                .on_visible_rows(move |s: &mut State, range| {
                    let rows = s.thread_shown().map(|th| th.rows.as_slice());
                    s.shown_replies = messages::shown_rows(&items, rows.unwrap_or(&[]), range);
                    false
                }),
        )
        .children(clearance)
}

/// "N replies" and a rule, under the root.
fn separator(replies: u32, t: &Theme) -> El {
    row()
        .key("thread-separator")
        .w_full()
        .h(THREAD_SEPARATOR_H)
        .my(THREAD_SEPARATOR_MARGIN)
        .px(GUTTER)
        .gap(THREAD_SEPARATOR_GAP)
        .center_y()
        .child(
            text(reply_label(replies))
                .font(TextStyle::new(THREAD_CHANNEL_FONT, 400.0))
                .color(t.text_tertiary),
        )
        // An explicit stretch: a bare grow-1 child collapses under `center_y`.
        .child(
            el().key("thread-separator-rule")
                .grow(1.0)
                .shrink()
                .h(THREAD_SEPARATOR_RULE)
                .fill(t.divider),
        )
}
