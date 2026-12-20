//! The channel composer: box, formatting strip (drawn disabled), input, bottom row. Numbers in
//! `slack-ui.md` ("Composer (channel)", "Composer send button"). The text lives in `State`, one
//! `TextEdit` per conversation; what to send and whether Send is enabled come from `slack-core`.

use super::{
    Pane, State,
    clickable::{DISABLED, clickable},
    emoji_picker::Target,
    icons,
    motion::Motion,
    pending_files,
    switcher::{appear_now, instant},
    theme::*,
};
use rune::{
    ClipboardContent, El, Icon, Key, KeyEvent, Mods, Span, TextEdit, TextStyle, Tx, auto_grow, col,
    edit_access, edit_access_opt, el, icon, rich, row, spacer, text, text_input,
};
use slack_core::{ViewKind, composer_key, encode_outgoing};
use std::time::Duration;

/// The formatting strip in its groups 5|3|4, 12 icons (slack-ui.md "Composer (channel)"), all
/// disabled. The paragraph icon carries a small chevron.
static STRIP: [&[(&str, &Icon)]; 3] = [
    &[
        ("bold", &icons::BOLD),
        ("italic", &icons::ITALIC),
        ("underline", &icons::UNDERLINE),
        ("strike", &icons::STRIKE),
        ("paragraph", &icons::PARAGRAPH),
    ],
    &[
        ("link", &icons::LINK),
        ("ordered", &icons::LIST_ORDERED),
        ("bullet", &icons::LIST_BULLET),
    ],
    &[
        ("quote", &icons::QUOTE),
        ("code", &icons::CODE),
        ("code-block", &icons::CODE_BLOCK),
        ("block", &icons::BLOCK),
    ],
];

/// The composer of the open conversation, `None` while none is open.
pub(super) fn view(s: &State, t: &Theme) -> Option<El> {
    let id = s.view_state().selected.clone()?;
    Some(build(s, t, Pane::Channel, id, None, false))
}

/// The composer under the New message pane's To field, `None` while the pane is closed.
pub(super) fn new_message_view(s: &State, t: &Theme) -> Option<El> {
    s.new_msg.as_ref()?;
    Some(build(s, t, Pane::Channel, NEW_KEY.into(), None, true))
}

/// Stands in for a conversation id: the new message composer's element keys and swap.
const NEW_KEY: &str = "new-message";

