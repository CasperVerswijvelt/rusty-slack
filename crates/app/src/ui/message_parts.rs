//! Pieces of the message list: the edit box, the failed line and the "New" divider.

use super::edit_flow::Return;
use super::{
    Editing, Pane, State,
    clickable::{roomy_line, tall_below},
    composer::{aa_button, emoji_button, strip_slot},
    emoji_picker::Target,
    fit::measured,
    format_strip::Field,
    icons,
    modal::{self, Kind},
    theme::*,
};
use rune::{
    ClipboardContent, El, Icon, Key, KeyEvent, Mods, TextEdit, TextStyle, Tx, auto_grow, col,
    edit_access_opt, el, icon, row, text, text_input,
};
use slack_core::Command;
use slack_core::failed_action_label;

/// The edit box (D16): the composer's strip, field and bottom row with Cancel and Save inside the
/// box. Return saves as it sends in the composer (`enter_key`), Esc cancels. It replaces the name line and the
/// text, starting at the avatar's top.
pub(super) fn edit_box(s: &State, e: &Editing, t: &Theme) -> El {
    let spec = EditSpec {
        prefix: "edit",
        label: "Edit message",
        field: Field::Edit,
        pane: e.pane,
        access: |s| s.editing.as_mut().map(|e| &mut e.edit),
        cancel: State::cancel_edit,
        save: State::save_edit,
        can_save: !e.lost_pill(),
        lost_pill: e.lost_pill(),
    };
    edit_frame(s, &e.edit, spec, t)
}

/// What an inline edit box edits: its keys (`{prefix}-input`, `-save`, `-cancel`), its field
/// and what Esc and Save do.
pub(super) struct EditSpec {
    pub prefix: &'static str,
    pub label: &'static str,
    pub field: Field,
    pub pane: Pane,
    pub access: for<'a> fn(&'a mut State) -> Option<&'a mut TextEdit>,
    pub cancel: fn(&mut State),
    pub save: fn(&mut State, &mut Tx),
    /// False: Save renders disabled (blank, or saving).
    pub can_save: bool,
    /// Rune dropped an unsupported element's pill: Save says why it waits.
    pub lost_pill: bool,
}

/// Why Save waits after an unsupported element was dropped.
const LOST_PILL_HELP: &str =
    "An element that cannot be edited here was removed. Cancel to keep the message as it was.";

