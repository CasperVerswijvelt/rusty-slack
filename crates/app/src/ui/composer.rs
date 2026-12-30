//! The channel composer: box, formatting strip, rich input, bottom row. Numbers in
//! `slack-ui.md` ("Composer (channel)", "Composer send button"). The text lives in `State`, one
//! `TextEdit` per conversation; what to send and whether Send is enabled come from `slack-core`.

use super::edit_flow::Return;
use super::{
    Pane, Slot, State,
    clickable::{DISABLED, clickable},
    composer_parts::{also_send_row, scheduled_note, typing_row},
    composer_room,
    emoji_picker::Target,
    enter_key,
    fit::measured,
    format_strip::{self, Field},
    icons, join_bar,
    motion::Motion,
    pending_files, record,
    richtext_edit::{doc_from_edit, empty_edit},
    saved_drafts, snippet_modal, spelling,
    switcher::{fade_through, fold, instant},
    theme::*,
    tooltip,
};
use rune::{
    ClipboardContent, El, HasPopup, Icon, Key, KeyEvent, Mods, Span, TextEdit, TextStyle, Tx,
    auto_grow, col, edit_access, edit_access_opt, el, icon, rich, row, text_input,
};
use slack_core::record::{RECORD_AUDIO_LABEL, RECORD_VIDEO_LABEL, RecordKind};
use slack_core::shortcuts::BoxAction;
use slack_core::{ComposerBar, NEW_MESSAGE_KEY as NEW_KEY, composer_key};

/// The composer of the open conversation, `None` while none is open.
pub(super) fn view(s: &State, pane: Pane, t: &Theme) -> Option<El> {
    let id = s.conv(pane).selected.clone()?;
    Some(build(s, t, pane, id, None, false))
}

/// The composer under the New message pane's To field, `None` while the pane is closed.
pub(super) fn new_message_view(s: &State, t: &Theme) -> Option<El> {
    s.new_msg.as_ref()?;
    Some(build(
        s,
        t,
        s.pane(Slot::Channel),
        NEW_KEY.into(),
        None,
        true,
    ))
}

/// The reply composer of the thread pane: the same box with the "Also send" row, `None` while no
/// thread was opened.
pub(super) fn thread_view(s: &State, pane: Pane, t: &Theme) -> Option<El> {
    let thread = s.thread_shown(pane)?;
    let id = composer_key(&thread.channel, Some(&thread.root_ts));
    let also_send = (
        thread.broadcast_label.as_str(),
        thread.broadcast_target.as_deref(),
    );
    Some(build(s, t, pane, id, Some(also_send), false))
}

/// The reply box of a card of the Threads view: the thread's own.
pub(super) fn card_box(
    s: &State,
    t: &Theme,
    pane: Pane,
    also_send: (&str, Option<&str>),
) -> Option<El> {
    let id = s.pane_info(pane)?.id;
    Some(build(s, t, pane, id, Some(also_send), false))
}