/// The reply composer of the thread pane: the same box with the "Also send" row, `None` while no
/// thread was opened.
pub(super) fn thread_view(s: &State, t: &Theme) -> Option<El> {
    let thread = s.thread_shown()?;
    let id = composer_key(&thread.channel, Some(&thread.root_ts));
    let also_send = (
        thread.broadcast_label.as_str(),
        thread.broadcast_target.as_deref(),
    );
    Some(build(s, t, Pane::Thread, id, Some(also_send), false))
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
    let v = s.view_state();
    let fallback;
    let own = if new {
        s.new_msg.as_ref().map(|n| &n.text)
    } else {
        s.composers.get(&id)
    };
    let edit = match own {
        Some(e) => e,
        None => {
            fallback = TextEdit::default();
            &fallback
        }
    };
    // With files pending the files decide (failed or sending ones block it); text may go along.
    let files = !new && pending_files::has_files(v, &id);
    let can_send = match s.files_gate(&id).filter(|_| !new) {
        Some(gate) => gate,
        None => {
            encode_outgoing(&edit.text).is_some()
                && (!new || s.new_msg.as_ref().is_some_and(|n| n.has_people()))
        }
    };
    // Scheduling is text only (D22): not with files pending, not before there is a place to send.
    let can_schedule = !new && !files && encode_outgoing(&edit.text).is_some();
    let pre = pane.prefix();
    let (placeholder, label) = match pane {
        Pane::Channel if new => ("Start a new message".to_string(), "New message".to_string()),
        Pane::Channel => (
            v.composer_placeholder.clone(),
            format!("Message {}", v.channel_title),
        ),
        Pane::Thread => ("Reply...".to_string(), "Reply in thread".to_string()),
    };

    let key = id.clone();
    let key_of_strip = id.clone();
    let draft_key = id.clone();
    let field = text_input(edit, TextStyle::new(BODY_FONT, 400.0).lh(BODY_LINE_H))
        .key(format!("{pre}composer-input"))
        .color(t.text_body)
        .placeholder(placeholder, t.text_tertiary)
        .no_focus_ring()
        .label(label);
    let field = if new {
        field
            .on_key_preview(|s: &mut State, ev: &KeyEvent, _: &mut Tx| {
                if ev.key == Key::Escape && ev.mods == Mods::NONE {
                    s.close_new_message();
                    return true;
                }
                false
            })
            .on_edit_opt(edit_access_opt(|s: &mut State| {
                s.new_msg.as_mut().map(|n| &mut n.text)
            }))
            .on_submit(|s: &mut State, tx: &mut Tx| s.new_message_send(tx))
    } else {
        field
            // Files or an image on the clipboard attach; text pastes as ever.
            .on_input_paste(move |s: &mut State, c: &ClipboardContent, _: &mut Tx| {
                s.paste_files(pane, c)
            })
            // Up in an empty composer focuses the newest message and Cmd+Up edits yours. Esc keeps
            // the focus; in an empty composer it marks the conversation read.
            .on_key_preview(move |s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
                if ev.key == Key::Escape && ev.mods == Mods::NONE {
                    s.mark_read_on_esc();
                    return true;
                }
                let empty = s.composers.get(&key).is_none_or(|e| e.text.is_empty());
                match (ev.key == Key::Up, ev.mods) {
                    (true, Mods::NONE) => empty && s.focus_newest_message(pane, tx),
                    (true, Mods::CMD) => empty && s.edit_last_own(pane, tx),
                    _ => false,
                }
            })
            .on_edit(edit_access(move |s: &mut State| s.composer_edit(&id)))
            .on_input_change(move |s: &mut State, _: &mut Tx| {
                s.draft_edited(&draft_key);
                s.typing_edited(pane, &draft_key);
            })
            .on_submit(move |s: &mut State, tx: &mut Tx| s.submit(pane, tx))
    };
    let input = col()
        .w_full()
        .px(COMPOSER_INSET)
        .py(COMPOSER_INPUT_PAD_Y)
        .child(auto_grow(field, 1, COMPOSER_MAX_LINES).frame_motion(Motion::size(Motion::MEDIUM)));

    let boxed = col()
        .key(format!("{pre}composer"))
        .w_full()
        .radius(COMPOSER_RADIUS)
        .border(HAIRLINE, t.composer_border)
        .fill(t.pane_bg_raised)
        .focus_within_ring(z(0.8), 0.0, t.accent_blue)
        .frame_motion(Motion::size(Motion::MEDIUM))
        .child(strip(t, pre))
        .child(input)
        .child(pending_files::strip(s, t, pre, &key_of_strip))
        .children(
            also_send
                .map(|(label, target)| also_send_row(s.thread_broadcast, label, target, files, t)),
        )
        .child(bottom_row(t, can_send, can_schedule, files, pane, new));
    // The typing line lives in the gap under the box: its row is always there.
    let line = match pane {
        Pane::Channel if new => None,
        Pane::Channel => v.selected.as_deref().and_then(|c| v.typing_line(c, None)),
        Pane::Thread => s
            .thread_shown()
            .and_then(|t| v.typing_line(&t.channel, Some(&t.root_ts))),
    };
    let outer = match pane {
        Pane::Channel => col()
            .w_full()
            .px(COMPOSER_MARGIN_X)
            .child(scheduled_note(
                if new { 0 } else { v.scheduled_in_channel },
                t,
            ))
            .child(boxed)
            .child(typing_row(
                pre,
                line,
                COMPOSER_MARGIN_B.max(TYPING_ROW_H),
                t,
            )),
        Pane::Thread => col()
            .w_full()
            .px(THREAD_COMPOSER_MARGIN_X)
            .pt(THREAD_COMPOSER_MARGIN_TOP)
            .child(boxed)
            // The row is the whole space under the box.
            .child(typing_row(pre, line, TYPING_ROW_H, t)),
    };
    // Another conversation brings its own composer, whole, with no swap.
    let which = match pane {
        Pane::Channel if new => NEW_KEY.to_string(),
        Pane::Channel => v.selected.as_deref().unwrap_or_default().to_string(),
        Pane::Thread => s
            .thread_shown()
            .map(|t| t.root_ts.clone())
            .unwrap_or_default(),
    };
    instant(format!("{pre}composer-{which}"), outer).w_full()
}

/// "N scheduled messages · See all" above the box (D23): its slot grows from nothing and back over
/// `Motion::MEDIUM`. "See all" opens the Scheduled view.
fn scheduled_note(count: usize, t: &Theme) -> El {
    let note = (count > 0).then(|| {
        let plural = if count == 1 { "message" } else { "messages" };
        row()
            .key("scheduled-note")
            .w_full()
            .h(COMPOSER_NOTE_H)
            .px(COMPOSER_INSET)
            .center_y()
            .child(
                text(format!("{count} scheduled {plural} \u{b7} "))
                    .font(TextStyle::new(SECONDARY_FONT, 400.0))
                    .color(t.text_secondary),
            )
            .child(clickable(
                row()
                    .key("scheduled-see-all")
                    .role("button")
                    .label("See all")
                    .child(
                        text("See all")
                            .font(TextStyle::new(SECONDARY_FONT, 400.0))
                            .color(t.link),
                    ),
                t.hover_pane,
                Some(|s: &mut State| s.open_view(ViewKind::Scheduled)),
            ))
    });
    col()
        .key("scheduled-note-slot")
        .w_full()
        .frame_motion(Motion::size(Motion::MEDIUM))
        .children(note)
}

