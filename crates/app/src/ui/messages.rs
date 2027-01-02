//! The message pane: channel header, status banners and the message list.

use super::{
    Pane, State, banners, compact_row, composer, composer_room, day_chip, ephemeral, latest_pill,
    motion::Motion,
    switcher::{covered, fade_through, instant},
    theme::*,
    unread_bar,
};
use crate::ui::empty;
use rune::{
    El, GrowthSpec, ScrollPos, ScrollSpec, Spring, Transition, Tx, VisibleRows, col, el, row,
};
use slack_core::{ListItem, MessageRow, Status, feed_label, header_items, list_items};
use std::borrow::Cow;
use std::ops::Range;
use std::sync::Arc;

pub(super) use super::message_row::{link_menus, message, view_message};

pub(super) const PLACEHOLDER_ROWS: usize = 8;

/// Key of the message list's scroll viewport.
pub(super) const LIST_KEY: &str = "message-list";

/// Key of the element around channel `id`'s content: the scope the jump centres its row in.
pub(super) fn scope_key(id: &str) -> String {
    format!("channel-{id}")
}

/// `composer` sits under the list: the open conversation's, when there is one.
pub(super) fn pane(s: &State, pane: Pane, t: &Theme, composer: Option<El>) -> El {
    let conv = s.conv(pane);
    let mut c = col()
        .key("pane")
        .w_full()
        .h_full()
        .fill(t.pane_bg)
        .child(super::channel_header::header(s, pane, t))
        .child(el().w_full().h(CHROME_BORDER).fill(t.divider))
        .child(super::bookmarks::bar(s, pane, t));
    c = c.child(banners::slot(s, s.view_state(), t));
    // Under the "Files and links" tab the messages and the box stay laid out, out of sight and
    // reach: their scroll position and draft are there on return.
    let files = s.files_tab(pane);
    let mut conversation = col().key("conversation").w_full().grow(1.0).min_h(0.0);
    conversation = conversation.child(
        // Opening a channel swaps its content instantly, on purpose: Slack switches channels
        // without a fade. State changes inside one channel (loading to messages) fade through.
        instant(
            scope_key(conv.selected.as_deref().unwrap_or("none")),
            body(s, pane, t),
        )
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        // Moves with the banner above it: same start, curve and duration.
        .frame_motion(Motion::size(Motion::MEDIUM)),
    );
    // The toast sits above the box and its notice, or above the bar in its place.
    let boxed = match (s.composer_bar(pane), &conv.dm_notice) {
        (Some(bar), _) => super::join_bar::card_key(bar).into(),
        (None, Some(notice)) => super::dm_notice::key(notice),
        (None, None) => "composer".to_string(),
    };
    let anchor = (composer.is_some() && !files).then_some(boxed);
    let c = super::pending_files::drop_target(s, t, pane, c);
    // Not `hidden`: a list pinned to its end does not survive that in Rune.
    let tab = files.then(|| {
        fade_through("channel-files", super::channel_files::pane(s, pane, t)).pin(
            Some(0.0),
            Some(0.0),
            Some(0.0),
            Some(0.0),
        )
    });
    // Keyed per conversation and whole at once: an element that stays over a switch would glide
    // from the old bars' height to the new one. In one conversation it moves with the banner.
    let area = col()
        .key(format!(
            "area-{}",
            conv.selected.as_deref().unwrap_or("none")
        ))
        .transition(Transition::none())
        .mount_whole()
        .frame_motion(Motion::size(Motion::MEDIUM))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(covered(conversation.children(composer), files))
        .children(tab);
    // Before the toast: that paints over it.
    let latest = (anchor.as_deref()).map(|a| latest_pill::slot(s, t, pane, a));
    c.child(area)
        .children(latest)
        .child(super::toast::slot(s, t, anchor.as_deref()))
}

fn body(s: &State, pane: Pane, t: &Theme) -> El {
    let (id, content) = body_content(s, pane, t);
    let slot = fade_through(id, content).w_full().grow(1.0).min_h(0.0);
    // The unread bar lies over the list and takes no room from it.
    let slot = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(slot)
        .children(unread_bar::bar(s, pane, t));
    composer_room::top(composer::under_box(slot, 0.0), pane)
}