/// One composer. `id` keys its text in `State`; `also_send` is the label of the broadcast
/// checkbox row of a reply composer and the channel name it bolds. `new` is the New message
/// pane's composer: its text lives in the pane, and Send needs someone in the To field.
fn build(
    s: &State,
    t: &Theme,
    pane: Pane,
    id: String,
    also_send: Option<(&str, Option<&str>)>,
    new: bool,
) -> El {
    let (v, c) = (s.view_state(), s.conv(pane));
    if let Some(bar) = s.composer_bar(pane).filter(|_| !new) {
        let card = match bar {
            ComposerBar::Pending => {
                let below = also_send.map(|(l, to)| {
                    also_send_row(pane, s.conv_ui(pane).also_sends(pane.slot), l, to, t)
                });
                join_bar::blank(s, pane, t, below)
            }
            _ => join_bar::card(s, bar, pane, t),
        };
        // The bar is this pane's block: what ends the list and takes its room.
        let outer = composer_room::block(around(s, t, pane, new, &id, card), pane);
        return framed(s, pane, new, join_bar::card_key(bar), outer);
    }
    let fallback;
    let own = if new {
        s.new_msg.as_ref().map(|n| &n.text)
    } else {
        s.composers.get(&id)
    };
    let edit = match own {
        Some(e) => e,
        None => {
            fallback = empty_edit();
            &fallback
        }
    };
    // With files pending the files decide (failed or sending ones block it); text may go along.
    let files = pending_files::has_files(v, &id);
    let has_text = !doc_from_edit(edit).is_empty();
    let (gate, has) = match s.new_msg.as_ref().filter(|_| new) {
        Some(n) => (None, n.can_send(v)),
        None => (s.files_gate(&id), has_text),
    };
    let can_send = s.record_can_send(&id, gate, has);
    // Scheduling is text only (D22): not with files pending, not before there is a place to send.
    let can_schedule = s.record_can_schedule(&id, !new && !files && has_text);
    // A recording counts as a file.
    let with_files = files || !s.record_can_schedule(&id, true);
    let pre = pane.prefix();
    let (placeholder, label) = match pane.slot {
        Slot::Channel if new => ("Start a new message".to_string(), "New message".to_string()),
        Slot::Channel => (
            c.composer_placeholder.clone(),
            format!("Message {}", c.channel_title),
        ),
        Slot::Thread => ("Reply...".to_string(), "Reply in thread".to_string()),
        // Cards have the same box each: it says whose thread it answers.
        Slot::Card(card) => {
            let item = s.card_item(v, card);
            let label = item.map(|i| i.reply_line("").label);
            ("Reply...".to_string(), label.unwrap_or_default())
        }
    };

    let key = id.clone();
    let key_of_strip = id.clone();
    let draft_key = id.clone();
    let paste_key = id.clone();
    let ac_key = id.clone();
    let ac_change = id.clone();
    let field = text_input(edit, TextStyle::new(BODY_FONT, 400.0).lh(BODY_LINE_H))
        .key(format!("{pre}composer-input"))
        .color(t.text_body)
        .placeholder(placeholder, t.text_tertiary)
        .no_focus_ring()
        // A word with no break in it wraps at the edge too.
        .wrap_anywhere()
        .label(label);
    let field = spelling::checked(
        format_strip::rich_look(field, t),
        edit,
        s.settings.spell_check,
    );
    let field = if new {
        field
            .on_focus_change(|s: &mut State, focused: bool, _: &mut Tx| {
                if focused {
                    s.search.from = Return::Composer(s.pane(Slot::Channel));
                }
            })
            .on_input_paste(|s: &mut State, c: &ClipboardContent, _: &mut Tx| {
                s.paste_files(s.pane(Slot::Channel), c) || s.paste_rich(&Field::New, c)
            })
            .on_input_change(|s: &mut State, tx: &mut Tx| {
                s.typed_markdown(&Field::New, tx);
                s.ac_changed(NEW_KEY, s.pane(Slot::Channel), true, tx);
                tx.local_only();
            })
            .on_key_preview(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
                if s.ac_key(NEW_KEY, ev, tx) {
                    return true;
                }
                if ev.key == Key::Escape && ev.mods == Mods::NONE {
                    s.dismiss_new_message();
                    return true;
                }
                s.formatting_key(&Field::New, ev, tx)
            })
            .on_edit_opt(edit_access_opt(|s: &mut State| {
                s.new_msg.as_mut().map(|n| &mut n.text)
            }))
    } else {
        field
            // Files or an image on the clipboard attach; text pastes as ever.
            .on_input_paste(move |s: &mut State, c: &ClipboardContent, tx: &mut Tx| {
                s.box_paste(pane, &Field::Composer(paste_key.clone()), c, tx)
            })
            // Up (or Cmd+Up) in an empty composer edits your newest message and Shift+Up focuses the
            // newest one; a setting gives the bare Up to that. Esc keeps the focus; in an empty composer it marks the conversation read.
            .on_key_preview(move |s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
                if s.ac_key(&ac_key, ev, tx) {
                    return true;
                }
                if pane.is_card() && ev.key == Key::Escape && ev.mods == Mods::NONE {
                    s.leave_card_box(pane, tx);
                    return true;
                }
                let empty = s.composers.get(&key).is_none_or(|e| e.text.is_empty());
                match super::keys::box_action_up(ev, tx, s.settings.up_arrow) {
                    Some(BoxAction::MarkRead) => {
                        s.mark_read_on_esc(pane);
                        true
                    }
                    // `enter_key::field` sends, unless Enter adds a line to an empty code block.
                    Some(BoxAction::Format(_) | BoxAction::Send | BoxAction::Snippet) | None => {
                        s.formatting_key(&Field::Composer(key.clone()), ev, tx)
                    }
                    Some(BoxAction::FocusNewest) => empty && s.focus_newest_message(pane, tx),
                    Some(BoxAction::EditLast) => empty && s.edit_last_own(pane, tx),
                    Some(BoxAction::TakeBack) => s.take_back(&key, tx),
                }
            })
            .on_edit(edit_access(move |s: &mut State| s.composer_edit(pane, &id)))
            .on_focus_change(move |s: &mut State, focused: bool, tx: &mut Tx| {
                if pane.is_thread() {
                    s.thread_input_focus_changed(focused, tx.frame_id());
                }
            })
            .on_input_change(move |s: &mut State, tx: &mut Tx| {
                s.typed_markdown(&Field::Composer(draft_key.clone()), tx);
                s.draft_edited(&draft_key);
                s.typing_edited(pane, &draft_key);
                s.ac_changed(&ac_change, pane, false, tx);
                // What core makes of the draft reaches the other windows with its view.
                if !s.composer_beside(&draft_key) {
                    tx.local_only();
                }
            })
    };
    let field = enter_key::field(s, field, move |s, tx| {
        if new {
            s.new_message_send(tx)
        } else {
            s.submit(pane, tx)
        }
    });
    let field = match new {
        true => field,
        false => snippet_modal::shortcut(field, pane),
    };
    let fit = s.composer_fit(pane, files);
    let input = col()
        .w_full()
        .px(COMPOSER_INSET)
        .py(COMPOSER_INPUT_PAD_Y)
        .child(auto_grow(field, 1, fit.lines).frame_motion(Motion::size(Motion::MEDIUM)));

    // The thread's reply box sits inside its own landmark, so only this one is a form.
    let boxed = col()
        .key(format!("{pre}composer"))
        .role(if pane.is_reply() { "group" } else { "form" })
        .label("Message composer")
        .w_full()
        .radius(COMPOSER_RADIUS)
        .border(HAIRLINE, t.composer_border)
        .fill(t.composer_fill)
        .focus_within_ring(z(0.8), 0.0, t.focus_ring)
        .on_focus_within_change(move |s: &mut State, within, _: &mut Tx| {
            s.composer_within_changed(pane, within)
        })
        // The box and the blocks around it ease on the one curve, so the bottom edge stays put
        // while the top rises (mixed springs let it sink).
        .frame_motion(Motion::size(Motion::MEDIUM))
        .child(strip_slot(s, t, pane, &field_of(&key_of_strip, new), edit))
        .child(composer_room::input(input, pane))
        .child(record::panel(s, t, pane, &key_of_strip))
        .child(pending_files::strip(s, t, pane, &key_of_strip, fit.files_h))
        .children(also_send.map(|(label, target)| {
            also_send_row(
                pane,
                s.conv_ui(pane).also_sends(pane.slot),
                label,
                target,
                t,
            )
        }))
        .child(bottom_row(
            (s, t),
            s.strip_shown(),
            can_send,
            can_schedule,
            with_files,
            edit.text.is_empty(),
            (pane, &key_of_strip, new),
        ));
    let outer = composer_room::block(around(s, t, pane, new, &key_of_strip, boxed), pane);
    framed(s, pane, new, "box", outer)
}

