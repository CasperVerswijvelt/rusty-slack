//! The message pane: channel header, status banners and the message list.

use super::{
    Editing, Pane, State, avatar,
    clickable::clickable,
    files, icons,
    inline::{NO_HITS, content},
    message_actions,
    modal::{self, Kind},
    motion::Motion,
    reactions,
    switcher::{fade_through, fade_through_slot, instant},
    theme::*,
};
use rune::{
    Color, El, GrowthSpec, Key, KeyEvent, Mods, ScrollPos, ScrollSpec, Spring, TextStyle, Tx,
    auto_grow, col, edit_access_opt, el, icon, row, spacer, text, text_input,
};
use slack_core::{
    ChannelKind, Command, MessageRow, SendState, Status, ViewState, initial, reply_label,
};
use std::borrow::Cow;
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
        .child(
            row()
                .key("channel-header")
                .w_full()
                .h(CHANNEL_HEADER_H)
                .center_y()
                .pl(CHANNEL_TITLE_INSET)
                .gap(z(6.0))
                .children(
                    v.selected_presence
                        .zip(v.selected.as_deref())
                        .map(|(p, id)| {
                            let d = avatar::Dot {
                                size: HEADER_DOT,
                                ring: 0.0,
                                ring_color: t.pane_bg,
                                away_ink: t.text_secondary,
                            };
                            avatar::dot(&format!("header-{id}"), p, d, t)
                        }),
                )
                .child(header_name(v, t)),
        )
        .child(el().w_full().h(HAIRLINE).fill(t.divider));
    let banner = match &v.status {
        _ if s.signin_failed => Some((
            "banner-signin",
            banner(
                "banner-signin",
                super::signin::FAILED_TEXT,
                t.danger,
                t.sidebar_selected_text,
                Some(("Dismiss", |s: &mut State| s.signin_failed = false)),
                t,
            ),
        )),
        Status::Offline => Some((
            "banner-offline",
            banner(
                "banner-offline",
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
                msg,
                t.danger,
                t.sidebar_selected_text,
                RETRY,
                t,
            ),
        )),
        // The live connection is down: the same banner, no button (D21).
        _ if v.connecting_banner => Some((
            "banner-connecting",
            banner(
                "banner-connecting",
                "Connecting to Slack",
                t.highlight_yellow,
                t.text_body,
                None,
                t,
            ),
        )),
        _ => None,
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
            body(v, t),
        )
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        // Moves with the banner above it: same start, curve and duration.
        .frame_motion(Motion::size(Motion::MEDIUM)),
    );
    let anchor = composer.is_some().then_some("composer");
    c.children(composer).child(super::toast::slot(s, t, anchor))
}

/// The conversation's name. A channel's is a button that opens its menu (Leave channel).
fn header_name(v: &ViewState, t: &Theme) -> El {
    let title = text(v.channel_title.clone())
        .font(TextStyle::new(CHANNEL_TITLE_FONT, 700.0))
        .color(t.text_strong);
    let channel = v
        .selected
        .as_deref()
        .and_then(|id| v.sections.iter().flat_map(|s| &s.rows).find(|r| r.id == id))
        .filter(|r| matches!(r.kind, ChannelKind::Channel | ChannelKind::PrivateChannel));
    let Some(channel) = channel else {
        return title;
    };
    let id = channel.id.clone();
    let pad = z(5.0);
    clickable(
        row()
            .key("header-name")
            .role("button")
            .label("Channel options")
            .gap(z(4.0))
            .px(pad)
            .py(z(3.0))
            .ml(-pad)
            .radius(MODAL_BUTTON_RADIUS)
            .center_y()
            .child(title)
            .child(icon(&icons::CHEVRON_DOWN, z(10.0)).color(t.text_strong)),
        t.hover_pane,
        Some(move |s: &mut State| s.open_channel_menu(&id)),
    )
}

