//! The dialog an app opens, drawn from [`DialogView`] with the shared modal look: a header that
//! stays, a body that scrolls and a footer that stays. Core decides what is in it and checks it;
//! this draws it and sends commands. It shows and goes like every modal.

use super::edit_flow::Return;
use super::{
    Pane, State,
    attachments::spans,
    avatar,
    blocks::{self, Owner},
    bounds,
    clickable::{DISABLED, clickable},
    controls::choice_group,
    empty, form_modal, icons, modal,
    theme::*,
};
use rune::{
    Color, El, Key, KeyEvent, Mods, TextEdit, TextStyle, Tx, auto_grow, col, edit_access_opt, icon,
    row, spacer, text, text_input,
};
use slack_core::dialogs::view_data::{
    DialogRow, DialogView, InputField, InputRow, Phase, TextField, TextKind,
};
use slack_core::interact::control::{Control, Kind};
use slack_core::interact::{Choice, ControlId};
use slack_core::{BlockRow, Command, ControlStyle, ViewState, initial};
use std::collections::HashMap;

/// What the UI keeps of the open dialog, per workspace.
#[derive(Default)]
pub(super) struct DialogUi {
    /// The dialog the fields belong to.
    key: Option<u64>,
    fields: HashMap<ControlId, Field>,
    /// The field that had the focus before the first dialog: it gets it back.
    from: Option<Return>,
}

/// One text field: what is in it, and the last text core had.
struct Field {
    edit: TextEdit,
    seen: String,
}

fn text_fields(d: &DialogView) -> impl Iterator<Item = &TextField> {
    d.rows.iter().filter_map(|r| match r {
        DialogRow::Input(i) => match &i.field {
            InputField::Text(f) => Some(f),
            _ => None,
        },
        _ => None,
    })
}

fn field_edit(value: &str) -> TextEdit {
    let mut e = TextEdit::new(value.to_string());
    e.set_caret(e.text.len());
    e
}

impl State {
    /// A new view, before it replaces the old one. A dialog that comes or goes takes the
    /// popovers it opened with it. Gives the focus to restore once the last one is gone.
    pub(super) fn dialog_view_taken(&mut self, next: &ViewState) -> Option<Return> {
        let new = next.dialog.as_deref();
        let key = new.map(|d| d.key);
        if key != self.app_dialog.key {
            let first = self.app_dialog.key.is_none();
            if first {
                self.app_dialog.from = self.begin_modal();
            }
            self.menu = None;
            self.control_popover.take_if(|p| p.is_of_dialog());
            self.app_picker.open.take_if(|p| p.owner.is_none());
            self.confirm_use.take_if(|c| c.owner.is_none());
            self.app_dialog.fields.clear();
            self.app_dialog.key = key;
        }
        let Some(new) = new else {
            return self.app_dialog.from.take();
        };
        for f in text_fields(new) {
            let field = self
                .app_dialog
                .fields
                .entry(f.id.clone())
                .or_insert_with(|| Field {
                    edit: field_edit(&f.value),
                    seen: f.value.clone(),
                });
            // Core's text replaces the field's only where the writer has not moved on.
            if field.seen != f.value {
                if field.edit.text == field.seen {
                    field.edit = field_edit(&f.value);
                }
                field.seen = f.value.clone();
            }
        }
        None
    }

    fn dialog_typed(&mut self, id: &ControlId) {
        let Some(f) = self.app_dialog.fields.get(id) else {
            return;
        };
        let text = f.edit.text.clone().into();
        self.command(Command::SetDialogText {
            id: id.clone(),
            text,
        });
    }

    fn dialog_submit(&mut self) {
        let Some(key) = self.view.dialog.as_deref().filter(|d| can_submit(d)) else {
            return;
        };
        let key = key.key;
        self.command(Command::SubmitDialog { key });
    }

    fn dialog_close(&mut self, key: u64, all: bool) {
        self.command(Command::CloseDialog { key, all });
    }
}

fn can_submit(d: &DialogView) -> bool {
    d.submit_enabled && matches!(d.phase, Phase::Ready | Phase::Failed(_))
}

/// The dialog and its scrim, while one is open.
pub(super) fn view(s: &State, t: &Theme) -> Option<El> {
    let d = s.view.dialog.as_deref()?;
    let key = d.key;
    let surface = col()
        .key("app-dialog")
        .role("dialog")
        .label(d.title.clone())
        .w(MODAL_W)
        .radius(MODAL_RADIUS)
        .fill(t.pane_bg)
        .border(z(0.8), t.popup_ring)
        .shadow(18.0, 48.0, t.modal_shadow)
        .child(header(s, d, t))
        .child(body(s, d, t))
        .children(failure(d, t))
        .child(footer(d, t));
    Some(modal::layer(
        "app-dialog-scrim",
        None,
        t,
        surface,
        move |s: &mut State| s.dialog_close(key, false),
    ))
}

