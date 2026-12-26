//! Editing your own profile, in a dialog over your profile pane. Core gives the form
//! (`FullProfileView::edit_form`), says what is wrong with it and what a save came to; this
//! keeps what is typed.

use super::super::{
    State,
    clickable::clickable,
    form_modal,
    menu::{Anchor, Item, Menu},
    modal,
    switcher::fade_through_slot,
    theme::*,
};
use rune::{
    Color, El, HasPopup, TextEdit, TextStyle, Tx, auto_grow, col, edit_access_opt, icon, row,
    spacer, text, text_input,
};
use rune_kit::Placement;
use slack_core::{Command, EditField, EditForm, FieldId, InputKind, SaveState};

const EDIT_KEY: &str = "full-profile-edit";
/// How far the fields fade where more is scrolled out.
pub(super) const EDGE_FADE: f32 = 24.0;

/// The open edit form.
pub(crate) struct ProfileEditUi {
    /// As it was when edit opened, plus what was typed.
    form: EditForm,
    /// One per field of the form.
    inputs: Vec<TextEdit>,
    /// The `save_seq` at the Save that waits for its answer.
    sent: Option<u64>,
    /// Why the last save did not go.
    failed: Option<String>,
    /// Left while saving: only the answer is waited for.
    left: bool,
}

impl ProfileEditUi {
    fn new(form: EditForm) -> Self {
        let inputs = form.fields.iter().map(input_of).collect();
        Self {
            form,
            inputs,
            sent: None,
            failed: None,
            left: false,
        }
    }
}

fn input_of(f: &EditField) -> TextEdit {
    let mut edit = TextEdit::new(f.value.clone());
    edit.set_single_line(f.kind != InputKind::LongText);
    edit.set_caret(edit.text.len());
    edit
}

fn slug(id: &FieldId) -> &str {
    match id {
        FieldId::FullName => "full-name",
        FieldId::DisplayName => "display-name",
        FieldId::Title => "title",
        FieldId::Phone => "phone",
        FieldId::Custom(id) => id,
    }
}

fn key_of(f: &EditField) -> String {
    format!("profile-edit-{}", slug(&f.id))
}

impl State {
    /// The edit form, while it shows.
    pub(in crate::ui) fn profile_edit_shown(&self) -> Option<&ProfileEditUi> {
        let p = self.view.full_profile.as_ref()?;
        let e = self.profile_edit.as_ref()?;
        (!e.left && e.form.user_id == p.user_id).then_some(e)
    }

    /// Whether what is typed would be lost.
    pub(super) fn profile_edit_changed(&self) -> bool {
        self.profile_edit_shown()
            .is_some_and(|e| e.form.is_changed())
    }

    fn open_profile_edit(&mut self) {
        // Still saving: the same form comes back.
        if let Some(e) = &mut self.profile_edit {
            e.left = false;
            return;
        }
        let form = self.view.full_profile.as_ref().and_then(|p| p.edit_form());
        self.profile_edit = form.map(ProfileEditUi::new);
    }

    /// Esc or Cancel: back to the view, the changes dropped.
    pub(super) fn leave_profile_edit(&mut self) {
        match &mut self.profile_edit {
            Some(e) if e.sent.is_some() => e.left = true,
            _ => self.profile_edit = None,
        }
        self.profile_edit_refocus = true;
    }

    /// The form that waits for its answer is nobody's to see any more: only the answer counts.
    pub(in crate::ui) fn leave_sent_profile_edit(&mut self) {
        if let Some(e) = &mut self.profile_edit
            && e.sent.is_some()
        {
            e.left = true;
        }
    }

    fn profile_saving(&self) -> bool {
        let core = self.view.full_profile.as_ref();
        core.is_some_and(|p| p.save == SaveState::Saving)
            || self.profile_edit.as_ref().is_some_and(|e| e.sent.is_some())
    }

    /// Takes the field's text into the form.
    fn profile_typed(&mut self, i: usize) {
        if let Some(e) = &mut self.profile_edit
            && let Some(id) = e.form.fields.get(i).map(|f| f.id.clone())
        {
            e.form.set(&id, &e.inputs[i].text);
        }
    }

