//! Under a message that holds a theme: its four colours and the button that applies it.

use super::{Pane, State, modal, theme::*};
use rune::{Color, El, Tx, el, row};
use slack_core::{Command, SharedTheme};

const SWATCH: f32 = 20.0;

/// Only the button applies the theme, to the workspace on screen.
pub(super) fn offer(ts: &str, theme: SharedTheme, pane: Pane, t: &Theme) -> El {
    let prefix = pane.prefix();
    let swatches = row()
        .key(format!("{prefix}theme-offer-swatches-{ts}"))
        .gap(z(4.0))
        .role("img")
        .label("Theme colours")
        .children(theme.colors.map(|c| {
            el().size(z(SWATCH), z(SWATCH))
                .radius(z(4.0))
                .border(z(0.8), t.border_strong)
                .fill(Color::srgba(u32::from_be_bytes([c.0, c.1, c.2, 255])))
        }));
    let apply = modal::button(
        &format!("{prefix}theme-offer-apply-{ts}"),
        "Apply theme",
        modal::Kind::Outline,
        modal::SMALL,
        t,
        move |s: &mut State, _: &mut Tx| {
            s.change_theme(|choice| choice.apply_shared(&theme));
            s.command(Command::ShowToast {
                text: "Theme applied".to_string(),
            });
        },
    );
    row()
        .w_full()
        .flex_wrap()
        .gap(z(12.0))
        .py(z(4.0))
        .center_y()
        .child(swatches)
        .child(apply)
}