/// A square glyph button of the header. The fields keep the focus a modal gives.
fn glyph_button(
    key: &str,
    label: &'static str,
    glyph: &'static rune::Icon,
    t: &Theme,
    action: impl Fn(&mut State) + 'static,
) -> El {
    clickable(
        row()
            .key(key.to_string())
            .role("button")
            .label(label)
            .help(label)
            .size(THREAD_CLOSE_BUTTON, THREAD_CLOSE_BUTTON)
            .radius(TOOLBAR_BUTTON_RADIUS)
            .center()
            .child(icon(glyph, THREAD_CLOSE_GLYPH).color(t.toolbar_glyph)),
        t.hover_pane,
        Some(action),
    )
    .focusable(false)
}

fn header(s: &State, d: &DialogView, t: &Theme) -> El {
    let key = d.key;
    let mut head = row()
        .w_full()
        .center_y()
        .gap(MODAL_BUTTON_GAP)
        .px(MODAL_PAD_X)
        .pt(MODAL_TITLE_TOP)
        .pb(z(12.0));
    if d.depth > 1 {
        head = head.child(glyph_button(
            "app-dialog-back",
            "Back",
            &icons::ARROW_LEFT,
            t,
            move |s| s.dialog_close(key, false),
        ));
    }
    if let Some(app) = &d.app {
        head = head.child(avatar::tile(
            s,
            app.icon.as_ref(),
            initial(&app.name),
            MODAL_BUTTON_H,
            MODAL_RADIUS,
            MODAL_BODY_FONT,
            (t.badge_text, t.badge_bg),
        ));
    }
    head.child(
        text(d.title.clone())
            .font(TextStyle::new(MODAL_TITLE_FONT, 900.0))
            .color(t.text_strong)
            .truncate()
            .min_w(0.0)
            .shrink(),
    )
    .child(spacer())
    .child(glyph_button(
        "app-dialog-x",
        "Close",
        &icons::CLOSE,
        t,
        move |s| s.dialog_close(key, true),
    ))
}

fn error_line(key: impl Into<String>, words: &str, t: &Theme) -> El {
    text(words.to_string())
        .key(key.into())
        .role("alert")
        .font(TextStyle::new(SECONDARY_FONT + z(1.0), 400.0))
        .color(t.danger)
        .wrap()
        .w_full()
        .min_w(0.0)
}

fn body(s: &State, d: &DialogView, t: &Theme) -> El {
    let mut list = col()
        .key("app-dialog-body")
        .w_full()
        .gap(z(12.0))
        .px(MODAL_PAD_X)
        // Room for the focus ring of the first and last field.
        .py(z(2.0));
    if let Some(e) = &d.error {
        list = list.child(error_line("app-dialog-error", e, t));
    }
    if d.phase == Phase::Loading && d.rows.is_empty() {
        list = list.child(col().w_full().py(z(48.0)).items_center().child(empty::line(
            "Loading\u{2026}",
            TextStyle::new(BODY_FONT, 400.0),
            t.text_tertiary,
        )));
    }
    let rows = d.rows.iter().enumerate();
    list = list.children(rows.map(|(i, r)| dialog_row(s, r, i, t)));
    bounds::scrolling(list)
}

/// Why the last submit or load failed, above the buttons so it is seen wherever the body is.
fn failure(d: &DialogView, t: &Theme) -> Option<El> {
    let Phase::Failed(why) = &d.phase else {
        return None;
    };
    let line = error_line("app-dialog-failed", why, t);
    Some(col().w_full().px(MODAL_PAD_X).pt(z(9.6)).child(line))
}

fn footer(d: &DialogView, t: &Theme) -> El {
    let key = d.key;
    let cancel = modal::button(
        "app-dialog-cancel",
        &d.close,
        modal::Kind::Outline,
        modal::MEDIUM,
        t,
        move |s: &mut State, _: &mut Tx| s.dialog_close(key, false),
    );
    let submit = d.submit.as_ref().map(|label| {
        let action = can_submit(d).then_some(|s: &mut State, _: &mut Tx| s.dialog_submit());
        modal::button_opt(
            "app-dialog-submit",
            label,
            modal::Kind::Primary,
            modal::MEDIUM,
            t,
            action,
        )
    });
    row()
        .w_full()
        .gap(MODAL_BUTTON_GAP)
        .px(MODAL_PAD_X)
        .pt(z(12.0))
        .pb(MODAL_FOOTER_PAD_Y)
        .child(spacer())
        .child(cancel)
        .children(submit)
}

fn dialog_row(s: &State, r: &DialogRow, i: usize, t: &Theme) -> El {
    let key = format!("app-dialog-row-{i}");
    match r {
        DialogRow::Input(input) => input_row(s, input, key, t),
        DialogRow::Block(b) => col().key(key).w_full().children(block(s, b, i, t)),
        DialogRow::Text(sp) => col().key(key).w_full().children(spans(s, sp, t)),
        DialogRow::Controls(list) => row()
            .key(key.clone())
            .w_full()
            .flex_wrap()
            .items_start()
            .gap(CONTROL_GAP)
            .children(
                list.iter()
                    .enumerate()
                    .map(|(j, c)| action(s, c, format!("{key}-{j}"), t)),
            ),
        DialogRow::Section { section, accessory } => row()
            .key(key.clone())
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
            .child(action(s, accessory, format!("{key}-accessory"), t).max_w_frac(0.5)),
    }
}

