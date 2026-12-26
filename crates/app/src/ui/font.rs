//! The interface font: the family lists Rune takes, at start (`main.rs`) and on a pick in
//! Preferences. Each list ends on the app's own fonts, for a system without the named ones and
//! for the glyphs they lack. Code stays in the system's monospace font.

use slack_core::UiFont;

/// The sans and the monospace family list of `font`.
pub fn font_families(font: UiFont) -> (&'static str, &'static str) {
    // Rune resolves no `system-ui` on native targets: the families are named.
    let sans = match font {
        UiFont::App => "Lato, Inter",
        UiFont::System if cfg!(target_os = "macos") => "System Font, .SF NS, Lato, Inter",
        UiFont::System if cfg!(windows) => "Segoe UI, Lato, Inter",
        UiFont::System => "Cantarell, Ubuntu, Noto Sans, DejaVu Sans, Lato, Inter",
    };
    (sans, "ui-monospace")
}