/// A banner's button: its label and what it does.
type BannerButton = Option<(&'static str, fn(&mut State))>;

const RETRY: BannerButton = Some(("Try again", |s| s.retry()));

fn banner(
    key: &'static str,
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
        .child(text(msg.to_string()).font(font).color(color));
    let Some((label, action)) = button else {
        return bar;
    };
    bar.child(spacer()).child(clickable(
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

fn body(v: &ViewState, t: &Theme) -> El {
    let (id, content) = body_content(v, t);
    fade_through(id, content).w_full().grow(1.0).min_h(0.0)
}

fn body_content(v: &ViewState, t: &Theme) -> (&'static str, El) {
    if v.messages.is_empty() && v.status == Status::Loading {
        return ("loading", placeholders(t));
    }
    if v.selected.is_none() {
        return (
            "empty",
            col().w_full().grow(1.0).center().child(
                text("Select a channel")
                    .font(TextStyle::new(BODY_FONT, 400.0))
                    .color(t.text_tertiary),
            ),
        );
    }
    if v.messages.is_empty() && v.status == Status::Ready {
        return (
            "no-messages",
            col().w_full().grow(1.0).center().child(
                text("No messages yet")
                    .font(TextStyle::new(BODY_FONT, 400.0))
                    .color(t.text_tertiary),
            ),
        );
    }
    let t = *t;
    // Opening another channel remounts this (see `pane`): a fresh viewport at the bottom.
    // Rune wants a growth stack under a stick-bottom virtual list. `Spring::NONE`: no easing.
    let growth = GrowthSpec {
        spring: Spring::NONE,
        ..GrowthSpec::default()
    };
    let list = col()
        .w_full()
        .grow(1.0)
        .key(LIST_KEY)
        // A jumped window with newer messages does not stick to its end: the pages loaded
        // there land below the reader without moving the view.
        .scroll(ScrollSpec {
            stick_bottom: !v.has_newer,
        })
        .on_mount(|s: &mut State, tx: &mut Tx| s.flash_list_mounted(Pane::Channel, tx))
        // Reports on a change only, and never rebuilds the view.
        .on_at_bottom_if(|s: &mut State, at| {
            s.list_at_bottom(at);
            false
        })
        // Near the top is read from the offset, not from Rune's flip report: after an older page
        // lands the offset changes again, so a short page that leaves the list near the top
        // asks for the next one.
        .on_scroll_offset_state(|s: &mut State, pos: ScrollPos, tx: &mut Tx| {
            s.list_near_top(pos.offset[1] < LOAD_OLDER_DISTANCE);
            s.list_at_end(pos.max[1] > 0.0 && pos.offset[1] >= pos.max[1] - LOAD_NEWER_DISTANCE);
            tx.live_only();
        })
        .child(
            col()
                .key("rows")
                .w_full()
                .pb(LIST_BOTTOM_PAD)
                .growth(growth)
                .selection_group(true)
                .virtual_rows(
                    v.messages.len(),
                    MESSAGE_HEADER_H,
                    |s: &State, i| Cow::Borrowed(s.view_state().messages[i].ts.as_str()),
                    move |s: &State, i| message(s, &s.view_state().messages[i], &t, Pane::Channel),
                ),
        );
    // The swap re-keys its content with this id: the list keeps its own key.
    (LIST_KEY, list)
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
    let mut c = col().w_full();
    if let (Some(day), Some(_)) = (&m.day_separator, list) {
        c = c.child(day_separator(day, t).key("day-separator"));
    }
    if m.new_divider && list.is_some() {
        c = c.child(new_divider(t).key("new-divider-row"));
    }
    let lead = if m.show_header {
        avatar::tile(
            s,
            m.avatar.as_ref(),
            initial(&m.author),
            AVATAR,
            AVATAR_RADIUS,
            BODY_FONT,
            (t.badge_text, t.badge_bg),
        )
    } else {
        el().w(AVATAR)
    };
    let mut text_col = col().grow(1.0).shrink();
    if m.show_header {
        text_col = text_col.child(
            row()
                .gap(TIMESTAMP_GAP)
                .center_y()
                .child(
                    text(m.author.clone())
                        .font(TextStyle::new(BODY_FONT, 700.0).lh(BODY_LINE_H))
                        .color(t.text_strong),
                )
                .child(
                    text(m.time_label.clone())
                        .font(TextStyle::new(TIMESTAMP_FONT, 400.0))
                        .color(t.text_tertiary),
                ),
        );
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
    // The text swaps for the edit field and back (D16).
    let editing = s
        .editing
        .as_ref()
        .filter(|e| list.is_some() && e.pane == pane && e.ts == m.ts);
    let body = match editing {
        Some(e) => fade_through("edit", edit_box(e, m.show_header, t)),
        None => fade_through(
            "view",
            col().children(content(
                s,
                m.spans.iter().map(|sp| (sp, NO_HITS)),
                m.edited,
                false,
                tint.is_some(),
                t,
            )),
        ),
    };
    text_col = text_col.child(body.w_full());
    if list.is_some() {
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
    let (top, bottom) = if m.show_header {
        (z(6.5), 0.0)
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
    let saved_label = m.saved.then(|| saved_label(m, list, t));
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
    let mut line = col()
        .w_full()
        .hover_group()
        .hover_motion(fade, fade)
        .child(backdrop)
        .children(tint)
        .children(saved_label)
        .child(message_line)
        .children(list.and_then(|_| message_actions::toolbar(s, m, t, pane)));
    if m.saved {
        line = line.fill(t.saved_row);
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
    c.child(line.key("line"))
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

/// The edit field with Cancel and Save under it (D16): Enter saves, Shift+Enter is a new line,
/// Esc cancels. Replaces the message text.
fn edit_box(e: &Editing, show_header: bool, t: &Theme) -> El {
    let field = text_input(&e.edit, TextStyle::new(BODY_FONT, 400.0).lh(BODY_LINE_H))
        .key("edit-input")
        .color(t.text_body)
        .no_focus_ring()
        .label("Edit message")
        .on_edit_opt(edit_access_opt(|s: &mut State| {
            s.editing.as_mut().map(|e| &mut e.edit)
        }))
        .on_key_preview(|s: &mut State, ev: &KeyEvent, _: &mut Tx| {
            let esc = ev.key == Key::Escape && ev.mods == Mods::NONE;
            if esc {
                s.cancel_edit();
            }
            esc
        })
        .on_submit(|s: &mut State, tx: &mut Tx| s.save_edit(tx));
    let boxed = col()
        .key("edit-box")
        .w_full()
        .radius(EDIT_RADIUS)
        .border(z(0.8), t.composer_border)
        .fill(t.pane_bg_raised)
        .focus_within_ring(z(0.8), 0.0, t.accent_blue)
        .px(EDIT_PAD_X)
        .py(EDIT_PAD_Y)
        .child(auto_grow(field, 1, COMPOSER_MAX_LINES));
    let buttons = row()
        .w_full()
        .gap(EDIT_BUTTON_GAP)
        .child(spacer())
        .child(modal::button(
            "edit-cancel",
            "Cancel",
            Kind::Outline,
            modal::SMALL,
            t,
            |s: &mut State, _| s.cancel_edit(),
        ))
        .child(modal::button(
            "edit-save",
            "Save",
            Kind::Primary,
            modal::SMALL,
            t,
            |s: &mut State, tx| s.save_edit(tx),
        ));
    // The halo is a second ring on a wrapper, outside the field's own ring.
    let halo = col()
        .w_full()
        .radius(EDIT_RADIUS)
        .focus_within_ring(EDIT_HALO, z(0.8), t.accent_halo)
        .child(boxed);
    let top = if show_header {
        EDIT_MARGIN_TOP
    } else {
        EDIT_MARGIN_TOP_CONTINUATION
    };
    col()
        .w_full()
        .mt(top)
        .mb(EDIT_MARGIN_BOTTOM)
        .gap(EDIT_BUTTON_GAP)
        .child(halo)
        .child(buttons)
}

/// "Not sent" with Retry and Remove under a message that failed to send (D7).
fn failed_line(local_id: u64, t: &Theme) -> El {
    let font = TextStyle::new(SECONDARY_FONT, 600.0);
    let action = |label: &'static str, key: String, cmd: Command| {
        clickable(
            row()
                .key(key)
                .role("button")
                .px(z(4.0))
                .radius(z(3.0))
                .child(text(label).font(font).color(t.link)),
            t.hover_pane,
            Some(move |s: &mut State| s.command(cmd.clone())),
        )
    };
    row()
        .gap(z(6.0))
        .center_y()
        .child(text("Not sent").font(font).color(t.danger))
        .child(action(
            "Retry",
            format!("retry-{local_id}"),
            Command::RetrySend { local_id },
        ))
        .child(action(
            "Remove",
            format!("remove-{local_id}"),
            Command::DiscardFailed { local_id },
        ))
}

fn day_separator(day: &str, t: &Theme) -> El {
    let rule = || el().grow(1.0).h(HAIRLINE).fill(t.divider);
    row()
        .w_full()
        .h(DAY_SEPARATOR_H)
        .px(GUTTER)
        .gap(z(8.0))
        .center_y()
        .child(rule())
        .child(
            row()
                .px(z(12.0))
                .py(z(4.0))
                .radius(z(14.0))
                .border(1.0, t.divider)
                .child(
                    text(day.to_string())
                        .font(TextStyle::new(SIDEBAR_FONT, 700.0))
                        .color(t.text_strong),
                ),
        )
        .child(rule())
}

/// The red line with its "New" label at the right end, above the first unread message. The row
/// below keeps its own header or continuation look.
fn new_divider(t: &Theme) -> El {
    let line = row()
        .key("new-divider")
        .w_full()
        .h(NEW_DIVIDER_H)
        .pl(GUTTER)
        .pr(NEW_DIVIDER_RIGHT)
        .center_y()
        .child(el().grow(1.0).h(NEW_DIVIDER_LINE).fill(t.new_marker))
        .child(
            row()
                .px(NEW_DIVIDER_PAD_X)
                .pt(NEW_DIVIDER_PAD_TOP)
                .pb(NEW_DIVIDER_PAD_BOTTOM)
                .radius(NEW_DIVIDER_RADIUS)
                .fill(t.pane_bg)
                .child(
                    text("New")
                        .font(TextStyle::new(NEW_DIVIDER_FONT, 700.0))
                        .color(t.new_marker),
                ),
        );
    col().w_full().py(NEW_DIVIDER_MARGIN).child(line)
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
