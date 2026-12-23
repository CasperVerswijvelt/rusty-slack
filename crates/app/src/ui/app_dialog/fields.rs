//! The rows of a dialog's body: blocks as a message draws them, and form fields.

use super::{State, element_key};
use crate::ui::{
    Pane,
    attachments::spans,
    blocks::{self, Owner},
    clickable::{DISABLED, clickable, waiting},
    controls::{self, choice_group},
    form_modal, icons,
    motion::Motion,
    switcher::fade_through,
    theme::*,
};
use rune::{
    Color, El, Key, KeyEvent, Mods, TextStyle, Tx, auto_grow, col, edit_access_opt, icon, row,
    spacer, text, text_input,
};
use slack_core::dialogs::view_data::{
    DialogRow, DialogView, InputField, InputRow, TextField, TextKind,
};
use slack_core::interact::control::{Control, Kind};
use slack_core::{BlockRow, Command, ControlRow};

pub(super) fn error_line(key: impl Into<String>, words: &str, t: &Theme) -> El {
    text(words.to_string())
        .key(key.into())
        .role("alert")
        .font(TextStyle::new(SECONDARY_FONT + z(1.0), 400.0))
        .color(t.danger)
        .wrap()
        .w_full()
        .min_w(0.0)
}

/// The key of `c`, else one by its place for a control that cannot be named (it does nothing).
fn control_key(d: &DialogView, c: &Control, place: &str) -> String {
    match &c.id {
        Some(id) => element_key(d, id),
        None => format!("app-dialog-{}-{place}", d.key),
    }
}

/// A row, gliding to its place when an error line or other content above it changes height.
pub(super) fn row_view(s: &State, d: &DialogView, r: &DialogRow, i: usize, t: &Theme) -> El {
    row_content(s, d, r, i, t).frame_motion(Motion::size(Motion::MEDIUM))
}

fn row_content(s: &State, d: &DialogView, r: &DialogRow, i: usize, t: &Theme) -> El {
    // Only rows without state are keyed by their place.
    let place = format!("app-dialog-{}-row-{i}", d.key);
    match r {
        DialogRow::Input(input) => input_row(s, d, input, i, t),
        DialogRow::Block(b) => col().key(place).w_full().children(block(s, b, i, t)),
        DialogRow::Text(sp) => col().key(place).w_full().children(spans(s, sp, t)),
        DialogRow::Controls(list) => row()
            .key(place)
            .w_full()
            .flex_wrap()
            .items_start()
            .gap(CONTROL_GAP)
            .children(list.iter().enumerate().map(|(j, c)| {
                let key = control_key(d, c, &format!("row-{i}-{j}"));
                outside(s, c, key, t)
            })),
        DialogRow::Section { section, accessory } => row()
            .key(place)
            .w_full()
            .gap(z(9.6))
            .center_y()
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .children(block(s, section, i, t)),
            )
            .child({
                let key = control_key(d, accessory, &format!("row-{i}-accessory"));
                outside(s, accessory, key, t).max_w_frac(0.5)
            }),
    }
}

/// A block without controls, as a message draws it.
fn block(s: &State, b: &BlockRow, i: usize, t: &Theme) -> Vec<El> {
    let owner = Owner {
        pane: Pane::Channel,
        ts: "dialog",
        menu: false,
    };
    let list = std::slice::from_ref(b);
    blocks::blocks(s, list, &format!("dialog-{i}"), owner, None, t)
}

fn label_line(input: &InputRow, t: &Theme) -> El {
    row()
        .w_full()
        .flex_wrap()
        .gap(z(4.0))
        .child(
            text(input.label.clone())
                .font(TextStyle::new(MODAL_BODY_FONT, 700.0))
                .color(t.text_strong)
                .wrap()
                .max_w_full()
                .min_w(0.0),
        )
        .children(input.mark.map(|m| {
            text(m)
                .font(TextStyle::new(MODAL_BODY_FONT, 400.0))
                .color(t.text_secondary)
        }))
}

