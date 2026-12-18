//! The Cmd+, Preferences modal (ruling 14): a left nav with one section, "Themes". Which colours a
//! theme has is `slack_core::palette`; this draws the choices, applies a pick at once and saves it.
//! Sizes are derived (`slack-ui.md`, "Preferences modal"). It shows at once and fades out over
//! `Motion::SHORT`, like every modal.

use super::{Pane, State, Status, clickable::clickable, icons, switcher::appear_now, theme::*};
use rune::{
    Color, El, Key, KeyEvent, Mods, TextEdit, TextStyle, Tx, col, edit_access_opt, el, icon, row,
    spacer, text, text_input,
};
use slack_core::{CUSTOM_SWATCHES, PRESETS, Rgb, Settings, ThemeId, palette};

/// Key of the custom colour field.
pub(super) const HEX_KEY: &str = "prefs-hex";

const W: f32 = 720.0;
const H: f32 = 460.0;
const RADIUS: f32 = 10.0;
const HEADER_H: f32 = 56.0;
const NAV_W: f32 = 180.0;
const PAD: f32 = 24.0;
const TILE_W: f32 = 108.0;
const TILE_GAP: f32 = 12.0;
const PREVIEW_H: f32 = 56.0;
const PREVIEW_FRAME_W: f32 = 28.0;
const PREVIEW_RADIUS: f32 = 6.0;
const RING: f32 = 2.0;
const SWATCH: f32 = 28.0;
const SWATCH_GAP: f32 = 8.0;
const FIELD_W: f32 = 140.0;
const FIELD_H: f32 = 32.0;
const FONT: f32 = 13.0;

/// The open Preferences.
pub(super) struct Prefs {
    hex: TextEdit,
    /// The field holds text that is not a colour.
    error: bool,
    /// The pane whose composer had focus when it opened: it gets the focus back.
    from: Pane,
}

impl State {
    /// Opens Preferences (Cmd+,).
    pub(super) fn open_prefs(&mut self) {
        // Not over a modal, and only with a workspace on screen (not sign-in).
        let signed_out = self.core.is_none()
            || matches!(self.view.status, Status::SignedOut | Status::NoSession);
        if self.jump.is_some()
            || self.confirm_delete.is_some()
            || self.prefs.is_some()
            || signed_out
        {
            return;
        }
        self.menu = None;
        self.picker = None;
        let thread_focused = super::pane_info(&self.view, Pane::Thread)
            .is_some_and(|p| self.composers.get(&p.id).is_some_and(|c| c.focused));
        for c in self.composers.values_mut() {
            c.focused = false;
        }
        let hex = self
            .settings
            .custom_sidebar
            .map(Rgb::to_hex)
            .unwrap_or_default();
        self.prefs = Some(Prefs {
            hex: TextEdit::new(hex),
            error: false,
            from: if thread_focused {
                Pane::Thread
            } else {
                Pane::Channel
            },
        });
    }

    fn close_prefs(&mut self) {
        if let Some(p) = self.prefs.take() {
            self.focus_composer(p.from);
        }
    }

    /// A preset: applied and saved.
    fn pick_theme(&mut self, id: ThemeId) {
        self.change_settings(|s: &mut Settings| s.theme = id);
    }

    /// A custom sidebar colour: applied and saved, and shown in the field.
    fn pick_custom(&mut self, c: Rgb) {
        if let Some(p) = &mut self.prefs {
            p.hex = TextEdit::new(c.to_hex());
            p.error = false;
        }
        self.change_settings(|s: &mut Settings| {
            s.theme = ThemeId::Custom;
            s.custom_sidebar = Some(c);
        });
    }

    /// The field changed: a colour applies, other text shows the error and saves nothing.
    fn prefs_hex_changed(&mut self) {
        let Some(p) = &mut self.prefs else { return };
        match Rgb::from_hex(&p.hex.text) {
            Some(c) => {
                p.error = false;
                self.change_settings(|s: &mut Settings| {
                    s.theme = ThemeId::Custom;
                    s.custom_sidebar = Some(c);
                });
            }
            None => p.error = !p.hex.text.trim().is_empty(),
        }
    }
}

