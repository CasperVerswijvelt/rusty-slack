//! The message pane: channel header, status banners and the message list.

use super::{
    Pane, State,
    clickable::clickable,
    compact_row, composer, day_chip, ephemeral, icons,
    motion::Motion,
    switcher::{fade_through, fade_through_slot, instant},
    theme::*,
    unread_bar,
};
use crate::ui::empty;
use rune::{
    Color, El, GrowthSpec, ScrollPos, ScrollSpec, Spring, TextStyle, Tx, col, el, icon, row,
    spacer, text,
};
use slack_core::{ListItem, MessageRow, Status, UpdateNotice, ViewState, header_items, list_items};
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
pub(super) fn pane(s: &State, t: &Theme, composer: Option<El>) -> El {
    let v = s.view_state();
    let mut c = col()
        .key("pane")
        .w_full()
        .h_full()
        .fill(t.pane_bg)
        .child(super::channel_header::header(s, v, t))
        .child(el().w_full().h(CHROME_BORDER).fill(t.divider))
        .child(super::bookmarks::bar(s, t));
    let banner = match &v.status {
        _ if s.signin_failed => Some((
            "banner-signin",
            banner(
                "banner-signin",
                "alert",
                s.signin_failed_text,
                t.danger,
                t.on_danger,
                Some(("Dismiss", |s: &mut State| s.signin_failed = false)),
                t,
            ),
        )),
        Status::Offline => Some((
            "banner-offline",
            banner(
                "banner-offline",
                "alert",
                "Offline, showing cached messages",
                t.highlight_yellow,
                t.text_body,
                RETRY,
                t,
            ),
        )),
        Status::Error(msg) => Some((
            "banner-error",
            banner(
                "banner-error",
                "alert",
                msg,
                t.danger,
                t.on_danger,
                RETRY,
                t,
            ),
        )),
        // The live connection is down: the same banner, no button (D21).
        _ if v.connecting_banner => Some((
            "banner-connecting",
            banner(
                "banner-connecting",
                "status",
                "Connecting to Slack",
                t.highlight_yellow,
                t.text_body,
                None,
                t,
            ),
        )),
        // Lowest priority: the notice only shows when nothing else needs the slot (D3).
        _ => s
            .updates
            .as_ref()
            .and_then(|u| u.notice())
            .map(|n| ("banner-update", update_banner(n, t))),
    };
    c = c.child(
        fade_through_slot(banner.map(|(id, b)| (id.to_string(), b)))
            .key("banner-slot")
            .w_full(),
    );
    c = c.child(
        // Opening a channel swaps its content instantly, on purpose: Slack switches channels
        // without a fade. State changes inside one channel (loading to messages) fade through.
        instant(
            scope_key(v.selected.as_deref().unwrap_or("none")),
            body(s, v, t),
        )
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        // Moves with the banner above it: same start, curve and duration.
        .frame_motion(Motion::size(Motion::MEDIUM)),
    );
    // The toast sits above the box, or above the join bar in its place.
    let boxed = match s.join_bar(Pane::Channel) {
        Some(_) => "join-bar",
        None => "composer",
    };
    let anchor = composer.is_some().then_some(boxed);
    let c = super::pending_files::drop_target(s, t, Pane::Channel, c);
    c.children(composer).child(super::toast::slot(s, t, anchor))
}