fn body_content(s: &State, pane: Pane, t: &Theme) -> (&'static str, El) {
    let (v, status) = (s.conv(pane), &s.view_state().status);
    let own_reply = v.ephemerals.iter().any(|r| r.thread.is_none());
    if v.messages.is_empty() && (*status == Status::Loading || v.history_pending && !own_reply) {
        return ("loading", compact_row::placeholders(s, t));
    }
    if v.selected.is_none() {
        return (
            "empty",
            empty::message("select-channel", "Select a channel", t),
        );
    }
    if v.messages.is_empty() && *status == Status::Ready && v.latest_known && !own_reply {
        return (
            "no-messages",
            empty::message("no-messages-text", "No messages yet", t),
        );
    }
    let t = *t;
    // Opening another channel remounts this (see `pane`): a fresh viewport at the bottom.
    // Rune wants a growth stack under a stick-bottom virtual list. `Spring::NONE`: no easing.
    let growth = GrowthSpec {
        spring: Spring::NONE,
        ..GrowthSpec::default()
    };
    // A chip for each day, a sticky row of its own: the list rows are these items.
    let items = Arc::new(list_items(&v.messages));
    let headers = header_items(&items);
    let (end_pad, clearance) = list_end(s, pane);
    // Only keyboard focus: a jump or an edit box keeps its place as without the bar.
    let focus_cover = s
        .conv_ui(pane)
        .msg_focus
        .as_ref()
        .map_or(0.0, |_| s.unread_bar_cover(pane));
    let list = col()
        .w_full()
        .grow(1.0)
        .key(LIST_KEY)
        .role("feed")
        .label(feed_label(&v.channel_title, false))
        .on_layout(move |s: &mut State, r: [f32; 4]| s.list_moved(pane, r))
        // A row revealed by the keyboard stops below the stuck chip (and the unread bar), not
        // under it.
        .scroll_margin(day_chip::CLEAR_OF_CHIP + focus_cover)
        // A jumped window with newer messages does not stick to its end: the pages loaded
        // there land below the reader without moving the view.
        .scroll(ScrollSpec {
            stick_bottom: !v.has_newer,
        })
        .on_mount(move |s: &mut State, tx: &mut Tx| {
            s.flash_list_mounted(pane, tx);
            s.arm_midnight(tx);
        })
        .on_unmount({
            let team = s.view_state().team_id.clone();
            move |s: &mut State, tx: &mut Tx| {
                s.list_unmounted(&team, pane);
                tx.live_only();
            }
        })
        // Reports on a change only, and never rebuilds the view.
        .on_at_bottom_if(move |s: &mut State, at| {
            s.list_at_bottom(pane, at);
            false
        })
        // Near the top is read from the offset, not from Rune's flip report: after an older page
        // lands the offset changes again, so a short page that leaves the list near the top
        // asks for the next one.
        .on_scroll_offset_state(move |s: &mut State, pos: ScrollPos, tx: &mut Tx| {
            s.conv_ui_mut(pane).list_from_end = f64::from(pos.max[1] - pos.offset[1]);
            s.list_near_top(pane, pos.offset[1] < LOAD_OLDER_DISTANCE);
            let end = pos.max[1] - LOAD_NEWER_DISTANCE;
            s.list_at_end(pane, pos.max[1] > 0.0 && pos.offset[1] >= end);
            if !s.pill_placed(pane, pos) {
                tx.live_only();
            }
        })
        .child(
            col()
                .key("rows")
                .w_full()
                .pb(end_pad)
                .growth(growth)
                .selection_group(true)
                .virtual_rows(
                    items.len() + usize::from(own_reply),
                    compact_row::estimate(s, MESSAGE_HEADER_H),
                    {
                        let items = items.clone();
                        move |s: &State, i| match items.get(i) {
                            None => Cow::Owned(ephemeral::key(pane)),
                            Some(&ListItem::Message(r)) => {
                                Cow::Borrowed(s.conv(pane).messages[r].key())
                            }
                            Some(&ListItem::Day { day, .. }) => {
                                Cow::Owned(day_chip::key(pane, day))
                            }
                        }
                    },
                    {
                        let items = items.clone();
                        move |s: &State, i| match items.get(i) {
                            None => ephemeral::rows(s, &t, pane, None),
                            Some(&ListItem::Message(r)) => {
                                let conv = s.conv(pane);
                                let m = message(s, &conv.messages[r], &t, pane);
                                // An older page can take this row's header off: the row below
                                // holds the view, so what is read stays.
                                if r == 0 && conv.has_older {
                                    m.no_scroll_anchor()
                                } else {
                                    m
                                }
                            }
                            Some(&ListItem::Day { day, .. }) => day_chip::jump_row(
                                pane,
                                day_chip::key(pane, day),
                                day,
                                &items[i].chip_label(s.today).unwrap_or_default(),
                                s.unread_bar_cover(pane),
                                &t,
                            ),
                        }
                    },
                )
                .virtual_sticky_headers(headers)
                // What the composer covers is not seen.
                .visible_rows_inset(0.0, COMPOSER_OVERLAP)
                .on_visible_rows_detail({
                    let items = items.clone();
                    move |s: &mut State, seen: VisibleRows| {
                        let newest = newest_shown(&items, &s.conv(pane).messages, seen.overlapping);
                        s.pill_seen(pane, newest)
                    }
                })
                .on_visible_rows(move |s: &mut State, range| {
                    let shown = shown_rows(&items, &s.conv(pane).messages, range);
                    s.channel_rows_shown(pane, shown)
                }),
        )
        .children(clearance);
    // The swap re-keys its content with this id: the list keeps its own key.
    (LIST_KEY, s.landing(pane, list))
}

