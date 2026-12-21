//! Tooltips: Rune draws `El::help` text; this sets Slack's look (a dark rounded label, keycaps
//! for a shortcut) and the timing from the motion tokens. A tooltip shows at once after
//! `Motion::TOOLTIP_DELAY` and fades out over `Motion::SHORT` (`docs/motion.md`).

use super::{motion::Motion, theme::*};
use rune::{El, HelpKey, HelpLook, Shadow, TextStyle};

/// The look of every tooltip in the window. Set it on every run of the view.
pub(super) fn look(dark: bool, t: &Theme) -> HelpLook {
    HelpLook::system(dark)
        .fill(t.tooltip_bg)
        .ink(t.tooltip_text)
        .ring(CHROME_BORDER, t.tooltip_ring)
        .radius(TOOLTIP_RADIUS)
        .padding(TOOLTIP_PAD_X, TOOLTIP_PAD_Y)
        .font(TextStyle::new(TOOLTIP_FONT, 700.0).lh(TOOLTIP_FONT * 1.33))
        .keycaps(
            t.tooltip_key_bg,
            t.tooltip_text,
            TextStyle::new(TOOLTIP_FONT - 1.0, 700.0),
            false,
        )
        .keycap_icon(HelpKey::modifier_icon)
        .gap(TOOLTIP_GAP)
        .delay(Motion::TOOLTIP_DELAY.as_secs_f64())
        .skip_delay(Motion::TOOLTIP_SKIP.as_secs_f64())
        .fade(
            Motion::TOOLTIP_ENTER.as_secs_f64(),
            Motion::SHORT.as_secs_f64(),
            Motion::TOOLTIP_SCALE,
        )
        .shadows([Shadow {
            x: 0.0,
            y: 2.0,
            blur: 8.0,
            spread: 0.0,
            color: t.modal_shadow,
            inset: false,
        }])
}

/// `e` with a tooltip: `label`, and the shortcut as keycaps (`"⌘N"` is two caps, `"⇧⌘K"` three:
/// one per character).
pub(super) fn tip(e: El, label: impl Into<String>, keys: &str) -> El {
    let e = e.help(label);
    if keys.is_empty() {
        e
    } else {
        e.help_keys(keys.chars().map(|c| HelpKey::text(c.to_string())))
    }
}