/// A banner's button: its label and what it does.
type BannerButton = Option<(&'static str, fn(&mut State))>;

const RETRY: BannerButton = Some(("Try again", |s| s.retry()));

/// `role` is `alert` for a failure the user must hear (sign-in, offline, error), `status` for
/// a notice.
fn banner(
    key: &'static str,
    role: &'static str,
    msg: &str,
    fill: Color,
    color: Color,
    button: BannerButton,
    t: &Theme,
) -> El {
    let font = TextStyle::new(SECONDARY_FONT, 400.0);
    let bar = row()
        .key(key)
        .w_full()
        .px(GUTTER)
        .py(z(4.0))
        .gap(z(12.0))
        .center_y()
        .fill(fill)
        .role(role)
        .label(msg.to_string())
        .child(
            text(msg.to_string())
                .font(font)
                .color(color)
                .wrap()
                .min_w(0.0)
                .grow(1.0),
        );
    let Some((label, action)) = button else {
        return bar;
    };
    bar.child(clickable(
        row()
            .key(format!("{key}-retry"))
            .role("button")
            .px(z(8.0))
            .py(z(2.0))
            .radius(z(4.0))
            .fill(t.pane_bg)
            .child(
                text(label)
                    .font(TextStyle::new(SECONDARY_FONT, 600.0))
                    .color(t.text_strong),
            ),
        t.hover_pane,
        Some(action),
    ))
}

/// The update notice: the text, a "View release" link and a dismiss X, in a neutral blue bar.
fn update_banner(n: UpdateNotice, t: &Theme) -> El {
    let ink = t.on_accent;
    let msg = n.text();
    let (version, url) = (n.version, n.url);
    let link = clickable(
        row()
            .key("banner-update-link")
            .role("link")
            .px(z(4.0))
            .radius(z(4.0))
            .child(
                text("View release")
                    .font(TextStyle::new(SECONDARY_FONT, 600.0))
                    .color(ink),
            ),
        t.hover_accent,
        Some(move |_: &mut State, tx: &mut Tx| {
            let _ = tx.open_url(&url);
        }),
    );
    let dismiss = clickable(
        row()
            .key("banner-update-dismiss")
            .role("button")
            .label("Dismiss update notice")
            .help("Dismiss update notice")
            .size(z(20.0), z(20.0))
            .radius(z(4.0))
            .center()
            .child(icon(&icons::CLOSE_14, z(10.0)).color(ink)),
        t.hover_accent,
        Some(move |s: &mut State| {
            if let Some(u) = &s.updates {
                u.dismiss(&version);
            }
        }),
    );
    banner("banner-update", "status", &msg, t.accent_blue, ink, None, t)
        .child(link)
        .child(spacer())
        .child(dismiss)
}

fn body(s: &State, v: &ViewState, t: &Theme) -> El {
    let (id, content) = body_content(s, v, t);
    let slot = fade_through(id, content).w_full().grow(1.0).min_h(0.0);
    // The unread bar lies over the list and takes no room from it.
    let slot = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(slot)
        .children(unread_bar::bar(s, t));
    composer::under_box(slot, composer::note_height(v.scheduled_in_channel))
}

fn body_content(s: &State, v: &ViewState, t: &Theme) -> (&'static str, El) {
    if v.messages.is_empty() && v.status == Status::Loading {
        return ("loading", compact_row::placeholders(s, t));
    }
    if v.selected.is_none() {
        return (
            "empty",
            empty::message("select-channel", "Select a channel", t),
        );
    }
    let own_reply = v.ephemerals.iter().any(|r| r.thread.is_none());
    if v.messages.is_empty() && v.status == Status::Ready && !own_reply {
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
    let (end_pad, clearance) = list_end(s);
    // Only keyboard focus: a jump or an edit box keeps its place as without the bar.
    let focus_cover = s.msg_focus.as_ref().map_or(0.0, |_| s.unread_bar_cover());
    let list = col()
        .w_full()
        .grow(1.0)
        .key(LIST_KEY)
        .on_layout(|s: &mut State, r: [f32; 4]| s.list_moved(Pane::Channel, r))
        // A row revealed by the keyboard stops below the stuck chip (and the unread bar), not
        // under it.
        .scroll_margin(day_chip::CLEAR_OF_CHIP + focus_cover)
        // A jumped window with newer messages does not stick to its end: the pages loaded
        // there land below the reader without moving the view.
        .scroll(ScrollSpec {
            stick_bottom: !v.has_newer,
        })
        .on_mount(|s: &mut State, tx: &mut Tx| {
            s.flash_list_mounted(Pane::Channel, tx);
            s.arm_midnight(tx);
        })
        // Reports on a change only, and never rebuilds the view.
        .on_at_bottom_if(|s: &mut State, at| {
            s.list_at_bottom(at);
            false
        })
        // Near the top is read from the offset, not from Rune's flip report: after an older page
        // lands the offset changes again, so a short page that leaves the list near the top
        // asks for the next one.
        .on_scroll_offset_state(|s: &mut State, pos: ScrollPos, tx: &mut Tx| {
            s.list_from_end = f64::from(pos.max[1] - pos.offset[1]);
            s.list_near_top(pos.offset[1] < LOAD_OLDER_DISTANCE);
            s.list_at_end(pos.max[1] > 0.0 && pos.offset[1] >= pos.max[1] - LOAD_NEWER_DISTANCE);
            tx.live_only();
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
                            None => Cow::Owned(ephemeral::key(Pane::Channel)),
                            Some(&ListItem::Message(r)) => {
                                Cow::Borrowed(s.view_state().messages[r].ts.as_str())
                            }
                            Some(&ListItem::Day { row, .. }) => Cow::Owned(day_chip::key(
                                Pane::Channel,
                                &s.view_state().messages[row].ts,
                            )),
                        }
                    },
                    {
                        let items = items.clone();
                        move |s: &State, i| match items.get(i) {
                            None => ephemeral::rows(s, &t, Pane::Channel, None),
                            Some(&ListItem::Message(r)) => {
                                message(s, &s.view_state().messages[r], &t, Pane::Channel)
                            }
                            Some(&ListItem::Day { day, row }) => day_chip::jump_row(
                                day_chip::key(Pane::Channel, &s.view_state().messages[row].ts),
                                day,
                                &items[i].chip_label(s.today).unwrap_or_default(),
                                s.unread_bar_cover(),
                                &t,
                            ),
                        }
                    },
                )
                .virtual_sticky_headers(headers)
                .on_visible_rows(move |s: &mut State, range| {
                    let shown = shown_rows(&items, &s.view.messages, range);
                    s.channel_rows_shown(shown)
                }),
        )
        .children(clearance);
    // The swap re-keys its content with this id: the list keeps its own key.
    (LIST_KEY, list)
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
            ListItem::Message(r) => rows.get(*r).map(|m| m.ts.clone()),
            ListItem::Day { .. } => None,
        })
        .collect()
}