/// A block without controls, as a message draws it.
fn block(s: &State, b: &BlockRow, i: usize, t: &Theme) -> Vec<El> {
    let owner = Owner {
        pane: Pane::Channel,
        ts: "dialog",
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
                .min_w(0.0),
        )
        .children(input.mark.map(|m| {
            text(m)
                .font(TextStyle::new(MODAL_BODY_FONT, 400.0))
                .color(t.text_secondary)
        }))
}

fn input_row(s: &State, input: &InputRow, key: String, t: &Theme) -> El {
    let error = input.error.is_some();
    let field = match &input.field {
        InputField::Text(f) => text_box(s, f, &input.label, error, format!("{key}-text"), t),
        InputField::Control(c) => match c.kind {
            Kind::Checkboxes | Kind::Radios => {
                choice_group(s, c, format!("{key}-choices"), None, t)
            }
            Kind::Button | Kind::Overflow | Kind::Unsupported => {
                action(s, c, format!("{key}-control"), t)
            }
            _ => select_box(c, &input.label, error, format!("{key}-select"), t),
        },
        InputField::Unsupported(why) => form_modal::field_frame(error, t).child(
            text(*why)
                .font(TextStyle::new(MODAL_BODY_FONT + z(1.0), 400.0))
                .color(t.text_tertiary)
                .truncate()
                .min_w(0.0)
                .shrink(),
        ),
    };
    col()
        .key(key.clone())
        .w_full()
        .gap(z(6.0))
        .child(label_line(input, t))
        .child(field)
        .children(
            input
                .error
                .as_ref()
                .map(|e| error_line(format!("{key}-error"), e, t)),
        )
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
fn text_box(s: &State, f: &TextField, label: &str, error: bool, key: String, t: &Theme) -> El {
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
        let enter_sends = f.enter_sends;
        let close = s.view.dialog.as_deref().map(|d| d.key);
        input = input
            .on_edit_opt(edit_access_opt(move |s: &mut State| {
                s.app_dialog.fields.get_mut(&edit_id).map(|f| &mut f.edit)
            }))
            .on_input_change(move |s: &mut State, _: &mut Tx| s.dialog_typed(&typed_id))
            .on_key_preview(move |s: &mut State, ev: &KeyEvent, _: &mut Tx| {
                if ev.key == Key::Escape && ev.mods == Mods::NONE {
                    if let Some(key) = close {
                        s.dialog_close(key, false);
                    }
                    return true;
                }
                false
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

/// A menu or a picker as a form field.
fn select_box(c: &Control, label: &str, error: bool, key: String, t: &Theme) -> El {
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
        .child(icon(&icons::CHEVRON_DOWN, CONTROL_CHEVRON).color(t.text_secondary));
    if !c.enabled {
        return clickable(frame, Color::TRANSPARENT, DISABLED).opacity(CONTROL_DISABLED_OPACITY);
    }
    let c = c.clone();
    let picker = matches!(c.kind, Kind::Date | Kind::Time | Kind::DateTime);
    clickable(
        frame,
        t.hover_pane,
        Some(move |s: &mut State, tx: &mut Tx| {
            if picker {
                s.open_app_picker(None, &key, &c, tx);
            } else {
                s.open_control_popover(None, &key, &c, tx);
            }
        }),
    )
    .press_on_return()
}

/// A control outside a form field: a button, or a menu or picker as a narrow field.
fn action(s: &State, c: &Control, key: String, t: &Theme) -> El {
    match c.kind {
        Kind::Checkboxes | Kind::Radios => choice_group(s, c, key, None, t),
        Kind::Menu { .. } | Kind::Date | Kind::Time | Kind::DateTime => {
            let label = c.label.clone();
            select_box(c, &label, false, key, t).w(CONTROL_MAX_W)
        }
        // The overflow menu belongs to a message so far: drawn, not usable.
        Kind::Button | Kind::Overflow | Kind::Unsupported => {
            let kind = match c.style {
                ControlStyle::Default => modal::Kind::Outline,
                ControlStyle::Primary => modal::Kind::Primary,
                ControlStyle::Danger => modal::Kind::Danger,
            };
            let live = c.enabled && c.kind == Kind::Button;
            let ctl = c.clone();
            let press = live.then_some(move |s: &mut State, tx: &mut Tx| match &ctl.link {
                Some(link) => {
                    let _ = tx.open_url(link);
                }
                None => s.use_control(None, &ctl, Choice::Press),
            });
            dimmed(
                modal::button_opt(&key, &c.label, kind, modal::SMALL, t, press),
                live,
            )
        }
    }
}
