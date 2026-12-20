//! The set-status modal (slack-ui.md "Set-status modal"): an emoji button and a text field, the
//! presets while the field is empty, a "Clear after" select (a menu of `ClearAfter::ALL`) and
//! Clear status, Cancel and Save. Enter saves. It shows at once and fades out over
//! `Motion::SHORT`, like every modal. What each status means is `slack_core::status`.

use super::{
    Pane, State, clickable::clickable, emoji_picker, icons, menu, modal, switcher::appear_now,
    theme::*,
};
use rune::{
    El, Key, KeyEvent, Mods, TextEdit, TextStyle, Tx, col, edit_access_opt, icon, row, spacer,
    text, text_input,
};
use rune_kit::Placement;
use slack_core::status::{MAX_TEXT, Preset, presets};
use slack_core::{ClearAfter, Command, EmojiRef, emoji_ref};

/// Key of the text field: focused on open.
pub(super) const INPUT_KEY: &str = "status-input";
const EMOJI_BUTTON_KEY: &str = "status-emoji-button";
const CLEAR_AFTER_KEY: &str = "status-clear-after";

/// Pixels at 100% (slack-ui.md "Set-status modal").
const MODAL_WIDTH: f32 = 520.0;
const FIELD_H: f32 = 44.0;
const FIELD_RADIUS: f32 = 8.0;
const FIELD_INSET: f32 = 8.0;
const EMOJI_BUTTON: f32 = 28.0;
const PRESET_H: f32 = 40.0;
const PRESET_EMOJI: f32 = 20.0;
const TEXT_SIZE: f32 = 15.0;

/// The open modal.
pub(super) struct StatusModal {
    pub(super) field: TextEdit,
    emoji: Option<EmojiRef>,
    clear: ClearAfter,
    /// The label of the end the status has now ([`ClearAfter::At`]), listed first in the select.
    keep: Option<(ClearAfter, String)>,
    /// The pane whose composer had the focus: it gets it back on close.
    from: Pane,
}

impl StatusModal {
    fn clear_label(&self) -> String {
        match (&self.keep, self.clear) {
            (Some((k, label)), c) if *k == c => label.clone(),
            (_, c) => c.label().to_string(),
        }
    }

    fn can_save(&self) -> bool {
        self.emoji.is_some() || !self.field.text.trim().is_empty()
    }
}

impl State {
    /// Cmd+Shift+Y, the workspace menu and the profile's "Set a status": opens the modal with the
    /// current status in it. Nothing opens over another modal.
    pub(super) fn open_status_modal(&mut self, tx: &mut Tx) {
        if self.show_status_modal() {
            tx.focus(INPUT_KEY, true);
        }
    }

    /// Opens the modal; whether it did. The field takes the focus when it mounts.
    pub(super) fn show_status_modal(&mut self) -> bool {
        let Some(from) = self.begin_modal() else {
            return false;
        };
        let current = self.view.self_status.clone();
        let text = current.as_ref().map(|c| c.text.clone()).unwrap_or_default();
        let mut field = TextEdit::new(text);
        field.set_caret(field.text.len());
        let keep = current
            .as_ref()
            .and_then(|c| Some((ClearAfter::At(c.expires_at?), c.end_label.clone())));
        self.status_modal = Some(StatusModal {
            field,
            emoji: current.and_then(|c| c.emoji),
            clear: keep.as_ref().map_or(ClearAfter::Never, |k| k.0),
            keep,
            from,
        });
        true
    }

    /// Closes the modal; the focus goes back to the composer it came from.
    pub(super) fn close_status_modal(&mut self) {
        self.menu = None;
        if let Some(m) = self.status_modal.take() {
            self.focus_composer(m.from);
        }
    }

    /// The picker chose `e` for the status.
    pub(super) fn set_status_emoji(&mut self, e: EmojiRef) {
        if let Some(m) = &mut self.status_modal {
            m.emoji = Some(e);
        }
    }

    /// A preset fills the emoji, the text and the clear-after.
    fn pick_preset(&mut self, p: Preset) {
        if let Some(m) = &mut self.status_modal {
            m.field.replace_text(p.text.to_string());
            m.field.set_caret(m.field.text.len());
            m.field.focused = true;
            m.emoji = Some(emoji_ref(p.emoji.trim_matches(':')));
            m.clear = p.clear;
        }
    }

