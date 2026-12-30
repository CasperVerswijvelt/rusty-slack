//! The link dialog (Cmd+Shift+U and the strip's link button): "Add link", or "Edit link" with the
//! caret on a link, with the fields Text and Link. What is an address is core's (`link_url`); the
//! dialog only maps it onto the field's link mark. It shows at once and fades out over
//! `Motion::SHORT`, like every modal.

use super::{
    State,
    clickable::clickable,
    form_modal::{error_line, field_frame},
    format_strip::Field,
    icons,
    modal::{self, Kind},
    theme::*,
};
use rune::{
    El, Key, KeyEvent, Mark, Mods, TextEdit, TextStyle, Tx, col, edit_access_opt, icon, row,
    spacer, text, text_input,
};
use slack_core::{link_problem, link_url};
use std::ops::Range;

const TEXT_KEY: &str = "link-text";
const URL_KEY: &str = "link-url";

/// The open dialog: which field it came from, the range the link goes on, and its two inputs.
pub(super) struct LinkDialog {
    pub(super) field: Field,
    /// The caret was on a link: the title says "Edit link".
    editing: bool,
    /// Bytes of the field the link covers; empty to insert at the caret.
    range: Range<usize>,
    /// What that range held when the dialog opened.
    original: String,
    /// The range holds a mention or an emoji: its text is shown but not edited.
    locked: bool,
    text: TextEdit,
    url: TextEdit,
    /// The address as Enter was last pressed on it or its field left: while it still reads
    /// so, one that is no link is told.
    done: Option<String>,
}

impl LinkDialog {
    fn address(&self) -> Option<String> {
        link_url(&self.url.text)
    }
}

impl State {
    /// Opens the dialog on `field`: on the link under the caret, else on the selection (or an
    /// empty range at the caret). Nothing opens over another modal.
    pub(super) fn open_link_dialog(&mut self, field: Field, tx: &mut Tx) {
        let Some(edit) = self.field_mut(&field) else {
            return;
        };
        let (a, b) = edit.range();
        let on_link = edit.active_link().map(str::to_string);
        let range = match &on_link {
            Some(url) => edit
                .marks()
                .iter()
                .find(|m| {
                    matches!(&m.mark, Mark::Link(u) if u == url) && m.start <= a && b <= m.end
                })
                .map_or(a..b, |m| m.start..m.end),
            None => a..b,
        };
        let original = edit.text.get(range.clone()).unwrap_or_default().to_string();
        let locked = edit
            .pills()
            .any(|(r, _)| r.start < range.end && range.start < r.end);
        let mut text = TextEdit::new(original.clone());
        text.set_caret(text.text.len());
        let mut url = TextEdit::new(on_link.clone().unwrap_or_default());
        url.set_caret(url.text.len());
        let dialog = LinkDialog {
            field,
            editing: on_link.is_some(),
            range,
            locked,
            // The text is the first thing to give; with one already there, the address is.
            original,
            text,
            url,
            done: None,
        };
        // The field loses its focus to the modal; closing gives it back.
        let focus_text = dialog.original.is_empty();
        if self.begin_modal().is_none() {
            return;
        }
        self.link_dialog = Some(dialog);
        tx.focus(if focus_text { TEXT_KEY } else { URL_KEY }, true);
    }

    /// Closes the dialog and gives the focus back to its field.
    pub(super) fn close_link_dialog(&mut self) {
        if let Some(d) = self.link_dialog.take()
            && let Some(edit) = self.field_mut(&d.field)
        {
            edit.focused = true;
        }
    }

    /// Save: puts the link on the range. Changed text replaces the range's (its marks go with
    /// it); an empty Text field takes the address as its text.
    fn save_link(&mut self) {
        let Some(d) = self.link_dialog.as_mut() else {
            return;
        };
        let Some(url) = d.address() else {
            d.done = Some(d.url.text.clone());
            return;
        };
        let typed = d.text.text.trim();
        let label = match (d.locked, typed.is_empty()) {
            (true, _) => d.original.clone(),
            (false, true) if d.original.is_empty() => url.clone(),
            (false, true) => d.original.clone(),
            (false, false) => typed.to_string(),
        };
        let (field, range, original) = (d.field.clone(), d.range.clone(), d.original.clone());
        if let Some(edit) = self.field_mut(&field) {
            let end = if label == original {
                range.end
            } else {
                edit.set_selection(range.start, range.end);
                edit.insert(&label);
                range.start + label.len()
            };
            edit.set_selection(range.start, end);
            edit.set_link(Some(&url));
            // Typing goes on outside the link.
            edit.set_caret(end);
            edit.set_link(None);
        }
        if let Field::Composer(id) = &field {
            self.draft_edited(id);
        }
        self.close_link_dialog();
    }
}

