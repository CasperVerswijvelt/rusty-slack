//! Pieces of the message list: the edit box, the failed line and the day and "New" dividers.

use super::{
    Editing, State,
    clickable::clickable,
    format_strip::Field,
    modal::{self, Kind},
    theme::*,
};
use rune::{
    ClipboardContent, El, Key, KeyEvent, Mods, TextStyle, Tx, auto_grow, col, edit_access_opt, el,
    row, spacer, text, text_input,
};
use slack_core::Command;

/// The edit field with Cancel and Save under it (D16): Enter saves, Shift+Enter is a new line,
/// Esc cancels. Replaces the message text.
pub(super) fn edit_box(e: &Editing, show_header: bool, t: &Theme) -> El {
    let field = text_input(&e.edit, TextStyle::new(BODY_FONT, 400.0).lh(BODY_LINE_H))
        .key("edit-input")
        .color(t.text_body)
        .no_focus_ring()
        .label("Edit message");
    let field = super::format_strip::rich_look(field, t)
        .on_edit_opt(edit_access_opt(|s: &mut State| {
            s.editing.as_mut().map(|e| &mut e.edit)
        }))
        .on_input_paste(|s: &mut State, c: &ClipboardContent, _: &mut Tx| {
            s.paste_rich(&Field::Edit, c)
        })
        .on_input_change(|s: &mut State, _: &mut Tx| s.typed_markdown(&Field::Edit))
        .on_key_preview(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            let esc = ev.key == Key::Escape && ev.mods == Mods::NONE;
            if esc {
                s.cancel_edit();
            }
            esc || s.formatting_key(&Field::Edit, ev, tx)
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
pub(super) fn failed_line(local_id: u64, t: &Theme) -> El {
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

pub(super) fn day_separator(day: &str, t: &Theme) -> El {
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
pub(super) fn new_divider(t: &Theme) -> El {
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