/// The ts of the messages among the list items `range` of a list of `rows`.
pub(super) fn shown_rows(
    items: &[ListItem],
    rows: &[Arc<MessageRow>],
    range: Range<usize>,
) -> Vec<String> {
    let end = range.end.min(items.len());
    let items = items.get(range.start..end).unwrap_or(&[]).iter();
    items
        .filter_map(|i| match i {
            ListItem::Message(r) => rows.get(*r),
            ListItem::Day { .. } => None,
        })
        // A run's row shows each of its messages.
        .flat_map(|m| m.all_ts().map(str::to_string))
        .collect()
}

/// The ts of the last message among the list items `range` of a list of `rows`.
pub(super) fn newest_shown(
    items: &[ListItem],
    rows: &[Arc<MessageRow>],
    range: Range<usize>,
) -> Option<String> {
    let end = range.end.min(items.len());
    let items = items.get(range.start..end).unwrap_or(&[]).iter();
    items.rev().find_map(|i| match i {
        ListItem::Message(r) => rows.get(*r).map(|m| m.ts.clone()),
        ListItem::Day { .. } => None,
    })
}

/// How a list under its composer ends: the growth stack's bottom padding, and what follows the
/// stack in the viewport. Rune takes a pinned list's new extent at once when something follows
/// the stack, which an opening edit box needs to grow upwards (`edit_motion.rs`), and follows the
/// drawn rows when nothing does, which a saved toggle needs so that no row jumps
/// (`saved_motion.rs`). A thread opening or closing needs that too: the rows wrap anew.
/// So the composer's room (`COMPOSER_OVERLAP`) is an element of its own,
/// except from a saved toggle, a fold or a thread until an edit box opens or closes or another conversation
/// opens. Anything else that ends a list is a row of it.
pub(super) fn list_end(s: &State, pane: Pane) -> (f32, Option<El>) {
    let ui = s.conv_ui(pane);
    if !ui.saved_glide.is_empty() || ui.pane_turned {
        (COMPOSER_LIST_PAD + COMPOSER_OVERLAP, None)
    } else {
        let room = el().key("composer-clearance").w_full().h(COMPOSER_OVERLAP);
        (COMPOSER_LIST_PAD, Some(room))
    }
}

pub(super) fn placeholders(t: &Theme) -> El {
    // A narrow pane cuts the bars short.
    let bar = |w: f32| {
        el().w(w)
            .max_w_full()
            .h(z(9.0))
            .radius(z(4.0))
            .fill(t.divider)
    };
    col()
        .w_full()
        .grow(1.0)
        // As a real row with a header starts, so nothing shifts when the rows come.
        .pt(HEADER_PAD_Y)
        .children((0..PLACEHOLDER_ROWS).map(|i| {
            row()
                .key(format!("placeholder-{i}"))
                .w_full()
                .h(MESSAGE_HEADER_H)
                .pl(GUTTER)
                .gap(AVATAR_GAP)
                .child(
                    el().size(AVATAR, AVATAR)
                        .radius(AVATAR_RADIUS)
                        .fill(t.divider),
                )
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .pr(GUTTER)
                        .gap(z(6.0))
                        .child(bar(z(90.0)))
                        .child(bar(z(220.0 + 30.0 * (i % 3) as f32))),
                )
        }))
}

#[cfg(test)]
mod tests {
    use super::super::Slot;
    use super::*;
    use rune::{Env, Runtime};

    /// The body keeps touching the banner while the banner appears: same start, curve and duration.
    #[test]
    fn body_moves_with_the_banner() {
        let view = |s: &State, _: &mut rune::Cx<State>| {
            pane(s, s.pane(Slot::Channel), &Theme::new(true), None)
        };
        let state = State::new(None, None, chrono_tz::Tz::UTC);
        let mut rt = Runtime::new(state, view, (800.0, 600.0), Env::new(true, 1.0));
        rt.frame(0.0);
        let rect = |rt: &Runtime<State>, key: &str| {
            rt.elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some(key))
                .map(|e| e.rect)
        };
        rt.update(|s, tx| {
            s.edit_view(|v| v.status = Status::Offline);
            tx.animated();
        });
        rt.frame(0.0);
        for step in 0..3 {
            let banner = rect(&rt, "banner-slot");
            let body = rect(&rt, "channel-none").expect("body");
            println!("step {step}: banner {banner:?} body {body:?}");
            let b = banner.expect("slot");
            assert!(
                (b[1] + b[3] - body[1]).abs() < 1.0,
                "body touches the banner slot: {b:?} {body:?}"
            );
            rt.frame(0.1);
        }
    }
}