/// The dialog and its scrim, while open.
pub(super) fn view(s: &State, t: &Theme) -> Option<El> {
    let d = s.link_dialog.as_ref()?;
    let title = if d.editing { "Edit link" } else { "Add link" };
    let head = row()
        .w_full()
        .center_y()
        .child(
            text(title)
                .role("heading")
                .font(TextStyle::new(MODAL_TITLE_FONT, 900.0))
                .color(t.text_strong),
        )
        .child(spacer())
        .child(
            clickable(
                row()
                    .key("link-close")
                    .role("button")
                    .label("Close")
                    .help("Close")
                    .size(THREAD_CLOSE_BUTTON, THREAD_CLOSE_BUTTON)
                    .radius(TOOLBAR_BUTTON_RADIUS)
                    .center()
                    .child(icon(&icons::CLOSE_16, THREAD_CLOSE_GLYPH).color(t.toolbar_glyph)),
                t.hover_pane,
                Some(|s: &mut State| s.close_link_dialog()),
            )
            .keyboard_focus_only(),
        );
    let text_field = input("Text", TEXT_KEY, &d.text, d.locked, t, |s| {
        s.link_dialog.as_mut().map(|d| &mut d.text)
    });
    let url_field = input("Link", URL_KEY, &d.url, false, t, |s| {
        s.link_dialog.as_mut().map(|d| &mut d.url)
    });
    let done = d.done.as_deref() == Some(d.url.text.as_str());
    let problem = link_problem(&d.url.text, done);
    let problem = problem.map(|words| error_line("link-error", words, t));
    let url_field = url_field.children(problem);
    let save = d
        .address()
        .is_some()
        .then_some(|s: &mut State, _: &mut Tx| s.save_link());
    let footer = row()
        .w_full()
        .gap(MODAL_BUTTON_GAP)
        .child(spacer())
        .child(modal::button(
            "link-cancel",
            "Cancel",
            Kind::Outline,
            modal::MEDIUM,
            t,
            |s: &mut State, _: &mut Tx| s.close_link_dialog(),
        ))
        .child(modal::button_opt(
            "link-save",
            "Save",
            Kind::Primary,
            modal::MEDIUM,
            t,
            save,
        ));
    Some(modal::scrim(
        modal::Frame {
            key: "link-dialog".into(),
            scrim_key: "link-scrim".into(),
            role: "dialog",
            label: title.into(),
            w: LINK_DIALOG_W,
            gap: FORM_DIALOG_GAP,
            shadow: true,
        },
        t,
        [head, text_field, url_field, footer],
        |s| s.close_link_dialog(),
    ))
}

/// A labelled field. A locked one shows at half opacity and takes no typing.
fn input(
    label: &str,
    key: &str,
    edit: &TextEdit,
    locked: bool,
    t: &Theme,
    access: fn(&mut State) -> Option<&mut TextEdit>,
) -> El {
    let url = key == URL_KEY;
    let field = text_input(edit, TextStyle::new(MODAL_FIELD_FONT, 400.0))
        .key(key.to_string())
        .grow(1.0)
        .color(t.text_body)
        .no_focus_ring()
        .label(label.to_string())
        .on_focus_change(move |s: &mut State, on: bool, _: &mut Tx| {
            if let Some(d) = s.link_dialog.as_mut().filter(|_| !on && url) {
                d.done = Some(d.url.text.clone());
            }
        })
        .read_only(locked)
        .on_edit_opt(edit_access_opt(access))
        .on_key_preview(|s: &mut State, ev: &KeyEvent, _: &mut Tx| {
            if ev.key == Key::Escape && ev.mods == Mods::NONE {
                s.close_link_dialog();
                return true;
            }
            false
        })
        .on_submit(|s: &mut State, _: &mut Tx| s.save_link());
    col()
        .w_full()
        .gap(z(6.0))
        .opacity(if locked { 0.5 } else { 1.0 })
        .child(
            text(label.to_string())
                .font(TextStyle::new(MODAL_BODY_FONT, 700.0))
                .color(t.text_strong),
        )
        .child(field_frame(false, t).child(field))
}
