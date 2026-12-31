//! The thread pane, right of the channel: header, the root and its replies, and the reply
//! composer. Numbers in `slack-ui.md` ("Thread side pane"). The pane it sits in is `side_pane.rs`.

use super::{
    Pane, Slot, State, compact_row, composer, composer_room, day_chip, ephemeral, latest_pill,
    messages, motion::Motion, pending_files, side_pane, switcher::fade_through, theme::*,
};
use rune::{
    El, GrowthSpec, ScrollPos, ScrollSpec, Spring, TextStyle, Tx, VisibleRows, col, el, row, text,
};
use slack_core::{ListItem, ThreadView, feed_label, header_items, list_items, reply_label};
use std::borrow::Cow;
use std::sync::Arc;

/// Key of the reply list's scroll viewport: one per thread, so each opens at its newest reply.
pub(super) fn list_key(root: &str) -> String {
    format!("thread-list-{root}")
}

/// The pane's content. It stays while the pane closes (the thread that just closed is drawn),
/// and is empty until the first thread opens.
pub(super) fn view(s: &State, pane: Pane, t: &Theme) -> El {
    // Mounting in the other place (beside the channel, over it) keeps the reply composer's focus.
    let team = s.view_state().team_id.clone();
    let column = col()
        .key(scope_key())
        .w_full()
        .h_full()
        .fill(t.pane_bg)
        .on_mount(|s: &mut State, tx: &mut Tx| s.thread_mounted(tx))
        .on_unmount(move |s: &mut State, tx: &mut Tx| s.thread_unmounted(&team, tx.frame_id()));
    let Some(thread) = s.thread_shown(pane) else {
        return column;
    };
    // A thread's own window has no close button, and none to open one.
    let pane_of = s.window_thread().is_none();
    let close = pane_of.then(|| {
        let close = |s: &mut State| {
            s.close_thread();
            // New message stands over the composer `track_thread` focuses: its field takes it.
            s.focus_composer(s.pane(Slot::Channel));
            s.ask_uncovering_bar(s.pane(Slot::Channel));
        };
        side_pane::header_button(
            "thread-close",
            "Close thread",
            &super::icons::CLOSE_16,
            close,
            t,
        )
    });
    let own_window = pane_of.then(|| {
        let (channel, root) = (thread.channel.clone(), thread.root_ts.clone());
        let label = "Open thread in new window";
        side_pane::header_button(
            "thread-open-window",
            label,
            &super::icons::OPEN,
            move |s: &mut State, tx: &mut Tx| s.open_thread_window(&channel, &root, tx),
            t,
        )
    });
    let [bar, rule] = side_pane::header(
        "thread",
        "Thread",
        Some(&thread.title),
        [own_window, close],
        (pane_of && s.pane_full())
            .then(|| super::list_over::button(s, t))
            .flatten(),
        t,
    );
    let column = column
        .child(bar)
        .child(rule)
        .child(body(s, pane, thread, t))
        .children(composer::thread_view(s, pane, t));
    let anchor = match s.composer_bar(pane) {
        Some(bar) => super::join_bar::card_key(bar).to_string(),
        None => format!("{}composer", pane.prefix()),
    };
    let column = column.child(latest_pill::slot(s, t, pane, &anchor));
    pending_files::drop_target(s, t, pane, column)
}

/// The root and the replies. Until the replies are in, the root alone (from the channel list);
/// the replies fade in when they arrive.
fn body(s: &State, pane: Pane, thread: &ThreadView, t: &Theme) -> El {
    let (id, content) = if thread.rows.is_empty() {
        let root = s
            .conv(pane)
            .messages
            .iter()
            .find(|m| m.ts == thread.root_ts);
        let rows = col().w_full().children(root.into_iter().flat_map(|m| {
            // Nothing scrolls yet, so the day's chip is no sticky row but its line is drawn.
            let chip = m.day.zip(m.day_label(s.today)).map(|(day, label)| {
                day_chip::sticky_row(pane, day_chip::key(pane, day), &label, t)
            });
            chip.into_iter()
                .chain([messages::message(s, m, t, pane).key(row_key(&m.ts))])
        }));
        ("loading".to_string(), rows)
    } else {
        // The swap re-keys its content with this id: the list keeps its own key.
        (
            list_key(&thread.root_ts),
            list(s, pane, &thread.root_ts, thread.rows.len(), t),
        )
    };
    let slot = fade_through(id, content).w_full().grow(1.0).min_h(0.0);
    composer_room::top(composer::under_box(slot, THREAD_COMPOSER_MARGIN_TOP), pane)
}

/// Key of the pane: the scope the jump centres a reply in.
pub(super) fn scope_key() -> &'static str {
    "thread"
}

