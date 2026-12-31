//! One message row: of the open conversation's lists, and of the views.

use super::{
    Pane, Slot, State, compact_row, day_chip, files, icons,
    inline::{NO_HITS, content, keyword_ranges, large, named},
    message_actions,
    message_parts::{edit_box, failed_line, new_divider},
    motion::Motion,
    profile, reactions, reply_bar,
    switcher::{fade_through, fade_through_slot},
    system_row::system_row,
    theme::*,
    theme_offer, thread_line, toolbar_room,
};
use rune::{Color, El, Mods, TextStyle, Transition, Tx, col, el, icon, row, text};
use slack_core::{MessageLayout, MessageRow, SendState, has_links, starts_with_paragraph};
use std::time::Duration;

/// One message row of `pane`'s list.
pub(super) fn message(s: &State, m: &MessageRow, t: &Theme, pane: Pane) -> El {
    if let Some(run) = &m.run {
        return system_row(s, m, run, t, pane);
    }
    row_in(s, m, t, Some(pane))
}

/// A message row of a view (Unreads): the text only. It belongs to no list of the open
/// conversation, so it has no toolbar, edit, reactions, files or day line.
pub(super) fn view_message(s: &State, m: &MessageRow, t: &Theme) -> El {
    row_in(s, m, t, None)
}

