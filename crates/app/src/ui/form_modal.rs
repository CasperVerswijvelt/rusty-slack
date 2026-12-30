//! The form modal: a title, one labelled text field, an optional toggle row, an error line under
//! the field, and Cancel and a primary button. Generic: the caller gives the texts and what
//! submit does. Enter submits, Esc cancels, the primary button is disabled while the field is
//! blank or the form is busy. Submitting does not close it: the caller closes it with
//! `State::close_form` (or shows an error and clears `busy`) once its work is done.
//! It shows at once and fades out over `Motion::SHORT`, like every modal.

use super::edit_flow::Return;
use super::{
    State, checkbox,
    clickable::{clickable, roomy, tall},
    emoji_picker, icons,
    modal::{self, Kind},
    pending_edit,
    theme::*,
};
use rune::{
    Color, El, Key, KeyEvent, Mods, Span, TextEdit, TextStyle, Tx, col, edit_access_opt, icon,
    rich, row, spacer, text, text_input,
};
use slack_core::{Command, FormKey, FormText};
use slack_core::{chars_left_label, emoji_button_label};
use std::sync::Arc;

/// The field's inset on both sides: the "#" and the counter sit this far in.
const FIELD_INSET: f32 = 12.0;

/// Space between the name field and a toggle ("Make private").
const TOGGLE_GAP: f32 = 20.0;

/// Key of the text field: focused on open.
pub(super) const INPUT_KEY: &str = "form-input";

/// Key of the optional second field.
pub(super) const SECOND_KEY: &str = "form-input-2";

/// Key of the emoji button before the text, which the picker hangs from.
const EMOJI_KEY: &str = "form-emoji";

/// The emoji buttons in the field, their emoji and the remove cross.
const FORM_EMOJI_BUTTON: f32 = z(26.0);
const FORM_EMOJI: f32 = z(18.0);
const FORM_EMOJI_REMOVE: f32 = z(12.0);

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
    /// An emoji button before the text (of the second field, when there is one), holding this
    /// name ("" is none). Submit reads it with [`State::form_emoji`].
    pub emoji: Option<String>,
    /// A grey "#" before the text (a channel name).
    pub hash: bool,
    /// A characters-left counter at the field's right end, counting down from this many.
    pub max_chars: Option<usize>,
    /// An optional second field under the first: its label, placeholder and text on open. It
    /// may stay blank; submit reads it with [`State::form_second`].
    pub second: Option<(String, String, String)>,
    /// A line of help under the field.
    pub hint: Option<String>,
    /// A byte range of the hint drawn bold.
    pub hint_bold: Option<std::ops::Range<usize>>,
    /// A blank field may be submitted (clearing a topic).
    pub allow_empty: bool,
    /// The primary button waits for a field or the emoji to differ from what it opened with.
    pub require_change: bool,
    /// A limit on the second field: how many characters are left, and what is wrong.
    pub second_limit: Option<SecondLimit>,
    /// The pending file the form edits: its thumbnail shows, and the form goes with it.
    pub file: Option<u64>,
    /// The element that gets the focus on close, in place of the field that had it.
    pub back: Option<String>,
}

pub(super) type SecondLimit = (fn(&str) -> i64, fn(&str) -> Option<&'static str>);

/// From this many characters left the second field's counter shows.
const COUNT_FROM: i64 = 100;

/// What submit does: gets the trimmed text and the toggle.
pub(super) type Submit = Arc<dyn Fn(&mut State, &mut Tx, String, bool)>;

/// The open form.
pub(super) struct Form {
    spec: Spec,
    field: TextEdit,
    field2: Option<TextEdit>,
    on: bool,
    /// The emoji button's emoji, by name; "" is none.
    emoji: String,
    error: Option<String>,
    busy: bool,
    submit: Submit,
    /// The field that had the focus: it gets it back on close.
    from: Return,
}

impl Form {
    fn can_submit(&self) -> bool {
        let text = self.field.text.trim();
        !self.busy
            && self.second_problem().is_none()
            && (self.spec.allow_empty || !text.is_empty())
            && (!self.spec.require_change || self.changed())
    }

    fn second_problem(&self) -> Option<&'static str> {
        let (_, problem) = self.spec.second_limit?;
        problem(&self.field2.as_ref()?.text)
    }

    fn changed(&self) -> bool {
        let second = self.field2.as_ref().map_or("", |e| e.text.trim());
        let was = self.spec.second.as_ref().map_or("", |s| s.2.trim());
        self.field.text.trim() != self.spec.initial.trim()
            || second != was
            || self.emoji != self.spec.emoji.as_deref().unwrap_or_default()
    }
}

impl State {
    /// The text a refused form kept, for the form that now opens. Core forgets it, so closing
    /// the form drops it.
    pub(in crate::ui) fn take_refused(&mut self, key: FormKey) -> Option<FormText> {
        let kept = self.view.refused_form(&key).cloned()?;
        self.command(Command::DropRefusedForm(key));
        Some(kept)
    }