pub(super) fn row_key(ts: &str) -> String {
    format!("thread-{ts}")
}

fn list(s: &State, pane: Pane, root: &str, count: usize, t: &Theme) -> El {
    let t = *t;
    let growth = GrowthSpec {
        spring: Spring::NONE,
        ..GrowthSpec::default()
    };
    let rows = s
        .thread_shown(pane)
        .map(|th| th.rows.as_slice())
        .unwrap_or(&[]);
    debug_assert_eq!(rows.len(), count);
    let items = Arc::new(list_items(rows));
    let own_reply = s
        .conv(pane)
        .ephemerals
        .iter()
        .any(|r| r.thread.as_deref() == Some(root));
    let owned_root = root.to_string();
    let bottom_root = root.to_string();
    let (end_pad, clearance) = messages::list_end(s, pane);
    let headers = header_items(&items);
    let list = col()
        .w_full()
        .grow(1.0)
        .key(list_key(root))
        .role("feed")
        .label(feed_label(
            s.thread_shown(pane).map_or("", |th| th.title.as_str()),
            true,
        ))
        .on_layout(move |s: &mut State, r: [f32; 4]| s.list_moved(pane, r))
        .scroll_margin(day_chip::CLEAR_OF_CHIP)
        .scroll(ScrollSpec::stick_bottom())
        .on_scroll_offset_state(move |s: &mut State, pos: ScrollPos, tx: &mut Tx| {
            if !s.pill_placed(pane, pos) {
                tx.live_only();
            }
        })
        .on_mount(move |s: &mut State, tx: &mut Tx| s.flash_list_mounted(pane, tx))
        // Reports on a change only, and never rebuilds the view. Kept by root: a list that comes
        // back during its exit fade does not report again.
        .on_at_bottom_if(move |s: &mut State, at| {
            let bottoms = &mut s.conv_ui_mut(pane).thread_bottoms;
            bottoms.insert(bottom_root.clone(), at);
            s.report_thread_seen(pane);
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
                            let Some(th) = s.thread_shown(pane) else {
                                return Cow::Borrowed("");
                            };
                            let Some(&item) = items.get(i) else {
                                return Cow::Owned(ephemeral::key(pane));
                            };
                            match item {
                                ListItem::Message(r) => Cow::Owned(row_key(&th.rows[r].ts)),
                                ListItem::Day { day, .. } => Cow::Owned(day_chip::key(pane, day)),
                            }
                        }
                    },
                    {
                        let items = items.clone();
                        move |s: &State, i| {
                            let Some(th) = s.thread_shown(pane) else {
                                return el();
                            };
                            let Some(&item) = items.get(i) else {
                                return ephemeral::rows(s, &t, pane, Some(&owned_root));
                            };
                            match item {
                                ListItem::Day { day, .. } => day_chip::sticky_row(
                                    pane,
                                    day_chip::key(pane, day),
                                    &items[i].chip_label(s.today).unwrap_or_default(),
                                    &t,
                                ),
                                ListItem::Message(r) => {
                                    let row = messages::message(s, &th.rows[r], &t, pane);
                                    // The count of replies sits between the root and them.
                                    if r == 0 && th.rows.len() > 1 {
                                        let c = col()
                                            .w_full()
                                            .child(row)
                                            .child(separator(th.rows.len() as u32 - 1, &t));
                                        // The list eases its own rows, not one inside them.
                                        if s.conv_ui(pane).saved_glide.contains(&th.rows[r].ts) {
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
                .on_unmount({
                    let team = s.view_state().team_id.clone();
                    move |s: &mut State, tx: &mut Tx| {
                        s.list_unmounted(&team, pane);
                        tx.live_only();
                    }
                })
                .virtual_sticky_headers(headers)
                .visible_rows_inset(0.0, composer::hidden_under_box(THREAD_COMPOSER_MARGIN_TOP))
                .on_visible_rows_detail({
                    let items = items.clone();
                    move |s: &mut State, seen: VisibleRows| {
                        let rows = s.thread_shown(pane).map(|th| th.rows.as_slice());
                        let rows = rows.unwrap_or(&[]);
                        let newest = messages::newest_shown(&items, rows, seen.overlapping);
                        s.pill_seen(pane, newest)
                    }
                })
                .on_visible_rows(move |s: &mut State, range| {
                    let rows = s.thread_shown(pane).map(|th| th.rows.as_slice());
                    let shown = messages::shown_rows(&items, rows.unwrap_or(&[]), range);
                    s.conv_ui_mut(pane).shown_replies = shown;
                    s.check_clip_away()
                }),
        )
        .children(clearance);
    s.landing(pane, list)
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