/// The modal and its scrim, while open.
pub(super) fn modal(s: &State, t: &Theme, dark: bool) -> Option<El> {
    let p = s.prefs.as_ref()?;
    let header = row()
        .w_full()
        .h(HEADER_H)
        .px(PAD)
        .center_y()
        .child(
            text("Preferences")
                .font(TextStyle::new(MODAL_TITLE_FONT, 900.0))
                .color(t.text_strong),
        )
        .child(spacer())
        .child(clickable(
            row()
                .key("prefs-close")
                .role("button")
                .label("Close preferences")
                .size(THREAD_CLOSE_BUTTON, THREAD_CLOSE_BUTTON)
                .radius(TOOLBAR_BUTTON_RADIUS)
                .center()
                .child(icon(&icons::CLOSE, THREAD_CLOSE_GLYPH).color(t.toolbar_glyph)),
            t.hover_pane,
            Some(|s: &mut State| s.close_prefs()),
        ));
    let nav = col()
        .w(NAV_W)
        .h_full()
        .fill(t.pane_bg_raised)
        .px(12.0)
        .py(12.0)
        .child(
            row()
                .key("prefs-nav-themes")
                .role("tab")
                .label("Themes")
                .w_full()
                .h(FIELD_H)
                .px(10.0)
                .radius(6.0)
                .fill(t.accent_blue)
                .center_y()
                .child(
                    text("Themes")
                        .font(TextStyle::new(FONT + 1.0, 700.0))
                        .color(Color::WHITE),
                ),
        );
    let body = col()
        .grow(1.0)
        .h_full()
        .px(PAD)
        .py(PAD)
        .gap(12.0)
        .child(heading(t, "Themes"))
        .children(PRESETS.chunks(4).map(|ids| {
            row()
                .w_full()
                .gap(TILE_GAP)
                .children(ids.iter().map(|&id| tile(s, t, dark, id)))
        }))
        .child(el().h(8.0))
        .child(heading(t, "Custom sidebar colour"))
        .child(custom(s, p, t));
    let surface = col()
        .key("prefs")
        .role("dialog")
        .label("Preferences")
        .w(W)
        .h(H)
        .radius(RADIUS)
        .fill(t.pane_bg)
        .border(z(0.8), t.popup_ring)
        .shadow(18.0, 48.0, t.modal_shadow)
        .child(header)
        .child(el().w_full().h(1.0).fill(t.divider))
        .child(row().w_full().grow(1.0).min_h(0.0).child(nav).child(body))
        // Esc and a press outside close it.
        .modal(true, |s: &mut State| s.close_prefs());
    let layer = col()
        .key("prefs-scrim")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .center()
        .fill(t.scrim)
        .child(surface);
    Some(appear_now(layer))
}

fn heading(t: &Theme, label: &str) -> El {
    text(label)
        .font(TextStyle::new(FONT + 2.0, 700.0))
        .color(t.text_strong)
}

/// What the app currently shows as a theme: `Custom` with no colour is Aubergine.
fn current(s: &Settings) -> ThemeId {
    match (s.theme, s.custom_sidebar) {
        (ThemeId::Custom, None) => ThemeId::Aubergine,
        (id, _) => id,
    }
}

/// A frame strip and a sidebar field, for a palette's look in this appearance.
fn preview(t: &Theme, dark: bool, frame: u32, sidebar: u32, w: f32, h: f32) -> El {
    let sidebar = if dark {
        t.sidebar_bg
    } else {
        Color::srgba(sidebar)
    };
    row()
        .w(w)
        .h(h)
        .radius(PREVIEW_RADIUS)
        .clip_rounded(PREVIEW_RADIUS)
        .child(el().w(PREVIEW_FRAME_W).h_full().fill(Color::srgba(frame)))
        .child(el().grow(1.0).h_full().fill(sidebar))
}