/// `boxed` in its place: the margins, the notes above and the typing line under it.
fn around(s: &State, t: &Theme, pane: Pane, new: bool, id: &str, boxed: El) -> El {
    let (v, c) = (s.view_state(), s.conv(pane));
    let pre = pane.prefix();
    // The typing line lives in the gap under the box: its row is always there.
    let line = match pane.slot {
        Slot::Channel if new => None,
        Slot::Channel => c.selected.as_deref().and_then(|c| v.typing_line(c, None)),
        Slot::Thread => s
            .thread_shown(pane)
            .and_then(|t| v.typing_line(&t.channel, Some(&t.root_ts))),
        Slot::Card(_) => s
            .pane_info(pane)
            .and_then(|p| v.typing_line(p.channel, p.thread_ts)),
    };
    let outer = match pane.slot {
        Slot::Channel => col()
            .w_full()
            .px(COMPOSER_MARGIN)
            .child(scheduled_note(
                if new { 0 } else { c.scheduled_in_channel },
                t,
            ))
            .children((!new).then(|| super::dm_notice::slot(s, pane, t)))
            .children((!new).then(|| saved_drafts::note(s, t, pane, id)))
            .child(super::long_paste::slot(s, t, pane))
            .child(boxed)
            .child(typing_row(pre, line, TYPING_ROW_H + COMPOSER_MARGIN, t)),
        Slot::Thread | Slot::Card(_) => col()
            .w_full()
            .px(COMPOSER_MARGIN)
            .pt(THREAD_COMPOSER_MARGIN_TOP)
            .child(saved_drafts::note(s, t, pane, id))
            .child(super::long_paste::slot(s, t, pane))
            .child(boxed)
            .child(typing_row(pre, line, TYPING_ROW_H + COMPOSER_MARGIN, t)),
    };
    outer.frame_motion(Motion::size(Motion::MEDIUM))
}