/// The fixed row under the box, `h` tall (the whole margin below it): "Ana is typing…" in the
/// secondary colour, centred vertically, left aligned with the composer text. The line shows at
/// once and fades out over `SHORT`.
fn typing_row(pre: &str, line: Option<String>, h: f32, t: &Theme) -> El {
    row()
        .key(format!("{pre}typing-row"))
        .w_full()
        .h(h)
        .px(COMPOSER_INSET)
        .center_y()
        .children(line.map(|l| {
            appear_now(
                text(l)
                    .key(format!("{pre}typing-line"))
                    .font(TextStyle::new(TYPING_FONT, 400.0))
                    .color(t.text_secondary)
                    .truncate(),
            )
        }))
}

/// The "Also send ..." checkbox row of a reply composer (slack-ui.md "Thread reply composer and
/// checkbox row"). The label comes from `slack-core`; the channel name after it is bold.
fn also_send_row(checked: bool, label: &str, target: Option<&str>, files: bool, t: &Theme) -> El {
    let full = format!("{label}{}", target.unwrap_or_default());
    let bold = target.map(|_| Span::new(label.len(), full.len()).bold());
    // The checked look fades in over the empty box.
    let fade = Motion::fade(Motion::SHORT, Duration::ZERO);
    let on = if checked { 1.0 } else { 0.0 };
    let boxed = el()
        .size(CHECKBOX, CHECKBOX)
        .radius(CHECKBOX_RADIUS)
        .fill(t.checkbox_fill)
        .border(1.0, t.checkbox_border)
        .child(
            row()
                .pin(Some(-1.0), Some(-1.0), Some(-1.0), Some(-1.0))
                .radius(CHECKBOX_RADIUS)
                .fill(t.accent_blue)
                .center()
                .opacity(on)
                .opacity_motion(fade)
                .child(icon(&icons::CHECK, CHECKBOX * 0.8).color(t.send_text)),
        );
    // The hover covers the box and the label only, not the row.
    let target = clickable(
        row()
            .key("thread-broadcast")
            .role("checkbox")
            .label(full.clone())
            .checked(checked)
            .gap(CHECKBOX_GAP)
            .center_y()
            .radius(CHECKBOX_RADIUS)
            .child(boxed)
            .child(
                rich(full, bold.into_iter().collect())
                    .font(TextStyle::new(CHECKBOX_LABEL_FONT, 400.0))
                    .color(t.text_secondary),
            ),
        t.hover_pane,
        // The focus goes back to the reply field, so Enter still sends. A reply with files stays
        // in the thread (D3): the box is disabled.
        (!files).then_some(|s: &mut State| {
            s.thread_broadcast = !s.thread_broadcast;
            s.focus_composer(Pane::Thread);
        }),
    );
    row()
        .w_full()
        .px(COMPOSER_INSET)
        .pt(CHECKBOX_ROW_PAD_TOP)
        .pb(CHECKBOX_ROW_PAD_BOTTOM)
        .child(target)
}

fn strip(t: &Theme, pre: &str) -> El {
    // The icons wrap onto lines below the strip when the box is narrow, and the strip clips
    // them: whole icons only. A separator travels with the icon after it.
    let mut r = row()
        .key(format!("{pre}strip"))
        .w_full()
        .h(COMPOSER_STRIP_H)
        .pl(COMPOSER_STRIP_PAD_L)
        .pr(COMPOSER_INSET)
        .flex_wrap()
        .items_start()
        .clip_soft(0.0);
    for (i, group) in STRIP.iter().enumerate() {
        r = r.children(group.iter().enumerate().map(|(j, (name, glyph))| {
            let mut b = row()
                .key(format!("{pre}format-{name}"))
                .role("button")
                .label(*name)
                .center_y()
                .child(icon(glyph, COMPOSER_STRIP_ICON).color(t.text_secondary));
            if *name == "paragraph" {
                b = b.child(
                    icon(&icons::CHEVRON_DOWN, COMPOSER_STRIP_CHEVRON).color(t.text_secondary),
                );
            }
            let b = clickable(b, t.hover_pane, DISABLED);
            let lead = (i > 0 && j == 0).then(|| separator(t));
            row()
                .h(COMPOSER_STRIP_H)
                .center_y()
                .gap(COMPOSER_STRIP_GAP)
                .pr(COMPOSER_STRIP_GAP)
                .children(lead)
                .child(b)
        }));
    }
    r
}

