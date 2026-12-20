//! The form modal: a title, one labelled text field, an optional toggle row, an error line under
//! the field, and Cancel and a primary button. Generic: the caller gives the texts and what
//! submit does. Enter submits, Esc cancels, the primary button is disabled while the field is
//! blank or the form is busy. Submitting does not close it: the caller closes it with
//! `State::close_form` (or shows an error and clears `busy`) once its work is done.
//! It shows at once and fades out over `Motion::SHORT`, like every modal.

use super::{
    Pane, State,
    clickable::clickable,
    icons,
    modal::{self, Kind},
    switcher::appear_now,
    theme::*,
};
use rune::{
    Color, El, Key, KeyEvent, Mods, Span, TextEdit, TextStyle, Tx, col, edit_access_opt, el, icon,
    rich, row, spacer, text, text_input,
};
use std::sync::Arc;

/// The field's inset on both sides: the "#" and the counter sit this far in.
const FIELD_INSET: f32 = 12.0;

/// Space between the name field and a toggle ("Make private").
const TOGGLE_GAP: f32 = 20.0;

/// Key of the text field: focused on open.
pub(super) const INPUT_KEY: &str = "form-input";

/// Key of the optional second field.
pub(super) const SECOND_KEY: &str = "form-input-2";

/// What the form shows.
#[derive(Default)]
pub(super) struct Spec {
    pub title: String,
    pub label: String,
    pub placeholder: String,
    pub primary: String,
    /// The label of the toggle row, when the form has one.
    pub toggle: Option<String>,
    /// A line under the toggle.
    pub toggle_note: Option<String>,
    /// The field's text on open.
    pub initial: String,
    /// Rewrites the text as it is typed (a channel name shows as Slack will take it).
    pub live: Option<fn(&str) -> String>,
    /// A grey "#" before the text (a channel name).
    pub hash: bool,
    /// A characters-left counter at the field's right end, counting down from this many.
    pub max_chars: Option<usize>,
    /// An optional second field under the first: its label and placeholder. It may stay blank;
    /// submit reads it with [`State::form_second`].
    pub second: Option<(String, String)>,
    /// A line of help under the field.
    pub hint: Option<String>,
    /// A byte range of the hint drawn bold.
    pub hint_bold: Option<std::ops::Range<usize>>,
    /// A blank field may be submitted (clearing a topic).
    pub allow_empty: bool,
    /// The primary button waits for the text to differ from `initial`.
    pub require_change: bool,
}

/// What submit does: gets the trimmed text and the toggle.
pub(super) type Submit = Arc<dyn Fn(&mut State, &mut Tx, String, bool)>;

/// The open form.
pub(super) struct Form {
    spec: Spec,
    field: TextEdit,
    field2: Option<TextEdit>,
    on: bool,
    error: Option<String>,
    busy: bool,
    submit: Submit,
    /// The pane whose composer had the focus: it gets it back on close.
    from: Pane,
}

impl Form {
    fn can_submit(&self) -> bool {
        let text = self.field.text.trim();
        !self.busy
            && (self.spec.allow_empty || !text.is_empty())
            && (!self.spec.require_change || text != self.spec.initial.trim())
    }
}

impl State {
    /// Opens a form with its field focused. Nothing opens over another modal.
    pub(super) fn open_form(&mut self, spec: Spec, submit: Submit, tx: &mut Tx) {
        let Some(from) = self.begin_stacked_modal() else {
            return;
        };
        let mut field = TextEdit::new(spec.initial.clone());
        field.set_caret(field.text.len());
        self.form = Some(Form {
            field2: spec.second.as_ref().map(|_| TextEdit::new(String::new())),
            spec,
            field,
            on: false,
            error: None,
            busy: false,
            submit,
            from,
        });
        tx.focus(INPUT_KEY, true);
    }