/// The composer block of `pane`. `kind` names what it holds, the box or the join bar: one
/// fades through to the other, the bottom edge staying put.
fn framed(s: &State, pane: Pane, new: bool, kind: &str, outer: El) -> El {
    let pre = pane.prefix();
    // Another conversation brings its own composer, whole, with no swap.
    let which = match pane.slot {
        Slot::Channel if new => NEW_KEY.to_string(),
        Slot::Channel => s
            .conv(pane)
            .selected
            .as_deref()
            .unwrap_or_default()
            .to_string(),
        Slot::Thread => s
            .thread_shown(pane)
            .map(|t| t.root_ts.clone())
            .unwrap_or_default(),
        Slot::Card(_) => s
            .pane_info(pane)
            .and_then(|p| p.thread_ts)
            .unwrap_or_default()
            .to_string(),
    };
    // The neutral card goes at once, with no swap.
    let which = match kind {
        "pending-bar" => format!("{which}-pending"),
        _ => which,
    };
    // The list runs under the top of the block (`COMPOSER_OVERLAP`); the New message pane has
    // no list under it.
    let under = if new || pane.is_card() {
        0.0
    } else {
        COMPOSER_OVERLAP
    };
    instant(
        format!("{pre}composer-{which}"),
        fade_through(format!("{pre}composer-{kind}"), outer).w_full(),
    )
    .w_full()
    .frame_motion(Motion::size(Motion::MEDIUM))
    .mt(-under)
}

/// Ends the message list's clip where the composer block starts drawing, `above` points into it
/// (0 with the notes on top), not at the list's own bottom under the box. Nothing moves: the list
/// keeps its size. A picture flying to the viewer and back takes this clip (Rune blends it over the
/// flight), so the part under the box comes in with the flight instead of jumping over the box.
pub(super) fn under_box(list: El, above: f32) -> El {
    let cut = hidden_under_box(above);
    col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .mb(cut)
        .clip_soft(0.0)
        // With the composer growing under it, on the same curve.
        .frame_motion(Motion::size(Motion::MEDIUM))
        .child(list.mb(-cut))
}

/// How much of the end of a list the composer block hides, drawing from `above` points into it.
pub(super) fn hidden_under_box(above: f32) -> f32 {
    (COMPOSER_OVERLAP - above).max(0.0)
}

/// The field of composer `id`.
fn field_of(id: &str, new: bool) -> Field {
    if new {
        Field::New
    } else {
        Field::Composer(id.to_string())
    }
}

