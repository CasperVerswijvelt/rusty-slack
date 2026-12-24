//! The message pane: channel header, status banners and the message list.

use super::{
    Pane, State,
    clickable::clickable,
    composer, day_chip, ephemeral, files, icons,
    inline::{NO_HITS, content, keyword_ranges},
    message_actions,
    message_parts::{edit_box, failed_line, new_divider},
    motion::Motion,
    profile, reactions,
    switcher::{fade_through, fade_through_slot, instant},
    theme::*,
    theme_offer, unread_bar,
};
use crate::ui::empty;
use rune::{
    Color, El, GrowthSpec, Mods, ScrollPos, ScrollSpec, Spring, TextStyle, Transition, Tx, col, el,
    icon, row, spacer, text,
};
use slack_core::{
    ListItem, MessageRow, SendState, Status, UpdateNotice, ViewState, header_items, list_items,
    reply_label,
};
use std::borrow::Cow;
use std::ops::Range;
use std::sync::Arc;
use std::time::Duration;

const PLACEHOLDER_ROWS: usize = 8;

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
        return ("loading", placeholders(t));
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
                    MESSAGE_HEADER_H,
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

/// One message row of `pane`'s list.
pub(super) fn message(s: &State, m: &MessageRow, t: &Theme, pane: Pane) -> El {
    row_in(s, m, t, Some(pane))
}

/// A message row of a view (Unreads, Threads): the text only. It belongs to no list of the open
/// conversation, so it has no toolbar, edit, reactions, files or day line.
pub(super) fn view_message(s: &State, m: &MessageRow, t: &Theme) -> El {
    row_in(s, m, t, None)
}