    /// Enter or Save.
    fn save_status(&mut self) {
        let Some(m) = self.status_modal.as_ref().filter(|m| m.can_save()) else {
            return;
        };
        let cmd = Command::SetStatus {
            text: m.field.text.trim().to_string(),
            emoji: m.emoji.as_ref().map(|e| e.name.clone()).unwrap_or_default(),
            clear: m.clear,
        };
        self.command(cmd);
        self.close_status_modal();
    }

    fn clear_status(&mut self) {
        self.command(Command::ClearStatus);
        self.close_status_modal();
    }

    /// The field was edited: the text is cut to what Slack takes.
    fn status_input_changed(&mut self) {
        let Some(m) = &mut self.status_modal else {
            return;
        };
        if m.field.text.chars().count() > MAX_TEXT {
            let cut: String = m.field.text.chars().take(MAX_TEXT).collect();
            m.field.replace_text(cut);
            m.field.set_caret(m.field.text.len());
        }
    }

    /// The "Clear after" menu under its field.
    fn open_clear_after_menu(&mut self) {
        let Some(m) = self.status_modal.as_ref() else {
            return;
        };
        let current = m.clear;
        let kept = m.keep.iter().map(|(c, l)| (*c, l.clone()));
        let items = kept
            .chain(ClearAfter::ALL.iter().map(|c| (*c, c.label().to_string())))
            .enumerate()
            .map(|(i, (c, label))| {
                menu::Item::new(format!("status-clear-menu-{i}"), label)
                    .checked(c == current)
                    .on(move |s: &mut State, _: &mut Tx| {
                        if let Some(m) = &mut s.status_modal {
                            m.clear = c;
                        }
                    })
            })
            .collect();
        self.open_menu(menu::Menu::new(
            "status-clear-menu",
            menu::Anchor::Element {
                key: CLEAR_AFTER_KEY.into(),
                placement: Placement::BottomStart,
                gap: 4.0,
            },
            items,
        ));
    }
}

/// An emoji as the modal draws it: at `size` in a box of that size.
fn emoji_box(s: &State, e: &EmojiRef, size: f32, scope: &str, t: &Theme) -> El {
    row()
        .size(size, size)
        .center()
        .child(emoji_picker::glyph(s, e, size, scope, t))
}