/// The strip's slot, which Aa opens and shuts: a fold ([`switcher::fold`]) in an edit or
/// scheduled box, a slot that eases its frame in a composer. The strip is in it while it shows or
/// is on the move.
pub(super) fn strip_slot(s: &State, t: &Theme, pane: Pane, field: &Field, edit: &TextEdit) -> El {
    let shown = s.strip_shown();
    let strip = (shown || s.fold_moving(format_strip::FOLD)).then(|| {
        let active = match field {
            Field::Edit | Field::Scheduled => s.edit_active(pane, field, edit),
            _ => s.composer_active(pane, edit),
        };
        format_strip::strip(s, t, pane, field, edit, active)
    });
    let key = format!("{}strip-slot", format_strip::scope(pane, field));
    // Focus on a button of a strip that a low window folded goes to its box.
    let back = field.clone();
    let refocus = move |s: &mut State, within: bool, _: &mut Tx| {
        if !within && s.frame.low.get().strip && !s.strip_shown() {
            s.focus_field(pane, &back);
        }
    };
    if matches!(field, Field::Edit | Field::Scheduled) {
        return fold(key, shown, col().w_full().children(strip)).on_focus_within_change(refocus);
    }
    // A composer eases the frame instead, on the box's own curve: a layout height would land
    // every frame around it, and with them a line added on the way.
    let slot = col()
        .key(key)
        .w_full()
        .h(if shown { COMPOSER_STRIP_H } else { 0.0 })
        .clip_soft(0.0)
        .frame_motion(Motion::size(Motion::MEDIUM))
        .on_focus_within_change(refocus)
        .children(strip);
    if shown { slot } else { slot.inert() }
}

/// The 1 px divider between button groups, in the strip and the bottom row.
pub(super) fn separator(t: &Theme) -> El {
    el().w(1.0).h(COMPOSER_STRIP_SEPARATOR_H).fill(t.divider)
}

/// A clip button of the bottom row around `content`; `None` renders it disabled.
fn clip_button<M>(
    key: String,
    (label, help): (&'static str, &'static str),
    content: El,
    action: Option<impl rune::IntoPressHandler<M>>,
    t: &Theme,
) -> El {
    clickable(
        row()
            .key(key)
            .role("button")
            .label(label)
            .help(help)
            .size(COMPOSER_BUTTON, COMPOSER_BUTTON)
            .radius(COMPOSER_BUTTON_RADIUS)
            .center()
            .child(content),
        t.hover_pane,
        action,
    )
}

/// The camera or the microphone button: records into composer `id`.
fn record_button(
    s: &State,
    (pane, id): (Pane, &str),
    kind: RecordKind,
    content: El,
    t: &Theme,
) -> El {
    let (name, label) = match kind {
        RecordKind::Video => ("composer-video", RECORD_VIDEO_LABEL),
        RecordKind::Voice => ("composer-mic", RECORD_AUDIO_LABEL),
    };
    let key = format!("{}{name}", pane.prefix());
    let action = s.can_record_kind(id, kind).then(|| {
        let (id, key) = (id.to_string(), key.clone());
        move |s: &mut State, tx: &mut Tx| s.record_pressed(&id, kind, &key, tx)
    });
    clip_button(key, (label, s.record_help(kind)), content, action, t).press_on_return()
}

/// The `@` and `/` buttons: put the character at the caret and open its list. Disabled while
/// `enabled` is false (the commands list only opens from an empty field).
fn insert_button(
    name: &str,
    label: &'static str,
    c: char,
    enabled: bool,
    (pane, id, new): (Pane, &str, bool),
    content: El,
    t: &Theme,
) -> El {
    let id = id.to_string();
    clickable(
        row()
            .key(format!("{}composer-{name}", pane.prefix()))
            .role("button")
            .label(label)
            .help(label)
            .size(COMPOSER_BUTTON, COMPOSER_BUTTON)
            .radius(COMPOSER_BUTTON_RADIUS)
            .center()
            .child(content),
        t.hover_pane,
        enabled
            .then_some(move |s: &mut State, tx: &mut Tx| s.ac_insert_char(pane, &id, new, c, tx)),
    )
}