    /// Opens a form with its field focused. Nothing opens over another modal.
    pub(super) fn open_form(&mut self, spec: Spec, submit: Submit, tx: &mut Tx) {
        let Some(from) = self.begin_stacked_modal() else {
            return;
        };
        let mut field = TextEdit::new(spec.initial.clone());
        field.set_caret(field.text.len());
        self.form = Some(Form {
            field2: spec.second.as_ref().map(|(_, _, initial)| {
                let mut e = TextEdit::new(initial.clone());
                e.set_caret(e.text.len());
                e
            }),
            emoji: spec.emoji.clone().unwrap_or_default(),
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
        if self
            .picker
            .as_ref()
            .is_some_and(|p| p.target == emoji_picker::Target::Form)
        {
            self.picker = None;
        }
        // A create form closed by the person tells core to forget its last refusal.
        if self.creating.take().is_some() {
            self.command(slack_core::Command::CloseCreateChannel);
        }
        if let Some(f) = self.form.take() {
            self.restore_focus(f.from);
        }
    }

    /// [`State::close_form`] by the person: the focus goes to the form's own `back` element.
    pub(super) fn dismiss_form(&mut self, tx: &mut Tx) {
        match self.form.as_ref().and_then(|f| f.spec.back.clone()) {
            Some(key) => {
                self.form = None;
                tx.focus(key, tx.focus_visible());
            }
            None => self.close_form(),
        }
    }

    /// The pending file the open form edits.
    pub(super) fn form_file(&self) -> Option<u64> {
        self.form.as_ref().and_then(|f| f.spec.file)
    }

    /// The trimmed text of the second field, empty when there is none.
    pub(super) fn form_second(&self) -> String {
        self.form
            .as_ref()
            .and_then(|f| f.field2.as_ref())
            .map_or_else(String::new, |e| e.text.trim().to_string())
    }

    /// The name of the form's emoji, empty for none.
    pub(super) fn form_emoji(&self) -> String {
        self.form
            .as_ref()
            .map_or_else(String::new, |f| f.emoji.clone())
    }

    /// The picker chose `name` for the form, or Remove cleared it ("").
    pub(super) fn set_form_emoji(&mut self, name: String) {
        if let Some(f) = &mut self.form {
            f.emoji = name;
        }
    }

    /// The first field takes the focus back.
    pub(super) fn focus_form(&mut self) {
        if let Some(f) = &mut self.form {
            f.field.focused = true;
        }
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
                .role("heading")
                .font(TextStyle::new(MODAL_TITLE_FONT, 900.0))
                .color(t.text_strong),
        )
        .child(spacer())
        .child(
            modal::glyph_button("form-close", "Close", &icons::CLOSE_16, t, |_| {})
                .on_press(|s: &mut State, tx: &mut Tx| s.dismiss_form(tx)),
        );
    let label = text(f.spec.label.clone())
        .font(TextStyle::new(MODAL_BODY_FONT, 700.0))
        .color(t.text_strong);
    let field = text_input(&f.field, TextStyle::new(MODAL_FIELD_FONT, 400.0))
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
        .on_key_preview(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            if ev.key == Key::Escape && ev.mods == Mods::NONE {
                s.dismiss_form(tx);
                return true;
            }
            false
        })
        .on_submit(|s: &mut State, tx: &mut Tx| s.submit_form(tx));
    let left = f
        .spec
        .max_chars
        .map(|max| max as i64 - f.field.text.chars().count() as i64);
    // With a second field (a name) the emoji goes with that one.
    let button = f.spec.emoji.is_some().then(|| emoji_button(s, &f.emoji, t));
    let remove = (!f.emoji.is_empty()).then(|| super::switcher::fade_in_out(remove_emoji(t)));
    let count = f.spec.second_limit.zip(f.field2.as_ref());
    let count = count
        .map(|((left, _), e)| left(&e.text))
        .filter(|n| *n <= COUNT_FROM)
        .map(|n| counter("form-counter", n, t));
    let (button, remove, with_second) = match f.field2 {
        Some(_) => (None, None, (button, remove.or(count))),
        None => (button, remove, (None, None)),
    };
    let boxed = field_frame(f.error.is_some(), t)
        .children(button)
        .children(f.spec.hash.then(|| {
            text("#")
                .font(TextStyle::new(MODAL_FIELD_FONT, 400.0))
                .color(t.text_tertiary)
        }))
        .child(field)
        .children(left.map(|n| counter("form-counter", n, t)))
        .children(remove);
    let thumb = f.spec.file.and_then(|id| pending_edit::thumb(s, t, id));
    let mut body = col()
        .w_full()
        .gap(z(6.0))
        .children(thumb)
        .child(label)
        .child(boxed);
    if let (Some((label, placeholder, _)), Some(e)) = (&f.spec.second, &f.field2) {
        body = body.child(second_field(label, placeholder, e, with_second, t));
    }
    if let Some(problem) = f.second_problem() {
        body = body.child(error_line("form-error-2", problem, t));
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
        body = body.child(error_line("form-error", err, t));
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
            |s: &mut State, tx: &mut Tx| s.dismiss_form(tx),
        ))
        .child(modal::button_opt(
            "form-submit",
            &f.spec.primary,
            Kind::Primary,
            modal::MEDIUM,
            t,
            primary,
        ));
    Some(modal::scrim_pinned_tx(
        modal::Frame {
            key: "form-modal".into(),
            scrim_key: "form-scrim".into(),
            role: "dialog",
            label: f.spec.title.clone(),
            w: MODAL_W,
            gap: FORM_DIALOG_GAP,
            shadow: true,
        },
        t,
        modal::footed(FORM_DIALOG_GAP, title, [body], footer),
        |s, tx| s.dismiss_form(tx),
    ))
}