/// How a list under its composer ends: the growth stack's bottom padding, and what follows the
/// stack in the viewport. Rune takes a pinned list's new extent at once when something follows
/// the stack, which an opening edit box needs to grow upwards (`edit_motion.rs`), and follows the
/// drawn rows when nothing does, which a saved toggle needs so that no row jumps
/// (`saved_motion.rs`). So the composer's room (`COMPOSER_OVERLAP`) is an element of its own,
/// except from a saved toggle or a fold until an edit box opens or closes or another conversation
/// opens. Anything else that ends a list is a row of it.
pub(super) fn list_end(s: &State) -> (f32, Option<El>) {
    if !s.saved_glide.is_empty() {
        (COMPOSER_LIST_PAD + COMPOSER_OVERLAP, None)
    } else {
        let room = el().key("composer-clearance").w_full().h(COMPOSER_OVERLAP);
        (COMPOSER_LIST_PAD, Some(room))
    }
}

pub(super) fn placeholders(t: &Theme) -> El {
    let bar = |w: f32| el().w(w).h(z(9.0)).radius(z(4.0)).fill(t.divider);
    col()
        .w_full()
        .grow(1.0)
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
                        .gap(z(6.0))
                        .child(bar(z(90.0)))
                        .child(bar(z(220.0 + 30.0 * (i % 3) as f32))),
                )
        }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};

    /// The body keeps touching the banner while the banner appears: same start, curve and duration.
    #[test]
    fn body_moves_with_the_banner() {
        let view = |s: &State, _: &mut rune::Cx<State>| pane(s, &Theme::new(true), None);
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