fn input_row(s: &State, d: &DialogView, input: &InputRow, i: usize, t: &Theme) -> El {
    let error = input.error.is_some();
    let (key, field) = match &input.field {
        InputField::Text(f) => {
            let key = element_key(d, &f.id);
            let field = text_box(s, d, f, &input.label, error, key.clone(), t);
            (key, field)
        }
        InputField::Control(c) => {
            let key = control_key(d, c, &format!("row-{i}"));
            let field = match c.kind {
                Kind::Checkboxes | Kind::Radios => {
                    choice_group(s, c, key.clone(), None, input.reports, t)
                }
                _ => {
                    let clear = input.can_clear.then(|| clear_x(c, &input.label, &key, t));
                    select_box(c, &input.label, error, key.clone(), clear, t)
                }
            };
            (key, field)
        }
        InputField::Unsupported(why) => (
            format!("app-dialog-{}-row-{i}", d.key),
            form_modal::field_frame(error, t).child(
                text(*why)
                    .font(TextStyle::new(MODAL_BODY_FONT + z(1.0), 400.0))
                    .color(t.text_tertiary)
                    .truncate()
                    .min_w(0.0)
                    .shrink(),
            ),
        ),
    };
    col()
        .key(format!("{key}-field"))
        .w_full()
        .gap(z(6.0))
        .child(label_line(input, t))
        .child(field)
        .children(match &input.field {
            InputField::Control(c) if c.kind == Kind::Radios && input.can_clear && c.enabled => {
                Some(clear_link(c, &key, t))
            }
            _ => None,
        })
        .children(input.error.as_ref().map(|e| {
            let id = format!("{key}-error");
            fade_through(id.clone(), error_line(id, e, t)).w_full()
        }))
        .children(input.hint.as_ref().map(|h| {
            text(h.clone())
                .font(TextStyle::new(SECONDARY_FONT + z(1.0), 400.0))
                .color(t.text_secondary)
                .wrap()
                .w_full()
                .min_w(0.0)
        }))
}

/// A text, number, email or link field; a long text grows with what is typed.
fn text_box(
    s: &State,
    d: &DialogView,
    f: &TextField,
    label: &str,
    error: bool,
    key: String,
    t: &Theme,
) -> El {
    let Some(state) = s.app_dialog.fields.get(&f.id) else {
        return form_modal::field_frame(error, t);
    };
    let multiline = f.kind == TextKind::Plain { multiline: true };
    let id = f.id.clone();
    let mut input = text_input(&state.edit, TextStyle::new(MODAL_BODY_FONT + z(1.0), 400.0))
        .key(key)
        .grow(1.0)
        .min_w(0.0)
        .color(t.text_body)
        .no_focus_ring()
        .label(label.to_string());
    if let Some(p) = &f.placeholder {
        input = input.placeholder(p.clone(), t.text_tertiary);
    }
    if f.enabled {
        let (edit_id, typed_id, enter_id) = (id.clone(), id.clone(), id);
        let (enter_sends, dialog) = (f.enter_sends, d.key);
        input = input
            .on_edit_opt(edit_access_opt(move |s: &mut State| {
                s.app_dialog.fields.get_mut(&edit_id).map(|f| &mut f.edit)
            }))
            .on_input_change(move |s: &mut State, tx: &mut Tx| {
                tx.instant();
                s.dialog_typed(&typed_id);
            })
            // A focused field would take Escape to blur.
            .on_key_preview(move |s: &mut State, ev: &KeyEvent, _: &mut Tx| {
                let closes = ev.key == Key::Escape && ev.mods == Mods::NONE;
                if closes {
                    s.dialog_close(dialog, false);
                }
                closes
            });
        if !multiline {
            input = input.on_submit(move |s: &mut State, _: &mut Tx| {
                if enter_sends {
                    s.command(Command::EnterDialogText {
                        id: enter_id.clone(),
                    });
                } else {
                    s.dialog_submit();
                }
            });
        }
    }
    let frame = if multiline {
        let grown = auto_grow(input.return_inserts_newline(true), 3, 8);
        row()
            .w_full()
            .px(z(9.6))
            .py(z(8.0))
            .radius(MODAL_BUTTON_RADIUS)
            .border(
                if error { 1.0 } else { z(0.8) },
                if error { t.danger } else { t.composer_border },
            )
            .focus_within_ring(z(0.8), 0.0, t.accent_blue)
            .child(grown)
    } else {
        form_modal::field_frame(error, t).child(input.single_line())
    };
    dimmed(frame, f.enabled)
}

