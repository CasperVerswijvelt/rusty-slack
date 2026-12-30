//! The set-status modal (slack-ui.md "Set-status modal"): an emoji button and a text field, the
//! recent and default suggestions while the field is empty, a "Clear after" select (a menu of
//! `ClearAfter::ALL` and a chosen date and time, `custom.rs`), "Pause notifications" and Clear
//! status, Cancel and Save. Enter saves. The body scrolls in a low window. It shows at once and
//! fades out over `Motion::SHORT`, like every modal. What each status means is
//! `slack_core::status`, what the dialog offers is `slack_core::StatusDialog`.

mod custom;

use super::edit_flow::Return;
use super::motion::Motion;
use super::switcher::fade_through_slot;
use super::time_field::select_field;
use super::{State, clickable::clickable, emoji_picker, icons, menu, modal, theme::*};
use super::{announce::say, form_modal};
use custom::Custom;
pub(super) use custom::calendar;
use rune::{
    El, HasPopup, Key, KeyEvent, Mods, ScrollSpec, TextEdit, TextStyle, Tx, col, edit_access_opt,
    icon, row, spacer, text, text_input,
};
use rune_kit::Placement;
use slack_core::status::MAX_TEXT;
use slack_core::{
    Availability, ClearAfter, Command, EmojiRef, FormKey, FormText, StatusDialog, StatusSuggestion,
    ViewState,
};
use slack_core::{LimitSaid, emoji_button_label};

/// Key of the text field: focused on open.
pub(super) const INPUT_KEY: &str = "status-input";
const STATUS_COUNT_FROM: i64 = 20;
const EMOJI_BUTTON_KEY: &str = "status-emoji-button";
const CLEAR_AFTER_KEY: &str = "status-clear-after";

/// Pixels at 100% (slack-ui.md "Set-status modal").
const MODAL_WIDTH: f32 = 520.0;
const FIELD_RADIUS: f32 = 8.0;
const FIELD_INSET: f32 = 8.0;
const EMOJI_BUTTON: f32 = 28.0;
const PRESET_H: f32 = 40.0;
const PRESET_EMOJI: f32 = 20.0;
const TEXT_SIZE: f32 = 15.0;
/// How far the body's edges fade where more is scrolled out.
const EDGE_FADE: f32 = 24.0;

/// The open modal.
pub(super) struct StatusModal {
    pub(super) field: TextEdit,
    emoji: Option<EmojiRef>,
    clear: ClearAfter,
    /// The label of the end the status has now ([`ClearAfter::At`]), listed first in the select.
    keep: Option<(ClearAfter, String)>,
    /// "Choose date and time" is picked: it wins over `clear`.
    custom: Option<Custom>,
    /// "Pause notifications" is ticked.
    pause: bool,
    /// The field that had the focus: it gets it back on close.
    from: Return,
    /// What was said of the text's limit.
    limit_said: LimitSaid,
}

impl StatusModal {
    fn clear_label(&self) -> String {
        if self.custom.is_some() {
            return CUSTOM_LABEL.to_string();
        }
        match (&self.keep, self.clear) {
            (Some((k, label)), c) if *k == c => label.clone(),
            (_, c) => c.label().to_string(),
        }
    }

    /// When the status is to clear, or what is wrong with that end.
    fn chosen(&self, d: &StatusDialog) -> Result<ClearAfter, &'static str> {
        match &self.custom {
            Some(c) => d.custom_end(&c.date, c.time),
            None => self.clear.still_ahead(),
        }
    }

    /// The status never clears, so there is nothing to pause until.
    fn endless(&self) -> bool {
        self.custom.is_none() && self.clear == ClearAfter::Never
    }

    fn can_save(&self) -> bool {
        self.emoji.is_some() || !self.field.text.trim().is_empty()
    }
}

const CUSTOM_LABEL: &str = "Choose date and time";