fn ring(on: bool, t: &Theme) -> Color {
    if on { t.accent_blue } else { t.popup_ring }
}

/// One preset: a preview and its name.
fn tile(s: &State, t: &Theme, dark: bool, id: ThemeId) -> El {
    let p = palette(id, None);
    let on = current(&s.settings) == id;
    let frame = if dark { p.frame_dark } else { p.frame };
    let body = col()
        .key(format!("theme-{}", format!("{id:?}").to_lowercase()))
        .role("button")
        .label(id.name())
        .w(TILE_W)
        .gap(6.0)
        .child(
            col()
                .w_full()
                .radius(PREVIEW_RADIUS + RING)
                .border(RING, ring(on, t))
                .px(RING)
                .py(RING)
                .child(preview(
                    t,
                    dark,
                    frame,
                    p.sidebar_bg,
                    TILE_W - 4.0 * RING,
                    PREVIEW_H,
                )),
        )
        .child(
            text(id.name())
                .font(TextStyle::new(FONT, if on { 700.0 } else { 400.0 }))
                .color(t.text_strong),
        );
    clickable(
        body,
        Color::TRANSPARENT,
        Some(move |s: &mut State| s.pick_theme(id)),
    )
}

/// The hex field and the 12 swatches.
fn custom(s: &State, p: &Prefs, t: &Theme) -> El {
    let chosen = (s.settings.theme == ThemeId::Custom)
        .then_some(s.settings.custom_sidebar)
        .flatten();
    let edge = if p.error { t.danger } else { t.border_strong };
    let field = text_input(&p.hex, TextStyle::new(FONT + 1.0, 400.0))
        .key(HEX_KEY)
        .grow(1.0)
        .color(t.text_body)
        .placeholder("#4a154b", t.text_tertiary)
        .no_focus_ring()
        .label("Custom sidebar colour")
        .on_edit_opt(edit_access_opt(|s: &mut State| {
            s.prefs.as_mut().map(|p| &mut p.hex)
        }))
        .on_input_change(|s: &mut State, _: &mut Tx| s.prefs_hex_changed())
        .on_key_preview(|s: &mut State, ev: &KeyEvent, _: &mut Tx| {
            if ev.mods == Mods::NONE && ev.key == Key::Escape {
                s.close_prefs();
                return true;
            }
            false
        });
    let input = row()
        .key("prefs-hex-box")
        .w(FIELD_W)
        .h(FIELD_H)
        .px(10.0)
        .radius(6.0)
        .fill(t.pane_bg)
        .border(if p.error { 2.0 } else { 1.0 }, edge)
        .center_y()
        .child(field);
    let swatches = row()
        .gap(SWATCH_GAP)
        .children(CUSTOM_SWATCHES.iter().map(|&c| {
            let on = chosen == Some(c);
            clickable(
                col()
                    .key(format!("prefs-swatch-{}", c.to_hex()))
                    .role("button")
                    .label(c.to_hex())
                    .size(SWATCH + 2.0 * RING, SWATCH + 2.0 * RING)
                    .radius(6.0 + RING)
                    .border(RING, ring(on, t))
                    .px(RING)
                    .py(RING)
                    .child(
                        el().size(SWATCH - 2.0 * RING, SWATCH - 2.0 * RING)
                            .radius(6.0)
                            .fill(Color::srgba(u32::from_be_bytes([c.0, c.1, c.2, 255]))),
                    ),
                Color::TRANSPARENT,
                Some(move |s: &mut State| s.pick_custom(c)),
            )
        }));
    let mut c = col().w_full().gap(10.0).child(input);
    if p.error {
        c = c.child(
            text("Use six hex digits, like #4a154b.")
                .key("prefs-hex-error")
                .font(TextStyle::new(FONT - 1.0, 400.0))
                .color(t.danger),
        );
    }
    c.child(swatches)
}