/// The "+" button: the one tile with a fill (slack-ui.md "Thread reply composer", bottom row).
fn plus_button(pane: Pane, content: El, t: &Theme) -> El {
    let pre = pane.prefix();
    let plus = clickable(
        row()
            .key(format!("{pre}composer-plus"))
            .role("button")
            .label("Attach")
            .help("Attach")
            .has_popup(HasPopup::Menu)
            .size(COMPOSER_PLUS_W, COMPOSER_PLUS_H)
            .radius(COMPOSER_PLUS_RADIUS)
            .fill(t.tile_bg)
            .center()
            .child(content),
        t.hover_pane,
        // The first click opens the menu at once.
        Some(move |s: &mut State, tx: &mut Tx| {
            s.plus_clicked(pane, tx);
            s.open_upload_menu(pane, tx.by_keys());
        }),
    );
    plus.press_on_return()
}

/// The emoji button: opens the picker, which inserts `:name:` at the caret.
pub(super) fn emoji_button(key: String, target: Option<Target>, content: El, t: &Theme) -> El {
    let anchor = key.clone();
    let button = row()
        .key(key)
        .role("button")
        .label("Emoji")
        .help("Emoji")
        .has_popup(HasPopup::Dialog)
        .size(COMPOSER_BUTTON, COMPOSER_BUTTON)
        .radius(COMPOSER_BUTTON_RADIUS)
        .center()
        .child(content);
    // The picker inserts into a conversation's composer or an edit box: not the new message one.
    let Some(target) = target else {
        return clickable(button, t.hover_pane, DISABLED);
    };
    clickable(
        button,
        t.hover_pane,
        Some(move |s: &mut State, tx: &mut Tx| s.open_picker(target.clone(), anchor.clone(), tx)),
    )
}

/// The send glyph and the chevron in one block: green with text to send, bare without.
fn send_block(send: El, options: El, can_send: bool, pre: &str, t: &Theme) -> El {
    let block = row()
        .key(format!("{pre}composer-send-tile"))
        .shrink_by(0.0)
        .center_y()
        .radius(COMPOSER_BUTTON_RADIUS);
    if !can_send {
        return block.child(send).child(options);
    }
    block
        .fill(t.send_bg)
        .child(send)
        .child(el().w(1.0).h(COMPOSER_BUTTON * 0.6).fill(t.send_divider))
        .child(options)
}

/// Aa: shows or hides the formatting strip.
pub(super) fn aa_button(key: String, pane: Pane, field: Field, strip_shown: bool, t: &Theme) -> El {
    let label = if strip_shown {
        "Hide formatting"
    } else {
        "Show formatting"
    };
    clickable(
        row()
            .key(key)
            .role("button")
            .label(label)
            .help(label)
            .size(COMPOSER_BUTTON, COMPOSER_BUTTON)
            .radius(COMPOSER_BUTTON_RADIUS)
            .center()
            .expanded(strip_shown)
            .child(
                // A drawing of the letters, not words the name has to hold.
                rich("Aa", vec![Span::new(0, 2).underline(t.text_secondary)])
                    .font(TextStyle::new(SIDEBAR_FONT, 600.0))
                    .color(t.text_secondary)
                    .a11y_hidden(),
            ),
        t.hover_pane,
        Some(move |s: &mut State, tx: &mut Tx| s.toggle_strip(pane, &field, tx)),
    )
}