impl State {
    /// Cmd+Shift+Y, the profile menu and the profile's "Update your status": opens the modal with the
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
        self.fill_status_modal(from);
        true
    }

    fn fill_status_modal(&mut self, from: Return) {
        let current = self.view.self_status.clone();
        let text = current.as_ref().map(|c| c.text.clone()).unwrap_or_default();
        let mut field = TextEdit::new(text);
        field.set_caret(field.text.len());
        let keep = current
            .as_ref()
            .and_then(|c| Some((ClearAfter::At(c.expires_at?), c.end_label.clone())));
        let mut modal = StatusModal {
            field,
            emoji: current.and_then(|c| c.emoji),
            clear: keep.as_ref().map_or(ClearAfter::Never, |k| k.0),
            keep,
            custom: None,
            pause: self.view.status_dialog.paused_by_status,
            from,
            limit_said: LimitSaid::default(),
        };
        if let Some(FormText::Status {
            text,
            emoji,
            clear,
            end_label,
            pause,
        }) = self.take_refused(FormKey::Status)
        {
            modal.field.replace_text(text);
            modal.field.set_caret(modal.field.text.len());
            modal.emoji = emoji;
            modal.clear = clear;
            modal.keep = matches!(clear, ClearAfter::At(_)).then_some((clear, end_label));
            modal.pause = pause;
        }
        self.status_modal = Some(modal);
    }

    /// Esc in the field: the open menu or calendar goes first.
    fn escape_status(&mut self) {
        if self.menu.take().is_none() && !self.close_status_calendar() {
            self.close_status_modal();
        }
    }

    /// Your status ended while the dialog shows, so its end is an error now.
    pub(super) fn status_ended(&self, before: &ViewState) -> bool {
        let ended = before.self_status.is_some() && self.view.self_status.is_none();
        ended && self.status_modal.is_some()
    }

    /// Closes the modal; the focus goes back to the composer it came from.
    pub(super) fn close_status_modal(&mut self) {
        self.menu = None;
        if let Some(m) = self.status_modal.take() {
            self.restore_focus(m.from);
        }
    }

    /// The picker chose `e` for the status.
    pub(super) fn set_status_emoji(&mut self, e: EmojiRef) {
        if let Some(m) = &mut self.status_modal {
            m.emoji = Some(e);
        }
    }

    /// A suggestion fills the emoji, the text and the clear-after.
    fn pick_suggestion(&mut self, p: StatusSuggestion) {
        if let Some(m) = &mut self.status_modal {
            m.field.replace_text(p.text);
            m.field.set_caret(m.field.text.len());
            m.field.focused = true;
            m.emoji = Some(p.emoji).filter(|e| !e.name.is_empty());
            m.clear = p.clear;
            m.custom = None;
        }
    }

    /// Enter or Save.
    fn save_status(&mut self) {
        let Some(m) = self.status_modal.as_ref().filter(|m| m.can_save()) else {
            return;
        };
        let Ok(clear) = m.chosen(&self.view.status_dialog) else {
            return;
        };
        let cmd = Command::Availability(Availability::SetStatus {
            text: m.field.text.trim().to_string(),
            emoji: m.emoji.as_ref().map(|e| e.name.clone()).unwrap_or_default(),
            clear,
            pause: m.pause && !m.endless(),
        });
        self.command(cmd);
        self.close_status_modal();
    }

    fn clear_status(&mut self) {
        self.command(Command::Availability(Availability::ClearStatus));
        self.close_status_modal();
    }

    /// The field was edited: the text is cut to what Slack takes, and the limit is said.
    fn status_input_changed(&mut self, tx: &mut Tx) {
        let Some(m) = &mut self.status_modal else {
            return;
        };
        if let Some(said) = m.limit_said.typed(m.field.text.chars().count(), MAX_TEXT) {
            say(said, tx);
        }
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
        let current = m.custom.is_none().then_some(m.clear);
        let custom = menu::Item::new("status-clear-menu-custom", CUSTOM_LABEL)
            .checked(current.is_none())
            .on(|s: &mut State, tx: &mut Tx| s.choose_custom_end(tx));
        let kept = m.keep.iter().map(|(c, l)| (*c, l.clone()));
        let items = kept
            .chain(ClearAfter::ALL.iter().map(|c| (*c, c.label().to_string())))
            .enumerate()
            .map(|(i, (c, label))| {
                menu::Item::new(format!("status-clear-menu-{i}"), label)
                    .checked(Some(c) == current)
                    .on(move |s: &mut State, _: &mut Tx| {
                        if let Some(m) = &mut s.status_modal {
                            m.clear = c;
                            m.custom = None;
                        }
                    })
            })
            .chain([custom])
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

/// The characters left of the status, shown from near its limit.
fn status_left(text: &str) -> Option<i64> {
    let left = MAX_TEXT as i64 - text.chars().count() as i64;
    (left <= STATUS_COUNT_FROM).then_some(left)
}

/// An emoji as the modal draws it: at `size` in a box of that size.
fn emoji_box(s: &State, e: &EmojiRef, size: f32, scope: &str, t: &Theme) -> El {
    row()
        .size(size, size)
        .center()
        .child(emoji_picker::glyph(s, e, size, scope, t))
}

/// A heading and its rows, keyed `<key>-<index>`: emoji, text and when it clears.
fn suggestions(
    s: &State,
    key: &'static str,
    heading: String,
    list: &[StatusSuggestion],
    t: &Theme,
) -> El {
    let font = TextStyle::new(TEXT_SIZE, 400.0);
    let rows = list.iter().enumerate().map(|(i, p)| {
        let face = (!p.emoji.name.is_empty())
            .then(|| emoji_box(s, &p.emoji, PRESET_EMOJI, &format!("{key}-{i}"), t));
        let picked = p.clone();
        clickable(
            row()
                .key(format!("{key}-{i}"))
                .role("button")
                .w_full()
                .h(PRESET_H)
                .px(FIELD_INSET)
                .gap(12.0)
                .radius(FIELD_RADIUS)
                .center_y()
                .child(row().size(PRESET_EMOJI, PRESET_EMOJI).children(face))
                .child(
                    text(p.text.clone())
                        .font(font)
                        .color(t.text_strong)
                        .truncate()
                        .min_w(0.0)
                        .shrink(),
                )
                .child(spacer())
                .child(text(p.clear.label()).font(font).color(t.text_secondary)),
            t.hover_pane,
            Some(move |s: &mut State| s.pick_suggestion(picked.clone())),
        )
        .press_on_return()
    });
    col()
        .w_full()
        .child(
            text(heading)
                .key(format!("{key}-heading"))
                .font(TextStyle::new(13.0, 700.0))
                .color(t.text_secondary)
                .mt(4.0),
        )
        .child(col().w_full().pt(z(8.0)).children(rows))
}

/// The modal and its scrim, while open.
pub(super) fn view(s: &State, t: &Theme) -> Option<El> {
    let m = s.status_modal.as_ref()?;
    let title = row()
        .w_full()
        .center_y()
        .child(
            text("Update your status")
                .role("heading")
                .font(TextStyle::new(MODAL_TITLE_FONT, 900.0))
                .color(t.text_strong),
        )
        .child(spacer())
        // The field keeps the focus a modal gives its first control.
        .child(modal::glyph_button(
            "status-close",
            "Close",
            &icons::CLOSE_16,
            t,
            |s| s.close_status_modal(),
        ));
    let face = match &m.emoji {
        Some(e) => emoji_box(s, e, PRESET_EMOJI, "status-field", t),
        None => icon(&icons::EMOJI_20, PRESET_EMOJI).color(t.toolbar_glyph),
    };
    let emoji_button = clickable(
        row()
            .key(EMOJI_BUTTON_KEY)
            .role("button")
            .label(emoji_button_label(
                m.emoji.as_ref().map_or("", |e| e.name.as_str()),
            ))
            .help("Choose an emoji")
            .size(EMOJI_BUTTON, EMOJI_BUTTON)
            .radius(TOOLBAR_BUTTON_RADIUS)
            .center()
            .child(face),
        t.hover_pane,
        Some(|s: &mut State, tx: &mut Tx| {
            s.open_picker(emoji_picker::Target::Status, EMOJI_BUTTON_KEY.into(), tx)
        }),
    );
    let field = text_input(&m.field, TextStyle::new(MODAL_FIELD_FONT, 400.0))
        .key(INPUT_KEY)
        .single_line()
        .on_mount(|_: &mut State, tx: &mut Tx| tx.focus(INPUT_KEY, true))
        .grow(1.0)
        .color(t.text_body)
        .placeholder("What's your status?", t.text_tertiary)
        .no_focus_ring()
        .label("Status")
        .on_edit_opt(edit_access_opt(|s: &mut State| {
            s.status_modal.as_mut().map(|m| &mut m.field)
        }))
        .on_input_change(|s: &mut State, tx: &mut Tx| s.status_input_changed(tx))
        .on_key_preview(|s: &mut State, ev: &KeyEvent, _: &mut Tx| {
            if ev.key == Key::Escape && ev.mods == Mods::NONE {
                s.escape_status();
                return true;
            }
            false
        })
        .on_submit(|s: &mut State, _: &mut Tx| s.save_status());
    let input = row()
        .w_full()
        .h(MODAL_FIELD_H)
        .px(FIELD_INSET)
        .gap(FIELD_INSET)
        .radius(FIELD_RADIUS)
        .border(z(0.8), t.composer_border)
        .center_y()
        .focus_within_ring(z(0.8), 0.0, t.focus_ring)
        .child(emoji_button)
        .child(field)
        .children(status_left(&m.field.text).map(|n| form_modal::counter("status-counter", n, t)));
    let dialog = &s.view.status_dialog;
    let mut body = col().w_full().gap(z(8.0)).child(input);
    // The suggestions give way to what is typed.
    if m.field.text.is_empty() {
        if !dialog.recents.is_empty() {
            let heading = "Recent".to_string();
            body = body.child(suggestions(s, "status-recent", heading, &dialog.recents, t));
        }
        let heading = format!("For {}", s.view.workspace_name);
        body = body.child(suggestions(
            s,
            "status-preset",
            heading,
            &dialog.suggestions,
            t,
        ));
    }
    let select = select_field(
        CLEAR_AFTER_KEY,
        "Clear after",
        m.clear_label(),
        HasPopup::Menu,
        t,
        |s: &mut State, _: &mut Tx| s.open_clear_after_menu(),
    )
    .w_full();
    let glide = Motion::size(Motion::MEDIUM);
    let chosen = m.chosen(dialog);
    let fields = m
        .custom
        .as_ref()
        .map(|c| ("status-custom".to_string(), custom::fields(s, c, t)));
    let hint = chosen.ok().and_then(|c| dialog.pause_hint(c));
    let until = col()
        .w_full()
        .child(select)
        .child(fade_through_slot(fields).w_full())
        .child(custom::error(chosen.err(), t));
    let body = body
        .child(
            text("Clear after")
                .font(TextStyle::new(TEXT_SIZE, 700.0))
                .color(t.text_strong)
                .mt(12.0),
        )
        .child(until)
        .child(
            col()
                .key("status-pause-slot")
                .w_full()
                .pt(z(4.0))
                .pb(z(4.0))
                .frame_motion(glide)
                .child(custom::pause_row(m.pause, m.endless(), hint, t)),
        );
    let save =
        (m.can_save() && chosen.is_ok()).then_some(|s: &mut State, _: &mut Tx| s.save_status());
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
    let body = body.key("status-body").w_full();
    let scroll = col()
        .w_full()
        .child(body)
        .scroll(ScrollSpec::default())
        .scroll_edge_fade(z(EDGE_FADE))
        .shrink()
        .min_h(0.0);
    Some(modal::scrim_pinned(
        modal::Frame {
            key: "status-modal".into(),
            scrim_key: "status-scrim".into(),
            role: "dialog",
            label: "Update your status".into(),
            w: MODAL_WIDTH,
            gap: z(12.0),
            shadow: true,
        },
        t,
        [title, scroll, footer],
        |s| s.close_status_modal(),
    ))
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