    fn pick_profile_option(&mut self, i: usize, value: &str) {
        if let Some(input) = self.profile_edit.as_mut().and_then(|e| e.inputs.get_mut(i)) {
            input.replace_text(value.to_string());
            self.profile_typed(i);
        }
    }

    fn open_profile_options(&mut self, i: usize) {
        let Some(f) = self
            .profile_edit
            .as_ref()
            .and_then(|e| e.form.fields.get(i))
        else {
            return;
        };
        let values = std::iter::once("").chain(f.options.iter().map(String::as_str));
        let items = values
            .enumerate()
            .map(|(n, value)| {
                let label = if value.is_empty() { "None" } else { value };
                let picked = value.to_string();
                Item::new(format!("profile-edit-option-{n}"), label.to_string())
                    .checked(value == f.value)
                    .on(move |s: &mut State, _: &mut Tx| s.pick_profile_option(i, &picked))
            })
            .collect();
        let anchor = Anchor::Element {
            key: key_of(f),
            placement: Placement::BottomStart,
            gap: MENU_GAP,
        };
        self.open_menu(Menu::new("profile-edit-options", anchor, items));
    }

    /// Save or Enter. Nothing goes without a change, with an error or twice.
    fn save_profile(&mut self) {
        if self.profile_saving() {
            return;
        }
        let Some(seq) = self.view.full_profile.as_ref().map(|p| p.save_seq) else {
            return;
        };
        let Some(e) = &mut self.profile_edit else {
            return;
        };
        if !e.form.is_changed() || !e.form.check().is_empty() {
            return;
        }
        e.sent = Some(seq);
        e.failed = None;
        let form = e.form.clone();
        self.command(Command::SaveProfile(form));
    }

    /// Back from the dialog, the focus returns to the button that opened it.
    pub(in crate::ui) fn refocus_profile_edit(&mut self, tx: &mut Tx) {
        if self.profile_edit_refocus && self.profile_edit_shown().is_none() {
            self.profile_edit_refocus = false;
            if self.view.full_profile.is_some() {
                tx.focus(EDIT_KEY, true);
            }
        }
    }

    /// A new view: a save may have its answer. A form whose profile went (a notification took
    /// you elsewhere) is kept while it holds changes, and Edit profile brings it back.
    pub(in crate::ui) fn track_profile_edit(&mut self) {
        let view = self.view.clone();
        let Some(e) = &mut self.profile_edit else {
            return;
        };
        let shows = (view.full_profile.as_ref()).is_some_and(|p| p.user_id == e.form.user_id);
        e.left |= !shows;
        let Some(sent) = e.sent else {
            if !shows && !e.form.is_changed() {
                self.profile_edit = None;
            }
            return;
        };
        let Some(answer) = view.profile_saved.as_ref().filter(|a| a.seq > sent) else {
            return;
        };
        e.sent = None;
        let left = e.left;
        match answer.failed.clone() {
            None => {
                self.profile_edit = None;
                self.profile_edit_refocus = !left;
                self.toast_on_screen("Profile saved".to_string());
            }
            // Nobody sees the form any more: the toast says it.
            Some(words) if left => {
                self.profile_edit = None;
                self.toast_on_screen(words);
            }
            Some(words) => e.failed = Some(words),
        }
    }
}

/// "Edit profile" beside the status button, once your profile is loaded.
pub(super) fn edit_button(s: &State, t: &Theme) -> El {
    let loaded = s
        .view
        .full_profile
        .as_ref()
        .is_some_and(|p| p.edit_form().is_some());
    modal::button_opt(
        EDIT_KEY,
        "Edit profile",
        modal::Kind::Outline,
        modal::MEDIUM,
        t,
        loaded.then_some(|s: &mut State, _: &mut Tx| s.open_profile_edit()),
    )
}

