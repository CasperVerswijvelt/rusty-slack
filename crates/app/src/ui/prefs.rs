//! The Cmd+, Preferences modal (ruling 14): a left nav with "Themes", "Notifications" and "General"
//! (each pane after Themes in its own file). Which colours a theme has is `slack_core::palette`; this draws the choices, applies a
//! pick at once and saves it.
//! Sizes are derived (`slack-ui.md`, "Preferences modal"). It shows at once and fades out over
//! `Motion::SHORT`, like every modal.

use super::edit_flow::Return;
use super::{State, clickable::clickable, icons, modal, switcher::fade_through, theme::*};
use rune::{
    Color, El, Key, KeyEvent, Mods, ScrollSpec, TextEdit, TextStyle, Tx, col, edit_access_opt, el,
    icon, row, spacer, text, text_input,
};
use slack_core::{CUSTOM_SWATCHES, PRESETS, Rgb, Settings, ThemeId, effective_theme, palette};

mod general;
mod notifications;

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

/// A section of the left nav.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Tab {
    Themes,
    Notifications,
    General,
}

impl Tab {
    const ALL: [Tab; 3] = [Tab::Themes, Tab::Notifications, Tab::General];

    fn label(self) -> &'static str {
        match self {
            Tab::Themes => "Themes",
            Tab::Notifications => "Notifications",
            Tab::General => "General",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Tab::Themes => "prefs-nav-themes",
            Tab::Notifications => "prefs-nav-notifications",
            Tab::General => "prefs-nav-general",
        }
    }
}

/// The open Preferences.
pub(super) struct Prefs {
    tab: Tab,
    /// The Channel keywords field, and the text last sent from it.
    keywords: TextEdit,
    keywords_sent: String,
    hex: TextEdit,
    /// The field holds text that is not a colour.
    error: bool,
    /// Scroll the Notifications pane to the schedule once it is on screen (one shot).
    show_schedule: bool,
    /// The field that had the focus when it opened: it gets the focus back.
    from: Return,
}

impl State {
    /// Opens Preferences (Cmd+,) at Themes.
    pub(super) fn open_prefs(&mut self) {
        self.open_prefs_at(Tab::Themes);
    }

    /// Opens Preferences on Notifications, scrolled to the schedule.
    pub(super) fn open_prefs_at_schedule(&mut self) {
        self.open_prefs_at(Tab::Notifications);
        if let Some(p) = &mut self.prefs {
            p.show_schedule = true;
        }
    }

    /// Opens Preferences on `tab`.
    pub(super) fn open_prefs_at(&mut self, tab: Tab) {
        // The details' bell menu opens it on top of the details.
        let Some(from) = self.begin_stacked_modal() else {
            return;
        };
        let hex = self
            .settings
            .custom_sidebar
            .map(Rgb::to_hex)
            .unwrap_or_default();
        let keywords = self.view_state().notify_pane.keywords_text.clone();
        self.prefs = Some(Prefs {
            tab,
            keywords_sent: keywords.clone(),
            keywords: TextEdit::new(keywords),
            hex: TextEdit::new(hex),
            error: false,
            show_schedule: false,
            from,
        });
    }

    pub(super) fn close_prefs(&mut self) {
        self.save_keywords();
        if let Some(p) = self.prefs.take() {
            self.restore_focus(p.from);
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
        self.save_custom(c);
    }

    fn save_custom(&mut self, c: Rgb) {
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
                self.save_custom(c);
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
                .help("Close preferences")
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
        .gap(2.0)
        .children(Tab::ALL.map(|tab| nav_item(tab, p.tab == tab, t)));
    let body = match p.tab {
        Tab::Themes => fade_through("prefs-themes", themes(s, p, t, dark)),
        Tab::Notifications => fade_through("prefs-notifications", notifications::pane(s, p, t)),
        Tab::General => fade_through("prefs-general", general::pane(s, p, t)),
    };
    // The slot is as tall as the modal, so a long section scrolls inside it.
    let body = body.grow(1.0).h_full().min_w(0.0).min_h(0.0);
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
        .child(row().w_full().grow(1.0).min_h(0.0).child(nav).child(body));
    Some(modal::layer("prefs-scrim", None, true, t, surface, |s| {
        s.close_prefs()
    }))
}

/// One row of the left nav; the open section is filled.
fn nav_item(tab: Tab, on: bool, t: &Theme) -> El {
    let label = text(tab.label())
        .font(TextStyle::new(FONT + 1.0, if on { 700.0 } else { 400.0 }))
        .color(if on { Color::WHITE } else { t.text_strong });
    clickable(
        row()
            .key(tab.key())
            .role("tab")
            .label(tab.label())
            .checked(on)
            .w_full()
            .h(FIELD_H)
            .px(10.0)
            .radius(6.0)
            .fill(if on {
                t.accent_blue
            } else {
                Color::TRANSPARENT
            })
            .center_y()
            .child(label),
        if on { t.accent_blue } else { t.hover_pane },
        Some(move |s: &mut State| {
            if let Some(p) = &mut s.prefs {
                p.tab = tab;
            }
        }),
    )
}

/// The Themes section: the presets and the custom sidebar colour.
fn themes(s: &State, p: &Prefs, t: &Theme, dark: bool) -> El {
    col()
        .w_full()
        .h_full()
        .px(PAD)
        .py(PAD)
        .gap(12.0)
        .scroll(ScrollSpec::default())
        .child(heading(t, "Themes"))
        // The tiles wrap to the width the section has: four across at the full size.
        .child(
            row()
                .w_full()
                .gap(TILE_GAP)
                .flex_wrap()
                .children(PRESETS.iter().map(|&id| tile(s, t, dark, id))),
        )
        .child(el().h(8.0))
        .child(heading(t, "Custom sidebar colour"))
        .child(custom(s, p, t))
}

fn heading(t: &Theme, label: &str) -> El {
    text(label)
        .font(TextStyle::new(FONT + 2.0, 700.0))
        .color(t.text_strong)
}

/// A frame strip and a sidebar field: a palette's own colours.
fn preview(frame: u32, sidebar: u32, w: f32, h: f32) -> El {
    row()
        .w(w)
        .h(h)
        .radius(PREVIEW_RADIUS)
        .clip_rounded(PREVIEW_RADIUS)
        .child(el().w(PREVIEW_FRAME_W).h_full().fill(Color::srgba(frame)))
        .child(el().grow(1.0).h_full().fill(Color::srgba(sidebar)))
}

fn ring(on: bool, t: &Theme) -> Color {
    if on { t.accent_blue } else { t.popup_ring }
}

/// One preset: a preview and its name.
fn tile(s: &State, t: &Theme, dark: bool, id: ThemeId) -> El {
    let p = palette(id, None);
    let on = effective_theme(s.settings.theme, s.settings.custom_sidebar) == id;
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
                .child(preview(frame, p.sidebar_bg, TILE_W - 4.0 * RING, PREVIEW_H)),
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
        .focus_visible_within_ring(z(0.8), 0.0, t.accent_blue)
        .child(field);
    let swatches = row()
        .w_full()
        .gap(SWATCH_GAP)
        .flex_wrap()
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
                            .border(1.0, t.border_strong)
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