fn row_in(s: &State, m: &MessageRow, t: &Theme, list: Option<Pane>) -> El {
    // The view row's pane only scopes keys it never uses.
    let pane = list.unwrap_or(Pane::Channel);
    // Only the rows whose saved toggle or fold plays carry the height glide (a view row sits in no
    // growth stack). A row that changes in a commit that is not animated lands whole.
    let glide = list.is_some() && s.saved_glide.contains(&m.ts);
    let mut c = col().w_full();
    if let (Some(label), Some(_)) = (m.day_label(s.today), list) {
        c = c.child(day_chip::line(&label, t).key("day-line"));
    }
    if m.new_divider && list.is_some() {
        c = c.child(new_divider(t).key("new-divider-row"));
    }
    let lead = if m.show_header {
        profile::avatar_lead(s, m, pane, AVATAR, t)
    } else {
        el().w(AVATAR)
    };
    // The text swaps for the edit field and back (D16).
    let editing = s
        .editing
        .as_ref()
        .filter(|e| list.is_some() && e.pane == pane && e.ts == m.ts);
    // The edit box opening or closing eases the row's height. Typing in it does not (the field
    // asks for an instant commit). Of the other rows only the last saved or folded ones have the glide.
    let editing_glide = list.is_some() && s.edit_glide.as_deref() == Some(m.ts.as_str());
    if editing.is_some() || editing_glide || glide {
        c = c.fold_glide(Motion::row_growth());
    }
    let mut text_col = col().w(0.0).grow(1.0).shrink().min_w(0.0);
    // Editing replaces the name line: the box starts at the avatar's top.
    if m.show_header {
        let name = row()
            .mt(-NAME_LIFT)
            .w_full()
            .gap(TIMESTAMP_GAP)
            .center_y()
            .child(profile::author_name(s, m, pane, t))
            .child(
                text(m.time_label.clone())
                    .font(TextStyle::new(TIMESTAMP_FONT, 400.0))
                    .color(t.text_tertiary),
            );
        text_col = text_col.child(if list.is_some() && m.edit_doc.is_some() {
            // Yours: the line fades out as the box opens and back in as it closes.
            fade_through_slot(editing.is_none().then(|| ("name".to_string(), name)))
                .key("name-slot")
        } else {
            name.key("name")
        });
    }
    // A reply also sent to the channel says where it came from (D22).
    if m.broadcast && list == Some(Pane::Channel) {
        text_col = text_col.child(
            text("replied to a thread")
                .font(TextStyle::new(SECONDARY_FONT, 400.0))
                .color(t.text_tertiary),
        );
    }
    let tint = list.and_then(|p| super::jump::tint(s, p, &m.ts, t));
    let hits = keyword_ranges(m);
    // The message menu, as on More: a sent row of a list, not the one being edited.
    let menu = list.filter(|_| m.send_state == SendState::Sent && editing.is_none());
    let body = match editing {
        Some(e) => fade_through("edit", edit_box(s, e, t)),
        None => {
            let words = content(
                s,
                m.spans
                    .iter()
                    .enumerate()
                    .map(|(i, sp)| (sp, hits.get(i).map_or(NO_HITS, |h| h.as_slice()))),
                m.edited,
                false,
                tint.is_some(),
                t,
            );
            fade_through(
                "view",
                col().children(words.into_iter().map(|e| match menu {
                    Some(pane) => link_menus(e, pane, &m.ts),
                    None => e,
                })),
            )
        }
    };
    text_col = text_col.child(body.w_full().key("body"));
    if list.is_some() {
        text_col = text_col.children(
            m.theme
                .filter(|_| editing.is_none())
                .map(|theme| theme_offer::offer(&m.ts, theme, pane, t)),
        );
        text_col = text_col.children(super::attachments::rich(s, m, t, pane, menu.is_some()));
        text_col = text_col.children(files::files(s, m, t, pane));
        text_col = text_col.children(reactions::bar(s, m, t, pane));
    }
    // In a thread the root's count is the separator row under it instead.
    if m.reply_count > 0 && list == Some(Pane::Channel) {
        text_col = text_col.child(replies_link(m, t));
    }
    if let (SendState::Failed, Some(id), Some(_)) = (m.send_state, m.local_id, list) {
        text_col = text_col.child(failed_line(id, t));
    }
    let (top, bottom) = if editing.is_some() {
        (EDIT_BAND_PAD, EDIT_BAND_PAD)
    } else if m.show_header {
        (HEADER_PAD_Y, HEADER_PAD_Y)
    } else {
        (z(3.15), z(3.15))
    };
    // The row's hover fill and toolbar follow its hover group: no state, no rebuild.
    let fade = Motion::fade(Motion::SHORT, Duration::ZERO);
    // `group_fill` works on a child of the group, not on the group itself.
    let backdrop = el()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .fill(Color::TRANSPARENT);
    let backdrop = if editing.is_some() {
        backdrop.fill(t.row_editing)
    } else if list.is_some()
        && (s.menu_is_for(pane, &m.ts)
            || s.picker.as_ref().is_some_and(|p| p.is_for(pane, &m.ts))
            || s.is_message_focused(pane, &m.ts))
    {
        // The pointer is on the open menu, or the row has the keyboard focus: the row keeps
        // its hover fill itself.
        backdrop.fill(t.row_hover)
    } else if list.is_some() {
        backdrop.group_fill(t.row_hover)
    } else {
        // A view row sits in a press target that draws the hover.
        backdrop
    };
    // The slot keeps its place so the label fades and the row eases its height on one start and
    // one curve; a view row has no animated commit, so it just shows or not.
    let saved_slot = saved_slot(m, list, t, glide);
    let pinned_label = m
        .pinned_by
        .as_ref()
        .map(|by| super::pins::pinned_label(m, by, list, t));
    let message_line = row()
        .w_full()
        .items_start()
        .px(GUTTER)
        .gap(AVATAR_GAP)
        .pt(top)
        .pb(bottom)
        .child(lead)
        .child(text_col);
    // The "Saved for later" label is part of the block: the hover fill and the toolbar start at
    // its top, and a pale band sits behind both.
    let toolbar = list.and_then(|_| message_actions::toolbar(s, m, t, pane));
    let mut line = eased(col(), glide)
        .role("article")
        .label(m.a11y_label.clone())
        .w_full()
        .hover_group()
        .hover_motion(fade, fade)
        .children(saved_band(m, list, t))
        .child(backdrop)
        .children(tint)
        .children(pinned_label)
        .child(saved_slot)
        .child(eased(message_line, glide))
        .children(toolbar);
    if m.pinned_by.is_some() {
        line = line.fill(t.pinned_row);
    }
    if let Some(pane) = menu {
        let ts = m.ts.clone();
        line = line.on_secondary_press(move |s: &mut State, p, tx: &mut Tx| {
            s.right_click_message(pane, &ts, (p.x, p.y), tx)
        });
    }
    // Option-click marks the message unread; a link, reaction or button inside takes its own press.
    if let (Some(pane), SendState::Sent) = (list, m.send_state) {
        let ts = m.ts.clone();
        // Only the row last entered and the one before build their toolbar. Neither is cleared
        // on leave, so the toolbar of the row just left still fades out with its hover group.
        line = line.on_hover_change(move |s: &mut State, inside: bool, _: &mut Tx| {
            if inside
                && s.hover_msg
                    .as_ref()
                    .is_none_or(|(p, t)| (*p, t) != (pane, &ts))
            {
                s.hover_prev = s.hover_msg.replace((pane, ts.clone()));
            }
        });
    }
    if list == Some(Pane::Channel) && m.send_state == SendState::Sent {
        let (channel, ts) = (
            s.pane_channel(pane).unwrap_or_default().to_string(),
            m.ts.clone(),
        );
        line = line.on_press_with(Mods::ALT, move |s: &mut State| s.mark_unread(&channel, &ts));
    }
    // Sending: dimmed until the real message replaces it (D7).
    if m.send_state == SendState::Pending {
        line = line.opacity(PENDING_OPACITY);
    }
    c.child(line.key(super::right_click::line_key(pane, &m.ts)))
}