    /// Closes the form; the focus goes back to the composer it came from.
    pub(super) fn close_form(&mut self) {
        // A create form closed by the person tells core to forget its last refusal.
        if self.creating.take().is_some() {
            self.command(slack_core::Command::CloseCreateChannel);
        }
        if let Some(f) = self.form.take() {
            self.focus_composer(f.from);
        }
    }

    /// The trimmed text of the second field, empty when there is none.
    pub(super) fn form_second(&self) -> String {
        self.form
            .as_ref()
            .and_then(|f| f.field2.as_ref())
            .map_or_else(String::new, |e| e.text.trim().to_string())
    }

    /// The line under the field (`None` clears it).
    pub(super) fn set_form_error(&mut self, error: Option<String>) {
        if let Some(f) = &mut self.form {
            f.error = error;
        }
    }

    /// While busy the primary button is disabled.
    pub(super) fn set_form_busy(&mut self, busy: bool) {
        if let Some(f) = &mut self.form {
            f.busy = busy;
        }
    }

    /// The field was edited: a `live` rewrite replaces the text, the caret at its end.
    fn form_input_changed(&mut self) {
        let Some(f) = &mut self.form else {
            return;
        };
        if let Some(next) = f.spec.live.map(|live| live(&f.field.text))
            && next != f.field.text
        {
            f.field.replace_text(next);
            f.field.set_caret(f.field.text.len());
        }
    }

    /// Enter or the primary button: runs the caller's submit, unless blank or busy.
    fn submit_form(&mut self, tx: &mut Tx) {
        let Some(f) = self.form.as_mut().filter(|f| f.can_submit()) else {
            return;
        };
        // A new try clears the last error.
        f.error = None;
        let (submit, text, on) = (f.submit.clone(), f.field.text.trim().to_string(), f.on);
        submit(self, tx, text, on);
    }
}