fn dimmed(e: El, enabled: bool) -> El {
    if enabled {
        e
    } else {
        e.opacity(CONTROL_DISABLED_OPACITY)
    }
}

/// A menu or a picker as a form box.
fn select_box(
    c: &Control,
    label: &str,
    error: bool,
    key: String,
    clear: Option<El>,
    t: &Theme,
) -> El {
    let picked = c.selected.as_ref().filter(|s| !s.texts.is_empty());
    let (words, color) = match picked {
        Some(s) => (s.texts.join(", "), t.text_body),
        None => (c.label.clone(), t.text_tertiary),
    };
    let frame = form_modal::field_frame(error, t)
        .key(key.clone())
        .role("button")
        .label(label.to_string())
        .child(
            text(words)
                .font(TextStyle::new(MODAL_BODY_FONT + z(1.0), 400.0))
                .color(color)
                .truncate()
                .min_w(0.0)
                .shrink(),
        )
        .child(spacer())
        .children(clear.filter(|_| c.enabled))
        .child(icon(&icons::CHEVRON_DOWN, CONTROL_CHEVRON).color(t.text_secondary));
    if c.busy {
        return waiting(frame).opacity(CONTROL_DISABLED_OPACITY);
    }
    if !c.enabled {
        return clickable(frame, Color::TRANSPARENT, DISABLED).opacity(CONTROL_DISABLED_OPACITY);
    }
    let c = c.clone();
    clickable(
        frame,
        t.hover_pane,
        Some(move |s: &mut State, tx: &mut Tx| s.open_dialog_choice(&key, &c, tx)),
    )
    .press_on_return()
}

/// A control outside a form field, as a message draws it.
fn outside(s: &State, c: &Control, key: String, t: &Theme) -> El {
    let c = ControlRow {
        press: None,
        control: Box::new(c.clone()),
    };
    controls::control(s, &c, key, None, t)
}

/// The small x in a box that can be emptied.
fn clear_x(c: &Control, label: &str, key: &str, t: &Theme) -> El {
    let (c, anchor) = (c.clone(), key.to_string());
    let words = format!("Clear {label}");
    clickable(
        row()
            .key(format!("{key}-clear"))
            .role("button")
            .label(words.clone())
            .help(words)
            .size(z(16.0), z(16.0))
            .radius(z(8.0))
            .center()
            .child(icon(&icons::CLOSE, z(9.0)).color(t.text_secondary)),
        t.hover_pane,
        Some(move |s: &mut State, tx: &mut Tx| s.dialog_clear(&anchor, &anchor, &c, tx)),
    )
    .press_on_return()
}

/// The "Clear" under radios with a choice.
fn clear_link(c: &Control, key: &str, t: &Theme) -> El {
    let (c, anchor) = (c.clone(), key.to_string());
    // The first option takes the focus the link had.
    let first = format!("{key}-option-0");
    let link = clickable(
        row()
            .key(format!("{key}-clear"))
            .role("button")
            .label(format!("Clear {}", c.label))
            .radius(CHECKBOX_RADIUS)
            .child(
                text("Clear")
                    .font(TextStyle::new(SECONDARY_FONT + z(1.0), 700.0))
                    .color(t.link),
            ),
        t.hover_pane,
        Some(move |s: &mut State, tx: &mut Tx| s.dialog_clear(&anchor, &first, &c, tx)),
    )
    .press_on_return();
    fade_through(format!("{key}-clear-slot"), row().w_full().child(link)).w_full()
}