/// Gives the links of a text of message `ts` their right-click.
pub(super) fn link_menus(e: El, pane: Pane, ts: &str) -> El {
    let ts = ts.to_string();
    e.on_link_secondary(move |s: &mut State, url, p, tx: &mut Tx| {
        s.open_link_menu(pane, &ts, url, (p.x, p.y), tx)
    })
}

/// The pale band behind a saved row: always there in a list, it fades in and out.
fn saved_band(m: &MessageRow, list: Option<Pane>, t: &Theme) -> Option<El> {
    if m.pinned_by.is_some() {
        return None;
    }
    let band = el()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .fill(t.saved_row);
    Some(match list {
        Some(_) => band
            .key("saved-band")
            .opacity(if m.saved { 1.0 } else { 0.0 })
            .opacity_motion(Motion::fade(Motion::MEDIUM, Duration::ZERO)),
        None => band.opacity(if m.saved { 1.0 } else { 0.0 }),
    })
}

/// A block whose size eases with the row's saved toggle (only that row's; others land whole).
fn eased(el: El, glide: bool) -> El {
    if glide {
        el.frame_motion(Motion::size(Motion::MEDIUM))
    } else {
        el
    }
}

/// Where the "Saved for later" line goes: it fades in and out and the row's height eases with it.
fn saved_slot(m: &MessageRow, list: Option<Pane>, t: &Theme, glide: bool) -> El {
    let slot = eased(col().key("saved-slot").w_full(), glide);
    if !m.saved {
        return slot;
    }
    let fade = Motion::fade(Motion::MEDIUM, Duration::ZERO);
    slot.child(
        saved_label(m, list, t)
            .transition(Transition::opacity())
            .transition_opacity_motion(fade, fade),
    )
}

/// Slack's small "Saved for later" line above a saved message: a bookmark and the words, level
/// with the message text.
fn saved_label(m: &MessageRow, list: Option<Pane>, t: &Theme) -> El {
    let prefix = list.map_or("view-", Pane::prefix);
    row()
        .key(format!("{prefix}saved-label-{}", m.ts))
        .w_full()
        .h(SAVED_LABEL_H)
        .pl(GUTTER + AVATAR + AVATAR_GAP)
        .pt(z(2.0))
        .gap(z(4.0))
        .center_y()
        .child(icon(&icons::BOOKMARK_FILLED, SAVED_LABEL_GLYPH).color(t.danger))
        .child(
            text("Saved for later")
                .font(TextStyle::new(SAVED_LABEL_FONT, 400.0))
                .color(t.text_tertiary),
        )
}

/// "N replies" under a thread's root: opens the thread pane.
fn replies_link(m: &MessageRow, t: &Theme) -> El {
    let ts = m.ts.clone();
    clickable(
        row()
            .key(format!("replies-{}", m.ts))
            .role("button")
            .radius(z(3.0))
            .child(
                text(reply_label(m.reply_count))
                    .font(TextStyle::new(SECONDARY_FONT, 600.0))
                    .color(t.link),
            ),
        t.hover_pane,
        Some(move |s: &mut State| s.open_thread(&ts)),
    )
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