fn bottom_row(
    (s, t): (&State, &Theme),
    strip_shown: bool,
    can_send: bool,
    can_schedule: bool,
    files: bool,
    field_empty: bool,
    (pane, id, new): (Pane, &str, bool),
) -> El {
    let fit = &s.fit;
    let pre = pane.prefix();
    let glyph = |i: &'static Icon| icon(i, COMPOSER_GLYPH * 1.4).color(t.text_secondary);
    // Slack's split send button: one green block holding the send glyph and the chevron, a thin
    // lighter divider between. Both are bare glyphs without text to send.
    let half = |key: String, w: f32| {
        row()
            .key(key)
            .role("button")
            .size(w, COMPOSER_BUTTON)
            .radius(COMPOSER_BUTTON_RADIUS)
            .center()
    };
    let glyph_color = if can_send {
        t.send_text
    } else {
        t.send_disabled
    };
    let tile = half(format!("{pre}composer-send"), COMPOSER_BUTTON)
        .label("Send now")
        .child(icon(&icons::SEND_14, COMPOSER_GLYPH).color(glyph_color));
    // On the green block the rings lie inside, in the glyph's colour.
    let on_green = |e: El| match can_send {
        true => e.focus_ring(RING_W, -RING_W, t.send_text),
        false => e,
    };
    let send = clickable(
        on_green(tooltip::tip(tile, "Send now", enter_key::send_keys(s))),
        t.hover_send,
        can_send.then_some(move |s: &mut State, tx: &mut Tx| {
            if new {
                s.new_message_send(tx)
            } else {
                s.submit(pane, tx)
            }
        }),
    );
    let options = clickable(
        on_green(
            half(format!("{pre}composer-send-options"), COMPOSER_CHEVRON_W)
                .label("Schedule message")
                .has_popup(HasPopup::Menu)
                .help(if !slack_core::SCHEDULING_AVAILABLE {
                    "Scheduling isn't available yet"
                } else if files {
                    "Scheduling isn't available for messages with files or GIFs"
                } else {
                    "Schedule message"
                })
                .child(icon(&icons::CHEVRON_DOWN_11, z(8.0)).color(glyph_color)),
        ),
        t.hover_send,
        (can_schedule && slack_core::SCHEDULING_AVAILABLE)
            .then_some(move |s: &mut State| s.open_schedule_menu(pane)),
    );
    // A composer too narrow for all the groups builds only those that fit, from the left: the
    // clips, then the shortcut, go first; never Send. The first group always shows.
    let group = || row().gap(COMPOSER_BUTTON_GAP).center_y();
    let groups = [
        group()
            .child(plus_button(pane, glyph(&icons::PLUS), t))
            .child(aa_button(
                format!("{pre}composer-aa"),
                pane,
                field_of(id, new),
                strip_shown,
                t,
            ))
            .child(emoji_button(
                format!("{pre}composer-emoji"),
                (!new).then_some(Target::Composer(pane)),
                glyph(&icons::EMOJI),
                t,
            ))
            .child(insert_button(
                "mention",
                "Mention someone",
                '@',
                true,
                (pane, id, new),
                glyph(&icons::MENTION),
                t,
            )),
        group()
            .child(separator(t))
            .child(record_button(
                s,
                (pane, id),
                RecordKind::Video,
                glyph(&icons::VIDEO),
                t,
            ))
            .child(record_button(
                s,
                (pane, id),
                RecordKind::Voice,
                glyph(&icons::MIC),
                t,
            )),
        group().child(separator(t)).child(insert_button(
            "slash",
            "Shortcuts",
            '/',
            field_empty,
            (pane, id, new),
            glyph(&icons::SLASH),
            t,
        )),
    ];
    let keys = [1, 2, 3].map(|i| format!("{pre}composer-group-{i}"));
    let row_key = format!("{pre}composer-buttons");
    let shown = fit
        .leading(
            &keys.each_ref().map(String::as_str),
            COMPOSER_BUTTON_GAP,
            fit.get(&row_key),
        )
        .max(1);
    let buttons = measured(row(), row_key)
        .grow(1.0)
        .min_w(0.0)
        .h(COMPOSER_BUTTON)
        .gap(COMPOSER_BUTTON_GAP)
        .children(
            groups
                .into_iter()
                .zip(keys)
                .take(shown)
                .map(|(g, k)| measured(g, k)),
        );
    row()
        .w_full()
        .h(COMPOSER_BOTTOM_H)
        // The "+" sits as far from the left border as from the bottom one (Casper's choice).
        .pl(COMPOSER_PLUS_GAP)
        .pr(COMPOSER_INSET)
        .gap(COMPOSER_BUTTON_GAP)
        .center_y()
        .child(buttons)
        .child(send_block(send, options, can_send, pre, t))
}