/// The fields, scrolling, over Cancel and Save changes.
pub(super) fn body(s: &State, e: &ProfileEditUi, t: &Theme) -> El {
    let saving = s.profile_saving();
    let errors = e.form.check();
    let mut fields = col().w_full().gap(z(12.0));
    for (i, f) in e.form.fields.iter().enumerate().filter(|(_, f)| f.enabled) {
        let error = errors.iter().find(|(id, _)| *id == f.id);
        let error = error.map(|(_, words)| words.as_str());
        fields = fields.child(field(e, i, f, error, saving, t));
    }
    // The read only ones, under one line for each reason.
    let mut reasons: Vec<&str> = Vec::new();
    for reason in e.form.fields.iter().filter_map(|f| f.reason) {
        if !reasons.contains(&reason) {
            reasons.push(reason);
        }
    }
    for (n, reason) in reasons.into_iter().enumerate() {
        let line = text(reason.to_string())
            .key(format!("profile-edit-reason-{n}"))
            .font(TextStyle::new(SECONDARY_FONT + z(1.0), 400.0))
            .color(t.text_secondary)
            .wrap()
            .w_full();
        let locked = e.form.fields.iter().filter(|f| f.reason == Some(reason));
        // A group of its own, set apart from the fields above.
        let group = col()
            .w_full()
            .gap(z(12.0))
            .mt(z(12.0))
            .child(line)
            .children(locked.map(|f| read_only(s, f, t)));
        fields = fields.child(group);
    }
    let save = (!saving && e.form.is_changed() && errors.is_empty())
        .then_some(|s: &mut State, _: &mut Tx| s.save_profile());
    let footer = row()
        .w_full()
        .gap(MODAL_BUTTON_GAP)
        .child(spacer())
        .child(modal::button(
            "profile-edit-cancel",
            "Cancel",
            modal::Kind::Outline,
            modal::MEDIUM,
            t,
            |s: &mut State, _: &mut Tx| s.leave_profile_edit(),
        ))
        .child(modal::button_opt(
            "profile-edit-save",
            if saving {
                "Saving\u{2026}"
            } else {
                "Save changes"
            },
            modal::Kind::Primary,
            modal::MEDIUM,
            t,
            save,
        ));
    let failed = e.failed.as_ref().map(|words| {
        let id = "profile-edit-failed";
        let line = form_modal::error_line(id, words, t).pb(z(12.0));
        (id.to_string(), line)
    });
    // Room for the focus ring inside the scroll area.
    let scroll = col()
        .key("profile-edit-fields")
        .w_full()
        .child(fields.px(z(2.0)).py(z(2.0)));
    col()
        .w_full()
        .gap(z(12.0))
        .shrink()
        .min_h(0.0)
        .child(super::super::bounds::scrolling(scroll).scroll_edge_fade(z(EDGE_FADE)))
        .child(
            col()
                .w_full()
                .child(fade_through_slot(failed).w_full())
                .child(footer),
        )
        .on_escape(|s: &mut State, _: &mut Tx| s.leave_profile_edit())
}

fn label(words: &str, t: &Theme) -> El {
    text(words.to_string())
        .font(TextStyle::new(MODAL_BODY_FONT, 700.0))
        .color(t.text_strong)
        .wrap_anywhere()
        .w_full()
}

/// A field that cannot be changed here: its value, nothing to focus.
fn read_only(s: &State, f: &EditField, t: &Theme) -> El {
    // As the profile shows it: a person by name, not by id.
    let shown = s.view.full_profile.as_ref().and_then(|p| {
        let mut fields = p.fields.iter();
        fields.find(|v| matches!(&f.id, FieldId::Custom(id) if *id == v.id))
    });
    let words = shown.map_or("Not set", |v| v.text.as_str());
    let value = text(words.to_string())
        .font(TextStyle::new(MODAL_BODY_FONT + z(1.0), 400.0))
        .color(t.text_body)
        .wrap_anywhere()
        .w_full();
    col()
        .key(key_of(f))
        .w_full()
        .gap(z(6.0))
        .child(label(&f.label, t))
        .child(
            form_modal::field_box(false, t)
                .min_h(z(34.0))
                .py(z(7.0))
                .child(value)
                .opacity(CONTROL_DISABLED_OPACITY),
        )
}

