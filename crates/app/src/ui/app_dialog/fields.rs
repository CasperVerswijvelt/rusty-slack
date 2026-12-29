//! The rows of a dialog's body: blocks as a message draws them, and form fields.

use super::{State, element_key};
use crate::ui::{
    Slot,
    attachments::spans,
    blocks::{self, Owner},
    clickable::{DISABLED, clickable, roomy, waiting},
    controls::{self, choice_group},
    form_modal::{self, error_line},
    icons,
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
        DialogRow::Block(b) => col().key(place).w_full().children(block(s, d, b, i, t)),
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
                    .children(block(s, d, section, i, t)),
            )
            .child({
                let key = control_key(d, accessory, &format!("row-{i}-accessory"));
                outside(s, accessory, key, t).max_w_frac(0.5)
            }),
    }
}

/// A block without controls, as a message draws it.
fn block(s: &State, d: &DialogView, b: &BlockRow, i: usize, t: &Theme) -> Vec<El> {
    let owner = Owner {
        pane: s.pane(Slot::Channel),
        ts: "dialog",
        menu: false,
    };
    let list = std::slice::from_ref(b);
    // The dialog's key: a picture folded here stays open in another dialog.
    let scope = format!("dialog-{}-{i}", d.key);
    blocks::blocks(s, list, &scope, owner, blocks::Pictures::Fixed, t)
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
            let field = text_box(s, d, f, input, key.clone(), t);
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
                    select_box(c, input, key.clone(), clear, t)
                }
            };
            (key, field)
        }
        InputField::Unsupported(why) => (
            format!("app-dialog-{}-row-{i}", d.key),
            frame(error, t).child(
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

/// [`form_modal::field_frame`] at the height of the app dialog's approved mockup.
fn frame(error: bool, t: &Theme) -> El {
    form_modal::field_frame(error, t).h(z(34.0))
}

/// A text, number, email or link field; a long text grows with what is typed.
fn text_box(
    s: &State,
    d: &DialogView,
    f: &TextField,
    input: &InputRow,
    key: String,
    t: &Theme,
) -> El {
    let (error, label) = (input.error.is_some(), input.spoken());
    let Some(state) = s.app_dialog.fields.get(&f.id) else {
        return frame(error, t);
    };
    let multiline = f.kind == TextKind::Plain { multiline: true };
    let id = f.id.clone();
    let mut input = text_input(&state.edit, TextStyle::new(MODAL_BODY_FONT + z(1.0), 400.0))
        .key(key)
        .grow(1.0)
        .min_w(0.0)
        .color(t.text_body)
        .no_focus_ring()
        .label(label);
    if let Some(p) = &f.placeholder {
        input = input.placeholder(p.clone(), t.text_tertiary);
    }
    // A focused field would take Escape to blur, also while it takes no text.
    let dialog = d.key;
    input = input.on_key_preview(move |s: &mut State, ev: &KeyEvent, _: &mut Tx| {
        let closes = ev.key == Key::Escape && ev.mods == Mods::NONE;
        if closes {
            s.dialog_close(dialog, false);
        }
        closes
    });
    if f.enabled {
        let (edit_id, typed_id, enter_id) = (id.clone(), id.clone(), id);
        let enter_sends = f.enter_sends;
        input = input
            .on_edit_opt(edit_access_opt(move |s: &mut State| {
                s.app_dialog.fields.get_mut(&edit_id).map(|f| &mut f.edit)
            }))
            .on_input_change(move |s: &mut State, tx: &mut Tx| {
                tx.instant();
                s.dialog_typed(&typed_id);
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
        form_modal::field_box(error, t).py(z(8.0)).child(grown)
    } else {
        frame(error, t).child(input.single_line())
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
fn select_box(c: &Control, input: &InputRow, key: String, clear: Option<El>, t: &Theme) -> El {
    let chosen = c.selected.as_ref().is_some_and(|s| !s.texts.is_empty());
    let color = if chosen { t.text_body } else { t.text_tertiary };
    let words = c.shown();
    let frame = frame(input.error.is_some(), t)
        .key(key.clone())
        .role("button")
        .label(input.spoken())
        .child(
            text(words.clone())
                .font(TextStyle::new(MODAL_BODY_FONT + z(1.0), 400.0))
                .color(color)
                .truncate()
                .help_when_truncated(words)
                .min_w(0.0)
                .shrink(),
        )
        .child(spacer())
        .children(clear.filter(|_| c.enabled))
        .child(icon(&icons::CHEVRON_DOWN_11, CONTROL_CHEVRON).color(t.text_secondary));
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
        Some(move |s: &mut State, tx: &mut Tx| s.open_control(None, &key, &c, tx)),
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
    let target = row()
        .key(format!("{key}-clear"))
        .role("button")
        .label(words.clone())
        .help(words)
        .radius(z(10.0));
    let drawn = row()
        .size(z(16.0), z(16.0))
        .radius(z(8.0))
        .center()
        .child(icon(&icons::CLOSE_11, z(9.0)).color(t.text_secondary));
    roomy(
        target,
        drawn,
        (z(2.0), z(2.0)),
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