/// The modal and its scrim, while open.
pub(super) fn view(s: &State, t: &Theme) -> Option<El> {
    let m = s.status_modal.as_ref()?;
    let title = row()
        .w_full()
        .center_y()
        .child(
            text("Set a status")
                .font(TextStyle::new(MODAL_TITLE_FONT, 900.0))
                .color(t.text_strong),
        )
        .child(spacer())
        .child(
            clickable(
                row()
                    .key("status-close")
                    .role("button")
                    .label("Cancel")
                    .size(THREAD_CLOSE_BUTTON, THREAD_CLOSE_BUTTON)
                    .radius(TOOLBAR_BUTTON_RADIUS)
                    .center()
                    .child(icon(&icons::CLOSE, THREAD_CLOSE_GLYPH).color(t.toolbar_glyph)),
                t.hover_pane,
                Some(|s: &mut State| s.close_status_modal()),
            )
            // The field keeps the focus a modal gives its first control.
            .focusable(false),
        );
    let face = match &m.emoji {
        Some(e) => emoji_box(s, e, PRESET_EMOJI, "status-field", t),
        None => icon(&icons::EMOJI, PRESET_EMOJI).color(t.toolbar_glyph),
    };
    let emoji_button = clickable(
        row()
            .key(EMOJI_BUTTON_KEY)
            .role("button")
            .label("Choose an emoji")
            .size(EMOJI_BUTTON, EMOJI_BUTTON)
            .radius(TOOLBAR_BUTTON_RADIUS)
            .center()
            .child(face),
        t.hover_pane,
        Some(|s: &mut State, tx: &mut Tx| {
            s.open_picker(emoji_picker::Target::Status, EMOJI_BUTTON_KEY.into(), tx)
        }),
    );
    let field = text_input(&m.field, TextStyle::new(TEXT_SIZE, 400.0))
        .key(INPUT_KEY)
        .on_mount(|_: &mut State, tx: &mut Tx| tx.focus(INPUT_KEY, true))
        .grow(1.0)
        .color(t.text_body)
        .placeholder("What's your status?", t.text_tertiary)
        .no_focus_ring()
        .label("Status")
        .on_edit_opt(edit_access_opt(|s: &mut State| {
            s.status_modal.as_mut().map(|m| &mut m.field)
        }))
        .on_input_change(|s: &mut State, _: &mut Tx| s.status_input_changed())
        .on_key_preview(|s: &mut State, ev: &KeyEvent, _: &mut Tx| {
            if ev.key == Key::Escape && ev.mods == Mods::NONE {
                s.close_status_modal();
                return true;
            }
            false
        })
        .on_submit(|s: &mut State, _: &mut Tx| s.save_status());
    let input = row()
        .w_full()
        .h(FIELD_H)
        .px(FIELD_INSET)
        .gap(FIELD_INSET)
        .radius(FIELD_RADIUS)
        .border(z(0.8), t.composer_border)
        .center_y()
        .focus_within_ring(z(0.8), 0.0, t.accent_blue)
        .child(emoji_button)
        .child(field);
    let mut body = col().w_full().gap(z(8.0)).child(input);
    // The presets give way to what is typed.
    if m.field.text.is_empty() {
        body = body.child(
            text(format!("For {}", s.view.workspace_name))
                .key("status-preset-heading")
                .font(TextStyle::new(13.0, 700.0))
                .color(t.text_secondary)
                .mt(4.0),
        );
        body = body.child(
            col()
                .w_full()
                .children(presets().into_iter().enumerate().map(|(i, p)| {
                    let e = emoji_ref(p.emoji.trim_matches(':'));
                    clickable(
                        row()
                            .key(format!("status-preset-{i}"))
                            .role("button")
                            .w_full()
                            .h(PRESET_H)
                            .px(FIELD_INSET)
                            .gap(12.0)
                            .radius(FIELD_RADIUS)
                            .center_y()
                            .child(emoji_box(s, &e, PRESET_EMOJI, &format!("preset-{i}"), t))
                            .child(
                                text(p.text)
                                    .font(TextStyle::new(TEXT_SIZE, 400.0))
                                    .color(t.text_strong),
                            )
                            .child(spacer())
                            .child(
                                text(p.clear.label())
                                    .font(TextStyle::new(TEXT_SIZE, 400.0))
                                    .color(t.text_secondary),
                            ),
                        t.hover_pane,
                        Some(move |s: &mut State| s.pick_preset(p)),
                    )
                })),
        );
    }
    let select = clickable(
        row()
            .key(CLEAR_AFTER_KEY)
            .role("button")
            .label("Clear after")
            .w_full()
            .h(FIELD_H)
            .px(12.0)
            .radius(FIELD_RADIUS)
            .border(z(0.8), t.composer_border)
            .center_y()
            .child(
                text(m.clear_label())
                    .font(TextStyle::new(TEXT_SIZE, 400.0))
                    .color(t.text_strong),
            )
            .child(spacer())
            .child(icon(&icons::CHEVRON_DOWN, z(12.0)).color(t.text_tertiary)),
        t.hover_pane,
        Some(|s: &mut State| s.open_clear_after_menu()),
    );
    let body = body
        .child(
            text("Clear after")
                .font(TextStyle::new(TEXT_SIZE, 700.0))
                .color(t.text_strong)
                .mt(12.0),
        )
        .child(select);
    let save = m
        .can_save()
        .then_some(|s: &mut State, _: &mut Tx| s.save_status());
    let footer = row()
        .w_full()
        .gap(MODAL_BUTTON_GAP)
        .children(s.view.self_status.is_some().then(|| {
            modal::button(
                "status-clear",
                "Clear status",
                modal::Kind::Outline,
                modal::MEDIUM,
                t,
                |s: &mut State, _: &mut Tx| s.clear_status(),
            )
        }))
        .child(spacer())
        .child(modal::button(
            "status-cancel",
            "Cancel",
            modal::Kind::Outline,
            modal::MEDIUM,
            t,
            |s: &mut State, _: &mut Tx| s.close_status_modal(),
        ))
        .child(modal::button_opt(
            "status-save",
            "Save",
            modal::Kind::Primary,
            modal::MEDIUM,
            t,
            save,
        ));
    let surface = col()
        .key("status-modal")
        .role("dialog")
        .label("Set a status")
        .w(MODAL_WIDTH)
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
        .modal(true, |s: &mut State| s.close_status_modal());
    let layer = col()
        .key("status-scrim")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .center()
        .fill(t.scrim)
        .child(surface);
    Some(appear_now(layer))
}

/// Test seams.
#[cfg(feature = "test-support")]
impl State {
    /// The open status modal's text, emoji name and clear-after.
    pub fn status_modal_fields(&self) -> Option<(String, Option<String>, ClearAfter)> {
        let m = self.status_modal.as_ref()?;
        Some((
            m.field.text.clone(),
            m.emoji.as_ref().map(|e| e.name.clone()),
            m.clear,
        ))
    }
}