/// The form and its scrim, while open.
pub(super) fn view(s: &State, t: &Theme) -> Option<El> {
    let f = s.form.as_ref()?;
    let title = row()
        .w_full()
        .center_y()
        .child(
            text(f.spec.title.clone())
                .font(TextStyle::new(MODAL_TITLE_FONT, 900.0))
                .color(t.text_strong),
        )
        .child(spacer())
        .child(
            clickable(
                row()
                    .key("form-close")
                    .role("button")
                    .label("Cancel")
                    .size(THREAD_CLOSE_BUTTON, THREAD_CLOSE_BUTTON)
                    .radius(TOOLBAR_BUTTON_RADIUS)
                    .center()
                    .child(icon(&icons::CLOSE, THREAD_CLOSE_GLYPH).color(t.toolbar_glyph)),
                t.hover_pane,
                Some(|s: &mut State| s.close_form()),
            )
            // The field keeps the focus a modal gives its first control (Esc cancels too).
            .focusable(false),
        );
    let label = text(f.spec.label.clone())
        .font(TextStyle::new(MODAL_BODY_FONT, 700.0))
        .color(t.text_strong);
    let field = text_input(&f.field, TextStyle::new(MODAL_BODY_FONT + z(1.0), 400.0))
        .key(INPUT_KEY)
        .grow(1.0)
        .color(t.text_body)
        .placeholder(f.spec.placeholder.clone(), t.text_tertiary)
        .no_focus_ring()
        .label(f.spec.label.clone())
        .on_edit_opt(edit_access_opt(|s: &mut State| {
            s.form.as_mut().map(|f| &mut f.field)
        }))
        .on_input_change(|s: &mut State, _: &mut Tx| s.form_input_changed())
        .on_key_preview(|s: &mut State, ev: &KeyEvent, _: &mut Tx| {
            if ev.key == Key::Escape && ev.mods == Mods::NONE {
                s.close_form();
                return true;
            }
            false
        })
        .on_submit(|s: &mut State, tx: &mut Tx| s.submit_form(tx));
    let left = f
        .spec
        .max_chars
        .map(|max| max as i64 - f.field.text.chars().count() as i64);
    let boxed = field_frame(f.error.is_some(), t)
        .children(f.spec.hash.then(|| {
            text("#")
                .font(TextStyle::new(MODAL_BODY_FONT + z(1.0), 400.0))
                .color(t.text_tertiary)
        }))
        .child(field)
        .children(left.map(|n| {
            text(n.to_string())
                .key("form-counter")
                .font(TextStyle::new(SECONDARY_FONT + z(1.0), 400.0))
                .color(if n < 0 { t.danger } else { t.text_tertiary })
        }));
    let mut body = col().w_full().gap(z(6.0)).child(label).child(boxed);
    if let (Some((label, placeholder)), Some(e)) = (&f.spec.second, &f.field2) {
        body = body.child(second_field(label, placeholder, e, t));
    }
    if let Some(hint) = &f.spec.hint {
        body = body.child(
            rich(
                hint.clone(),
                f.spec
                    .hint_bold
                    .iter()
                    .map(|r| Span::new(r.start, r.end).bold())
                    .collect(),
            )
            .key("form-hint")
            .font(TextStyle::new(SECONDARY_FONT + z(1.0), 400.0))
            .color(t.text_secondary)
            .wrap(),
        );
    }
    if let Some(err) = &f.error {
        body = body.child(
            text(err.clone())
                .key("form-error")
                .font(TextStyle::new(SECONDARY_FONT + z(1.0), 400.0))
                .color(t.danger),
        );
    }
    if let Some(label) = &f.spec.toggle {
        // 20 px under the field (the body's gap is part of it).
        body = body.child(toggle_row(label, f.on, t).pt(TOGGLE_GAP - z(6.0)));
    }
    if let Some(note) = &f.spec.toggle_note {
        body = body.child(
            text(note.clone())
                .key("form-toggle-note")
                .font(TextStyle::new(SECONDARY_FONT, 400.0))
                .color(t.text_secondary)
                .pl(z(14.0) + CHECKBOX_GAP),
        );
    }
    let primary = f
        .can_submit()
        .then_some(|s: &mut State, tx: &mut Tx| s.submit_form(tx));
    let footer = row()
        .w_full()
        .gap(MODAL_BUTTON_GAP)
        .child(spacer())
        .child(modal::button(
            "form-cancel",
            "Cancel",
            Kind::Outline,
            modal::MEDIUM,
            t,
            |s: &mut State, _: &mut Tx| s.close_form(),
        ))
        .child(modal::button_opt(
            "form-submit",
            &f.spec.primary,
            Kind::Primary,
            modal::MEDIUM,
            t,
            primary,
        ));
    let surface = col()
        .key("form-modal")
        .role("dialog")
        .label(f.spec.title.clone())
        .w(MODAL_W)
        .radius(MODAL_RADIUS)
        .fill(t.pane_bg)
        .border(z(0.8), t.popup_ring)
        .shadow(18.0, 48.0, t.modal_shadow)
        .px(MODAL_PAD_X)
        .pt(MODAL_TITLE_TOP)
        .pb(MODAL_FOOTER_PAD_Y)
        .gap(z(12.0))
        .child(title)
        .child(body)
        .child(footer)
        // Esc and a press outside cancel.
        .modal(true, |s: &mut State| s.close_form());
    let layer = col()
        .key("form-scrim")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .center()
        .fill(t.scrim)
        .child(surface);
    Some(appear_now(layer))
}

/// The box around a field: its border turns red with an error.
pub(super) fn field_frame(error: bool, t: &Theme) -> El {
    row()
        .w_full()
        .h(z(34.0))
        .px(FIELD_INSET)
        .gap(z(4.0))
        .radius(MODAL_BUTTON_RADIUS)
        .border(
            if error { 1.0 } else { z(0.8) },
            if error { t.danger } else { t.composer_border },
        )
        .center_y()
        .focus_within_ring(z(0.8), 0.0, t.accent_blue)
}