/// The 1 px divider between button groups, in the strip and the bottom row.
fn separator(t: &Theme) -> El {
    el().w(1.0).h(COMPOSER_STRIP_SEPARATOR_H).fill(t.divider)
}

/// A square bottom-row button around `content`, disabled (no action yet).
fn disabled_button(key: String, content: El, t: &Theme) -> El {
    clickable(
        row()
            .key(key)
            .role("button")
            .size(COMPOSER_BUTTON, COMPOSER_BUTTON)
            .radius(COMPOSER_BUTTON_RADIUS)
            .center()
            .child(content),
        t.hover_pane,
        DISABLED,
    )
}

/// The "+" button: the one tile with a fill (slack-ui.md "Thread reply composer", bottom row).
fn plus_button(pane: Pane, new: bool, content: El, t: &Theme) -> El {
    let pre = pane.prefix();
    clickable(
        row()
            .key(format!("{pre}composer-plus"))
            .role("button")
            .label("Attach")
            .size(COMPOSER_PLUS_W, COMPOSER_PLUS_H)
            .radius(COMPOSER_PLUS_RADIUS)
            .fill(t.tile_bg)
            .center()
            .child(content),
        t.hover_pane,
        // The New message pane has no files to attach to yet.
        (!new).then_some(move |s: &mut State| s.open_upload_menu(pane)),
    )
}

/// The emoji button: opens the picker, which inserts `:name:` at the caret.
fn emoji_button(pane: Pane, new: bool, content: El, t: &Theme) -> El {
    let key = format!("{}composer-emoji", pane.prefix());
    let anchor = key.clone();
    let button = row()
        .key(key)
        .role("button")
        .label("Emoji")
        .size(COMPOSER_BUTTON, COMPOSER_BUTTON)
        .radius(COMPOSER_BUTTON_RADIUS)
        .center()
        .child(content);
    // The picker inserts into a conversation's composer: not for the new message one.
    if new {
        return clickable(button, t.hover_pane, DISABLED);
    }
    clickable(
        button,
        t.hover_pane,
        Some(move |s: &mut State, tx: &mut Tx| {
            s.open_picker(Target::Composer(pane), anchor.clone(), tx)
        }),
    )
}

/// The send glyph and the chevron in one block: green with text to send, bare without.
fn send_block(send: El, options: El, can_send: bool, pre: &str, t: &Theme) -> El {
    let block = row()
        .key(format!("{pre}composer-send-tile"))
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

fn bottom_row(
    t: &Theme,
    can_send: bool,
    can_schedule: bool,
    files: bool,
    pane: Pane,
    new: bool,
) -> El {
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
        .child(icon(&icons::SEND, COMPOSER_GLYPH).color(glyph_color));
    let send = clickable(
        tile,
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
        half(format!("{pre}composer-send-options"), COMPOSER_CHEVRON_W)
            .label("Schedule message")
            .help(if files {
                "Scheduling isn't available for messages with files"
            } else {
                "Schedule message"
            })
            .child(icon(&icons::CHEVRON_DOWN, z(8.0)).color(glyph_color)),
        t.hover_send,
        can_schedule.then_some(move |s: &mut State| s.open_schedule_menu(pane)),
    );
    row()
        .w_full()
        .h(COMPOSER_BOTTOM_H)
        .px(COMPOSER_INSET)
        .gap(COMPOSER_BUTTON_GAP)
        .center_y()
        .child(plus_button(pane, new, glyph(&icons::PLUS), t))
        .child(disabled_button(
            format!("{pre}composer-aa"),
            rich("Aa", vec![Span::new(0, 2).underline(t.text_secondary)])
                .font(TextStyle::new(SIDEBAR_FONT, 600.0))
                .color(t.text_secondary),
            t,
        ))
        .child(emoji_button(pane, new, glyph(&icons::EMOJI), t))
        .child(disabled_button(
            format!("{pre}composer-mention"),
            glyph(&icons::MENTION),
            t,
        ))
        .child(separator(t))
        .child(disabled_button(
            format!("{pre}composer-video"),
            glyph(&icons::VIDEO),
            t,
        ))
        .child(disabled_button(
            format!("{pre}composer-mic"),
            glyph(&icons::MIC),
            t,
        ))
        .child(separator(t))
        .child(disabled_button(
            format!("{pre}composer-slash"),
            glyph(&icons::SLASH),
            t,
        ))
        .child(spacer())
        .child(send_block(send, options, can_send, pre, t))
}