/// The characters left, red when there are too many.
pub(super) fn counter(key: &'static str, n: i64, t: &Theme) -> El {
    text(n.to_string())
        .key(key)
        .label(chars_left_label(n))
        .font(TextStyle::new(SECONDARY_FONT + z(1.0), 400.0))
        .color(if n < 0 { t.danger } else { t.text_tertiary })
}

/// The button before the name: the emoji, or a smiley without one. A press opens the picker.
fn emoji_button(s: &State, name: &str, t: &Theme) -> El {
    let face = s
        .section_emoji(name, FORM_EMOJI, "form", t)
        .unwrap_or_else(|| icon(&icons::EMOJI_20, FORM_EMOJI).color(t.toolbar_glyph));
    clickable(
        row()
            .key(EMOJI_KEY)
            .role("button")
            .label(emoji_button_label(name))
            .help("Choose an emoji")
            .size(FORM_EMOJI_BUTTON, FORM_EMOJI_BUTTON)
            .radius(TOOLBAR_BUTTON_RADIUS)
            .center()
            .child(face),
        t.hover_pane,
        Some(|s: &mut State, tx: &mut Tx| {
            s.open_picker(emoji_picker::Target::Form, EMOJI_KEY.into(), tx)
        }),
    )
}

/// The cross at the field's end while there is an emoji.
fn remove_emoji(t: &Theme) -> El {
    clickable(
        row()
            .key("form-emoji-remove")
            .role("button")
            .label("Remove emoji")
            .help("Remove emoji")
            .size(FORM_EMOJI_BUTTON, FORM_EMOJI_BUTTON)
            .radius(TOOLBAR_BUTTON_RADIUS)
            .center()
            .child(icon(&icons::CLOSE_16, FORM_EMOJI_REMOVE).color(t.toolbar_glyph)),
        t.hover_pane,
        Some(|s: &mut State| {
            s.set_form_emoji(String::new());
            s.focus_form();
        }),
    )
}

/// The box around a field: its border turns red with an error.
pub(super) fn field_box(error: bool, t: &Theme) -> El {
    row()
        .w_full()
        .px(FIELD_INSET)
        .radius(MODAL_BUTTON_RADIUS)
        .border(
            if error { 1.0 } else { z(0.8) },
            if error { t.danger } else { t.composer_border },
        )
        .focus_within_ring(z(0.8), 0.0, t.focus_ring)
}

/// [`field_box`] of one line.
pub(super) fn field_frame(error: bool, t: &Theme) -> El {
    field_box(error, t).h(MODAL_FIELD_H).gap(z(4.0)).center_y()
}

/// What is wrong, under its field.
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

/// The second field with its label. Enter submits, Esc cancels, as in the first.
fn second_field(
    label: &str,
    placeholder: &str,
    edit: &TextEdit,
    (before, after): (Option<El>, Option<El>),
    t: &Theme,
) -> El {
    let input = text_input(edit, TextStyle::new(MODAL_FIELD_FONT, 400.0))
        .key(SECOND_KEY)
        .grow(1.0)
        .color(t.text_body)
        .placeholder(placeholder.to_string(), t.text_tertiary)
        .no_focus_ring()
        .label(label.to_string())
        .on_edit_opt(edit_access_opt(|s: &mut State| {
            s.form.as_mut().and_then(|f| f.field2.as_mut())
        }))
        .on_key_preview(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            if ev.key == Key::Escape && ev.mods == Mods::NONE {
                s.dismiss_form(tx);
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
        .child(
            field_frame(false, t)
                .children(before)
                .child(input)
                .children(after),
        )
}

/// A checkbox and its label; a press flips it.
fn toggle_row(label: &str, on: bool, t: &Theme) -> El {
    let size = z(14.0);
    let boxed = checkbox::checkbox(on, size, t);
    // The hover covers the box and the label only, not the row.
    row().w_full().child(roomy(
        row()
            .key("form-toggle")
            .role("checkbox")
            .label(label.to_string())
            .checked(on),
        row().gap(CHECKBOX_GAP).center_y().child(boxed).child(
            text(label.to_string())
                .font(TextStyle::new(MODAL_BODY_FONT, 400.0))
                .color(t.text_strong),
        ),
        tall(),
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