/// A rich edit box as the composer is built: strip, field, then a bottom row with Aa and emoji on
/// the left and Cancel and Save on the right. The field grows to the composer's line limit, then
/// scrolls. When the box is narrow the left buttons are left out before Cancel and Save give way.
pub(super) fn edit_frame(s: &State, edit: &TextEdit, spec: EditSpec, t: &Theme) -> El {
    let EditSpec {
        prefix,
        label,
        field: f,
        pane,
        access,
        cancel,
        save,
        can_save,
        lost_pill,
    } = spec;
    let field = text_input(edit, TextStyle::new(BODY_FONT, 400.0).lh(EDIT_LINE_H))
        .key(format!("{prefix}-input"))
        .color(t.text_body)
        .no_focus_ring()
        .wrap_anywhere()
        .label(label);
    let (paste, typed, keys, within_field) = (f.clone(), f.clone(), f.clone(), f.clone());
    let message = f == Field::Edit;
    let look = super::format_strip::rich_look(field, t);
    let field = super::spelling::checked(look, edit, s.settings.spell_check)
        .on_edit_opt(edit_access_opt(access))
        // A search menu opened by a click on the bar comes back to the message edit.
        .on_focus_change(move |s: &mut State, focused: bool, _: &mut Tx| {
            if focused && message {
                s.search.from = Return::Edit;
            }
        })
        .on_input_paste(move |s: &mut State, c: &ClipboardContent, tx: &mut Tx| {
            tx.instant();
            s.paste_rich(&paste, c)
        })
        .on_input_change(move |s: &mut State, tx: &mut Tx| {
            // The box follows what is typed at once; only opening and closing ease.
            tx.instant();
            s.typed_markdown(&typed, tx);
            if let Some(ts) = s.editing.as_ref().map(|e| e.ts.clone()) {
                s.reveal_edit(pane, &ts, tx);
            }
        })
        .on_key_preview(move |s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            let esc = ev.key == Key::Escape && ev.mods == Mods::NONE;
            if esc {
                cancel(s);
            }
            esc || s.formatting_key(&keys, ev, tx)
        });
    let field = super::enter_key::field(s, field, save);
    let input = col()
        .w_full()
        .px(COMPOSER_INSET)
        .pt(COMPOSER_INPUT_PAD_Y)
        .pb(EDIT_INPUT_PAD_B)
        .child(auto_grow(field, 1, s.edit_lines(pane, prefix, message)));
    let glyph = |i: &'static Icon| icon(i, COMPOSER_GLYPH * 1.4).color(t.text_secondary);
    // A box too narrow for both left buttons builds only those that fit, from the left; Cancel
    // and Save always stay.
    let left_buttons = [
        aa_button(format!("{prefix}-aa"), pane, f.clone(), s.strip_shown(), t),
        emoji_button(
            format!("{prefix}-emoji"),
            Some(Target::Field(f.clone(), pane)),
            glyph(&icons::EMOJI),
            t,
        ),
    ];
    let left_keys = [format!("{prefix}-left-1"), format!("{prefix}-left-2")];
    let left_key = format!("{prefix}-left");
    let shown = s.fit.leading(
        &left_keys.each_ref().map(String::as_str),
        COMPOSER_BUTTON_GAP,
        s.fit.get(&left_key),
    );
    let left = measured(row(), left_key)
        .grow(1.0)
        .min_w(0.0)
        .h(COMPOSER_BOTTOM_H)
        .gap(COMPOSER_BUTTON_GAP)
        .center_y()
        .children(
            left_buttons
                .into_iter()
                .zip(left_keys)
                .take(shown)
                .map(|(b, k)| measured(b, k)),
        );
    let buttons = row()
        .shrink()
        .min_w(0.0)
        .gap(EDIT_BUTTON_GAP)
        .center_y()
        .child(modal::button(
            &format!("{prefix}-cancel"),
            "Cancel",
            Kind::Outline,
            modal::SMALL,
            t,
            move |s: &mut State, _| cancel(s),
        ))
        .child({
            let b = modal::button_opt(
                &format!("{prefix}-save"),
                "Save",
                Kind::Primary,
                modal::SMALL,
                t,
                can_save.then_some(move |s: &mut State, tx: &mut Tx| save(s, tx)),
            );
            if lost_pill { b.help(LOST_PILL_HELP) } else { b }
        });
    let bottom = row()
        .w_full()
        .h(COMPOSER_BOTTOM_H)
        .pl(EDIT_BOTTOM_PAD_L)
        .pr(EDIT_BOTTOM_PAD_R)
        .gap(EDIT_BUTTON_GAP)
        .center_y()
        .child(left)
        .child(buttons);
    let boxed = col()
        .key(format!("{prefix}-box"))
        .on_focus_within_change(move |s: &mut State, within, _: &mut Tx| {
            s.edit_within_changed(pane, &within_field, within)
        })
        .w_full()
        .radius(EDIT_RADIUS)
        .border(HAIRLINE, t.composer_border)
        .fill(t.composer_fill)
        .child(strip_slot(s, t, pane, &f, edit))
        .child(super::composer_room::edit_input(input, prefix))
        .child(bottom);
    super::composer_room::edit_box(boxed, prefix)
}

/// "Not sent" with Retry and Remove under a message that failed to send (D7), and why when
/// Slack said.
pub(super) fn failed_line(
    local_id: u64,
    why: Option<&str>,
    place: &str,
    (pane, ts): (Pane, &str),
    t: &Theme,
) -> El {
    let font = TextStyle::new(SECONDARY_FONT, 600.0);
    let action = |label: &'static str, key: String, cmd: Command| {
        roomy_line(
            row()
                .key(key)
                .role("button")
                .label(failed_action_label(label, place)),
            row().px(z(4.0)).child(text(label).font(font).color(t.link)),
            tall_below(),
            z(3.0),
            t.hover_pane,
            Some({
                let ts = ts.to_string();
                move |s: &mut State, tx: &mut Tx| {
                    // The line goes: to its message, or to the box when the row goes too.
                    match cmd {
                        Command::DiscardFailed { .. } => s.focus_composer(pane),
                        _ if tx.focus_visible() => s.focus_message(pane, &ts, tx),
                        _ => {}
                    }
                    s.command(cmd.clone())
                }
            }),
        )
    };
    let line = row()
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
        ));
    let reason = why.map(|why| {
        text(why.to_string())
            .font(TextStyle::new(SECONDARY_FONT, 400.0))
            .color(t.danger)
            .wrap()
    });
    col().w_full().child(line).children(reason)
}

/// The red line with its "New" label at the right end, above the first unread message. The row
/// below keeps its own header or continuation look.
pub(super) fn new_divider(lead: f32, t: &Theme) -> El {
    let line = row()
        .key("new-divider")
        .w_full()
        .h(NEW_DIVIDER_H)
        .pl(lead)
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
    col()
        .role("heading")
        .label("New")
        .w_full()
        .py(NEW_DIVIDER_MARGIN)
        .child(line)
}