fn row_in(s: &State, m: &MessageRow, t: &Theme, list: Option<Pane>) -> El {
    // A view row is named by the press target around it, so its plain text is not read again.
    let quiet = list.is_none();
    let hush = |e: El| if quiet { e.a11y_hidden() } else { e };
    // The view row's pane only scopes keys it never uses.
    let pane = list.unwrap_or(s.pane(Slot::Channel));
    // Only the rows whose saved toggle or fold plays carry the height glide (a view row sits in no
    // growth stack). A row that changes in a commit that is not animated lands whole.
    let glide = list.is_some() && s.conv_ui(pane).saved_glide.contains(&m.ts);
    // A card of the Threads view has its rows' actions, and none of the list's day lines.
    let card = list.is_some_and(Pane::is_card);
    // A press on a control, its padding and disabled parts too, must not open the card.
    let held_in = |e: El| {
        if card {
            e.on_background_press(|_: &mut State| {})
        } else {
            e
        }
    };
    let mut c = col().w_full();
    // Compact: the time in a column of its own, the name in front of the text.
    let compact = s.settings.layout == MessageLayout::Compact;
    let inset = content_inset(s.settings.layout, s.settings.clock);
    let line_start = if compact { inset } else { GUTTER };
    if let (Some(label), false) = (m.day_label(s.today), card || list.is_none()) {
        c = c.child(day_chip::line(&label, line_start, t).key("day-line"));
    }
    if m.new_divider && list.is_some() && !card {
        c = c.child(new_divider(line_start, t).key("new-divider-row"));
    }
    // The text swaps for the edit field and back (D16).
    let editing = s
        .editing
        .as_ref()
        .filter(|e| list.is_some() && e.pane == pane && e.ts == m.ts);
    // The edit box opening or closing eases the row's height. Typing in it does not (the field
    // asks for an instant commit). Of the other rows only the last saved or folded ones have the glide.
    let editing_glide =
        list.is_some() && s.conv_ui(pane).edit_glide.as_deref() == Some(m.ts.as_str());
    if editing.is_some() || editing_glide || glide {
        c = c.fold_glide(Motion::row_growth());
    }
    let mut text_col = col().w(0.0).grow(1.0).shrink().min_w(0.0);
    // A reply also sent to the channel says where it came from (D22).
    let broadcast = m.broadcast && list.is_some_and(Pane::is_channel);
    // The name in front of the first paragraph; else, in compact, on a line of its own.
    let large_emoji = m.only_emoji && s.settings.large_emoji;
    // Large emoji have a line of their own: the name stays level with the time.
    let inline_name = compact
        && m.show_header
        && editing.is_none()
        && !broadcast
        && !large_emoji
        && starts_with_paragraph(&m.spans);
    let own_name = compact && m.show_header && editing.is_none() && !inline_name;
    let lead = if compact {
        let line = if own_name { NAME_LINE_H } else { BODY_LINE_H };
        compact_row::time(s, m, list, pane, line, t)
    } else if m.show_header {
        profile::avatar_lead(s, m, pane, AVATAR, t)
    } else {
        lead_time(s, m, list, pane, t)
    };
    let lead = hush(lead);
    if own_name {
        text_col = text_col.child(profile::author_name(s, m, pane, quiet, t).key("name"));
    }
    // Editing replaces the name line: the box starts at the avatar's top.
    if m.show_header && !compact {
        let name = row()
            .mt(-NAME_LIFT)
            .w_full()
            .gap(TIMESTAMP_GAP)
            .center_y()
            .child(profile::author_name(s, m, pane, quiet, t))
            .child(compact_row::time_of(m.header_time(), m, t));
        text_col = text_col.child(if list.is_some() && m.edit_doc.is_some() {
            // Yours: the line fades out as the box opens and back in as it closes.
            fade_through_slot(editing.is_none().then(|| ("name".to_string(), name)))
                .key("name-slot")
        } else {
            name.key("name")
        });
    }
    if broadcast {
        text_col = text_col.child(thread_line::line(m, pane, t));
    }
    let tint = list.and_then(|p| super::jump::tint(s, p, m, t));
    let hits = keyword_ranges(m);
    // The message menu, as on More: a sent row of a list, not the one being edited.
    let menu = list.filter(|_| m.send_state == SendState::Sent && editing.is_none());
    let body = match editing {
        Some(e) => held_in(fade_through("edit", edit_box(s, e, t))),
        None => {
            let spans = m
                .spans
                .iter()
                .enumerate()
                .map(|(i, sp)| (sp, hits.get(i).map_or(NO_HITS, |h| h.as_slice())));
            let flash = tint.is_some();
            let words = if inline_name {
                named(s, m, pane, spans, flash, t)
            } else if large_emoji {
                large(s, spans, m.edited, t)
            } else {
                content(s, spans, m.edited, false, flash, t)
            };
            fade_through(
                "view",
                col().children(words.into_iter().map(|e| match menu {
                    Some(pane) => link_menus(e, pane, &m.ts),
                    None => e,
                })),
            )
        }
    };
    // A link stays reachable; so does a name in front of the text.
    let body = if has_links(&m.spans) || inline_name {
        body
    } else {
        hush(body)
    };
    text_col = text_col.child(body.w_full().key("body"));
    for (i, note) in m.notes.iter().enumerate().filter(|_| editing.is_none()) {
        text_col = text_col.child(
            text(*note)
                .key(format!("{}note{i}-{}", pane.prefix(), m.ts))
                .font(TextStyle::new(SECONDARY_FONT, 400.0))
                .color(t.text_secondary),
        );
    }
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
    if m.reply_count > 0 && list.is_some_and(Pane::is_channel) {
        text_col = text_col.child(reply_bar::bar(s, m, pane, t));
    }
    if let (SendState::Failed, Some(id), Some(pane)) = (m.send_state, m.local_id, list) {
        let place = match (pane.slot, s.thread_shown(pane)) {
            (Slot::Thread, Some(th)) => format!("Thread in {}", th.title),
            (Slot::Card(id), _) => (s.card_item(&s.view, id))
                .map_or_else(String::new, |i| format!("Thread in {}", i.title)),
            (Slot::Channel, _) | (Slot::Thread, None) => s.conv(pane).channel_title.clone(),
        };
        let why = s.view_state().send_errors.get(&id).map(String::as_str);
        text_col = text_col.child(failed_line(id, why, &place, pane, t));
    }
    let (top, bottom) = if editing.is_some() {
        (EDIT_BAND_PAD, EDIT_BAND_PAD)
    } else if compact && m.show_header {
        (COMPACT_PAD_Y, COMPACT_PAD_Y)
    } else if compact {
        (COMPACT_FOLLOW_PAD_Y, COMPACT_FOLLOW_PAD_Y)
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
    let row_hover = if m.saved || m.pinned_by.is_some() {
        t.row_hover_tinted
    } else {
        t.row_hover
    };
    // The pointer is on the open menu, or the row has the keyboard focus: the row keeps its
    // hover fill itself.
    let held = list.is_some()
        && (s.menu_is_for(pane, &m.ts)
            || s.picker.as_ref().is_some_and(|p| p.is_for(pane, &m.ts))
            || s.is_message_focused(pane, &m.ts));
    let lit = |e: El, c: Color| if held { e.fill(c) } else { e.group_fill(c) };
    let backdrop = if editing.is_some() {
        backdrop.fill(t.row_editing)
    } else if list.is_some() {
        lit(backdrop, row_hover)
    } else {
        // A view row sits in a press target that draws the hover.
        backdrop
    };
    // Under the jump's tint the hover above hardly shows: the tint carries one of its own, which
    // fades out with it and leaves the row's.
    let tint = tint.map(|tint| {
        if editing.is_some() {
            return tint;
        }
        let over = el()
            .key("flash-hover")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .fill(Color::TRANSPARENT);
        tint.child(lit(over, t.row_hover_flash))
    });
    // The slot keeps its place so the label fades and the row eases its height on one start and
    // one curve; a view row has no animated commit, so it just shows or not.
    let saved_slot = saved_slot(m, list, inset, t, glide);
    let pinned_label = m
        .pinned_by
        .as_ref()
        .map(|by| hush(super::pins::pinned_label(m, by, list, inset, t)));
    let saved_slot = hush(saved_slot);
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
    let toolbar = list.and_then(|_| message_actions::toolbar(s, m, t, pane).map(held_in));
    let focused = list.is_some() && s.is_message_focused(pane, &m.ts);
    // A toolbar follows its row, which reports where it is also while it is out of sight and
    // has none, where its place depends on that at all. From its row's top or lower it lies over
    // the next one, and higher than it reaches over those before: this row is raised for it, the
    // hovered or held one only, so that a fading one takes no pointer from another.
    let follows = list.is_some_and(|p| s.places_toolbars(p, &m.ts) && s.toolbar_follows(p));
    let hovered = || {
        let h = s.conv_ui(pane).hover_msg.as_ref();
        h.is_some_and(|(p, t)| *p == pane && *t == m.ts)
    };
    let mut strip = None;
    if list.is_some()
        && (hovered() || held)
        && toolbar_room::toolbar_top(s, m, pane)
            .is_some_and(|top| top <= 0.0 || toolbar_room::rose_off(top))
    {
        c = c.paint_order(HOVERED_ORDER);
        let reach = list.filter(|_| toolbar.is_some());
        strip = reach.and_then(|p| toolbar_room::bridge(s, m, p));
    }
    let mut line = eased(col(), glide)
        .w_full()
        .hover_group()
        .hover_motion(fade, fade)
        .children(saved_band(m, list, t))
        .child(backdrop)
        .children(tint)
        .children(list.and_then(|p| super::jump::anchor(s, p, m)))
        .children(focused.then(|| focus_bar(t)))
        .children(pinned_label)
        .child(saved_slot)
        .child(eased(message_line, glide))
        .children(strip)
        .children(toolbar);
    if !quiet {
        let label = if list.is_some_and(Pane::is_channel) {
            m.channel_a11y_label(s.today)
        } else {
            m.a11y_label(s.today)
        };
        let label = s.view_state().send_label(label, m.local_id);
        line = line.role("article").label(label);
    }
    if m.pinned_by.is_some() {
        line = line.fill(t.pinned_row);
    }
    // A screen reader is on the message only while no element has the real focus.
    if focused && !s.frame.real_focus {
        line = line.a11y_focused();
    }
    if list.is_some()
        && (s.conv_ui(pane).msg_focus.as_ref()).is_some_and(|(p, _, ts)| *p == pane && *ts == m.ts)
    {
        line = line.on_focus_within_change(move |s: &mut State, within, tx| {
            s.row_focus_within(pane, within, tx)
        });
    }
    if let Some(pane) = menu.filter(|_| focused || s.reader_on.get()) {
        line = message_actions::reader_actions(s, m, pane, line);
    }
    if follows {
        let ts = m.ts.clone();
        line = line
            .on_layout_tx(move |s: &mut State, rect, tx: &mut Tx| s.row_moved(pane, &ts, rect, tx));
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
        line = line.on_hover_change(move |s: &mut State, inside: bool, tx: &mut Tx| {
            if inside {
                s.hover_row(pane, ts.clone(), tx);
            }
        });
    }
    if list.is_some_and(Pane::is_channel) && m.send_state == SendState::Sent {
        let (channel, ts) = (
            s.pane_channel(pane).unwrap_or_default().to_string(),
            m.ts.clone(),
        );
        line = line.on_press_with(Mods::ALT, move |s: &mut State| s.mark_unread(&channel, &ts));
    }
    // Sending: dimmed until the real message replaces it (D7).
    if m.send_state == SendState::Pending {
        line = line.opacity(PENDING_OPACITY);
        line = line.children(list.map(|pane| sending_mark(pane, &m.ts, t)));
    }
    let c = c.child(line.key(super::right_click::line_key(pane, &m.ts)));
    // What the arrows scroll into view.
    if card {
        c.key(format!("card-{}", m.ts))
    } else {
        c
    }
}

/// The empty avatar column of a message that follows another: the time in it on hover. It takes
/// no height and the time lies over the row, so nothing moves.
fn lead_time(s: &State, m: &MessageRow, list: Option<Pane>, pane: Pane, t: &Theme) -> El {
    let time = || compact_row::time_of(m.lead_time(), m, t).key("lead-time");
    let line = compact_row::follow_up(s, m, list, pane, time).map(|time| {
        row()
            .pin(Some(0.0), None, Some(0.0), None)
            .h(BODY_LINE_H)
            .center_y()
            .child(time)
    });
    col().w(AVATAR).h(0.0).children(line)
}

/// "Sending…" at the right of the row's lower edge, half below it: it takes no room and lies in the
/// leading between this row's last line and what follows, so a full line stays readable. It fades
/// in only once the send takes long. The row's sentence says "sending" at once.
fn sending_mark(pane: Pane, ts: &str, t: &Theme) -> El {
    let fade_in = Motion::fade(Motion::MEDIUM, Motion::SENDING_AFTER);
    let fade_out = Motion::fade(Motion::INSTANT, Duration::ZERO);
    row()
        .key(format!("{}sending-{ts}", pane.prefix()))
        .a11y_hidden()
        .inert()
        .pin(None, None, Some(GUTTER), Some(-z(6.0)))
        .px(z(4.0))
        .radius(z(3.0))
        .fill(t.pane_bg)
        .transition(Transition::opacity())
        .transition_opacity_motion(fade_in, fade_out)
        .child(
            text("Sending…")
                .font(TextStyle::new(TIMESTAMP_FONT, 400.0))
                .color(t.text_tertiary),
        )
}

/// The mark of the keyboard's message: a bar at the row's leading edge, which moves nothing.
pub(super) fn focus_bar(t: &Theme) -> El {
    bar(t.focus_ring)
}

fn bar(color: Color) -> El {
    el().key("focus-bar")
        .pin(Some(0.0), Some(0.0), None, Some(0.0))
        .w(FOCUS_BAR_W)
        .fill(color)
}

/// The mark of a list's keyed row: the message list's bar in `color`. With `reader` a screen
/// reader is on the row too, as no element has the real focus. One place, so they cannot part.
pub(in crate::ui) fn keyed(row: El, reader: bool, color: Color) -> El {
    let row = row.child(bar(color));
    if reader { row.a11y_focused() } else { row }
}

/// Width of [`focus_bar`].
const FOCUS_BAR_W: f32 = 3.0;

/// Paint order of the hovered row whose toolbar reaches into the next row: over the other rows,
/// under the day chips.
pub(super) const HOVERED_ORDER: i16 = 1;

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
fn saved_slot(m: &MessageRow, list: Option<Pane>, inset: f32, t: &Theme, glide: bool) -> El {
    let slot = eased(col().key("saved-slot").w_full(), glide);
    if !m.saved {
        return slot;
    }
    let fade = Motion::fade(Motion::MEDIUM, Duration::ZERO);
    slot.child(
        saved_label(m, list, inset, t)
            .transition(Transition::opacity())
            .transition_opacity_motion(fade, fade),
    )
}

/// Slack's small "Saved for later" line above a saved message: a bookmark and the words, level
/// with the message text.
fn saved_label(m: &MessageRow, list: Option<Pane>, inset: f32, t: &Theme) -> El {
    let prefix = list.map_or("view-", Pane::prefix);
    row()
        .key(format!("{prefix}saved-label-{}", m.ts))
        .w_full()
        .h(SAVED_LABEL_H)
        .pl(inset)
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