/// The second field with its label. Enter submits, Esc cancels, as in the first.
fn second_field(label: &str, placeholder: &str, edit: &TextEdit, t: &Theme) -> El {
    let input = text_input(edit, TextStyle::new(MODAL_BODY_FONT + z(1.0), 400.0))
        .key(SECOND_KEY)
        .grow(1.0)
        .color(t.text_body)
        .placeholder(placeholder.to_string(), t.text_tertiary)
        .no_focus_ring()
        .label(label.to_string())
        .on_edit_opt(edit_access_opt(|s: &mut State| {
            s.form.as_mut().and_then(|f| f.field2.as_mut())
        }))
        .on_key_preview(|s: &mut State, ev: &KeyEvent, _: &mut Tx| {
            if ev.key == Key::Escape && ev.mods == Mods::NONE {
                s.close_form();
                return true;
            }
            false
        })
        .on_submit(|s: &mut State, tx: &mut Tx| s.submit_form(tx));
    col()
        .w_full()
        .gap(z(6.0))
        .pt(z(6.0))
        .child(
            text(label.to_string())
                .font(TextStyle::new(MODAL_BODY_FONT, 700.0))
                .color(t.text_strong),
        )
        .child(field_frame(false, t).child(input))
}

/// A checkbox and its label; a press flips it.
fn toggle_row(label: &str, on: bool, t: &Theme) -> El {
    let size = z(14.0);
    let boxed = row()
        .size(size, size)
        .radius(CHECKBOX_RADIUS)
        .fill(if on { t.accent_blue } else { t.checkbox_fill })
        .border(1.0, if on { t.accent_blue } else { t.checkbox_border })
        .center()
        .child(if on {
            icon(&icons::CHECK, size * 0.8).color(t.send_text)
        } else {
            el()
        });
    // The hover covers the box and the label only, not the row.
    row().w_full().child(clickable(
        row()
            .key("form-toggle")
            .role("checkbox")
            .label(label.to_string())
            .checked(on)
            .gap(CHECKBOX_GAP)
            .center_y()
            .child(boxed)
            .child(
                text(label.to_string())
                    .font(TextStyle::new(MODAL_BODY_FONT, 400.0))
                    .color(t.text_strong),
            ),
        // No hover fill: the box is the control.
        Color::TRANSPARENT,
        Some(|s: &mut State| {
            if let Some(f) = &mut s.form {
                f.on = !f.on;
            }
        }),
    ))
}

/// Test seams: a form that sends its text on submit.
#[cfg(feature = "test-support")]
impl State {
    /// Opens a demo form (with a toggle when `toggle`). Submit sends `OpenChannel(text)`, or
    /// `OpenChannel("text+on")` with the toggle on, and closes the form.
    pub fn open_demo_form(&mut self, toggle: bool, tx: &mut Tx) {
        use slack_core::Command;
        let spec = Spec {
            title: "Create a channel".into(),
            label: "Name".into(),
            placeholder: "e.g. plan-budget".into(),
            primary: "Create".into(),
            toggle: toggle.then(|| "Make private".to_string()),
            ..Spec::default()
        };
        let submit: Submit = Arc::new(move |s, _, text, on| {
            let id = if on { format!("{text}+on") } else { text };
            s.command(Command::OpenChannel(id));
            s.close_form();
        });
        self.open_form(spec, submit, tx);
    }

    /// Shows `error` under the open form's field.
    pub fn demo_form_error(&mut self, error: &str) {
        self.set_form_error(Some(error.to_string()));
    }

    /// Whether a form is open.
    pub fn form_open(&self) -> bool {
        self.form.is_some()
    }

    /// The open form's field text.
    pub fn form_field_text(&self) -> &str {
        self.form.as_ref().map_or("", |f| f.field.text.as_str())
    }
}