fn field(
    e: &ProfileEditUi,
    i: usize,
    f: &EditField,
    error: Option<&str>,
    saving: bool,
    t: &Theme,
) -> El {
    let key = key_of(f);
    let control = if f.kind == InputKind::Options {
        options_box(i, f, error.is_some(), saving, t)
    } else {
        input_box(e, i, f, error.is_some(), saving, t)
    };
    let control = if saving {
        control.opacity(CONTROL_DISABLED_OPACITY)
    } else {
        control
    };
    let hint = (!f.hint.is_empty()).then(|| {
        text(f.hint.clone())
            .font(TextStyle::new(SECONDARY_FONT + z(1.0), 400.0))
            .color(t.text_secondary)
            .wrap()
            .w_full()
    });
    let error = error.map(|words| {
        let id = format!("{key}-error");
        let line = form_modal::error_line(id.clone(), words, t).pt(z(6.0));
        (id, line)
    });
    // No gap over the error's slot: an empty one takes no room.
    let below = col()
        .w_full()
        .child(control)
        .children(hint.map(|h| h.pt(z(6.0))))
        .child(fade_through_slot(error).w_full());
    col()
        .key(format!("{key}-row"))
        .w_full()
        .gap(z(6.0))
        .child(label(&f.label, t))
        .child(below)
}

fn input_box(
    e: &ProfileEditUi,
    i: usize,
    f: &EditField,
    error: bool,
    saving: bool,
    t: &Theme,
) -> El {
    let key = key_of(f);
    let mut input = text_input(
        &e.inputs[i],
        TextStyle::new(MODAL_BODY_FONT + z(1.0), 400.0),
    )
    .key(key.clone())
    .grow(1.0)
    .min_w(0.0)
    .color(t.text_body)
    .no_focus_ring()
    .label(f.label.clone());
    if f.kind == InputKind::Date {
        input = input.placeholder("YYYY-MM-DD", t.text_tertiary);
    }
    if i == 0 {
        input = input.on_mount(move |_: &mut State, tx: &mut Tx| tx.focus(key.clone(), true));
    }
    if saving {
        // Locked, and still holding the focus: a second Enter must not land elsewhere.
        input = input.focusable(true);
    } else {
        input = input
            .on_edit_opt(edit_access_opt(move |s: &mut State| {
                s.profile_edit.as_mut().and_then(|e| e.inputs.get_mut(i))
            }))
            .on_input_change(move |s: &mut State, _: &mut Tx| s.profile_typed(i));
        if f.kind != InputKind::LongText {
            input = input.on_submit(|s: &mut State, _: &mut Tx| s.save_profile());
        }
    }
    if f.kind == InputKind::LongText {
        let grown = auto_grow(input.return_inserts_newline(true), 3, 8);
        form_modal::field_box(error, t).py(z(8.0)).child(grown)
    } else {
        form_modal::field_frame(error, t).child(input.single_line())
    }
}

fn options_box(i: usize, f: &EditField, error: bool, saving: bool, t: &Theme) -> El {
    let shown = if f.value.is_empty() { "None" } else { &f.value };
    let frame = form_modal::field_frame(error, t)
        .key(key_of(f))
        .role("button")
        .has_popup(HasPopup::Menu)
        .label(slack_core::menu_value_label(shown, &f.label))
        .child(
            text(shown.to_string())
                .font(TextStyle::new(MODAL_BODY_FONT + z(1.0), 400.0))
                .color(t.text_body)
                .truncate()
                .min_w(0.0)
                .shrink(),
        )
        .child(spacer())
        .child(icon(&super::super::icons::CHEVRON_DOWN_11, z(9.0)).color(t.text_secondary));
    let hover = if saving {
        Color::TRANSPARENT
    } else {
        t.hover_pane
    };
    let open = (!saving).then_some(move |s: &mut State| s.open_profile_options(i));
    clickable(frame, hover, open).press_on_return()
}

#[cfg(feature = "test-support")]
impl State {
    /// What the shown form's field `key` holds.
    pub fn profile_edit_text(&self, key: &str) -> Option<&str> {
        let e = self.profile_edit_shown()?;
        let i = e.form.fields.iter().position(|f| key_of(f) == key)?;
        Some(&e.inputs[i].text)
    }

    /// Locks the open form's custom fields, as on a real account.
    pub fn lock_custom_profile_fields(&mut self) {
        if let Some(e) = &mut self.profile_edit {
            e.form.allow_custom(slack_core::PROFILE_FIELDS_AVAILABLE);
        }
    }
}
