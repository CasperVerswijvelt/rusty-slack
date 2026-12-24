//! Tooltips: Rune draws `El::help` text; this sets Slack's look (a dark rounded label, keycaps
//! for a shortcut) and the timing from the motion tokens. A tooltip shows at once after
//! `Motion::TOOLTIP_DELAY` and fades out over `Motion::SHORT` (`docs/motion.md`).

use super::{motion::Motion, theme::*};
use rune::{Chord, El, HelpKey, HelpLook, KeyPlatform, Shadow, TextStyle};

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

/// `e` with a tooltip: `label`, and the shortcut as keycaps. Shortcuts are written with macOS
/// symbols (`"⌘N"` is two caps, `"⇧⌘K"` three: one per character); see [`keycaps`].
pub(super) fn tip(e: El, label: impl Into<String>, keys: &str) -> El {
    let e = e.help(label);
    if keys.is_empty() {
        e
    } else {
        e.help_keys(keycaps(keys).into_iter().map(HelpKey::text))
    }
}

/// The keycaps of a shortcut written with macOS symbols, as this platform names them: the
/// symbols on macOS, `Ctrl`, `Alt` and `Shift` (in that order) elsewhere.
pub(super) fn keycaps(spec: &str) -> Vec<String> {
    keycaps_on(spec, KeyPlatform::current())
}

/// `keycaps` joined as the platform writes a label: `⌘B` on macOS, `Ctrl+B` elsewhere.
pub(super) fn chord_label(spec: &str) -> String {
    let caps = keycaps(spec);
    caps.join(if KeyPlatform::current() == KeyPlatform::Mac {
        ""
    } else {
        "+"
    })
}

fn keycaps_on(spec: &str, platform: KeyPlatform) -> Vec<String> {
    let symbols = || spec.chars().map(String::from).collect();
    if platform == KeyPlatform::Mac {
        return symbols();
    }
    let (mut chord, mut key) = (String::new(), String::new());
    for c in spec.chars() {
        match c {
            '⌘' => chord.push_str("mod+"),
            '⇧' => chord.push_str("shift+"),
            '⌥' => chord.push_str("alt+"),
            '↵' => key.push_str("enter"),
            c => key.push(c),
        }
    }
    chord.push_str(&key);
    chord
        .parse::<Chord>()
        .map_or_else(|_| symbols(), |c| c.keycaps_on(platform))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn symbols_become_words_off_macos() {
        let on = |s, p| keycaps_on(s, p);
        assert_eq!(on("⌘N", KeyPlatform::Linux), ["Ctrl", "N"]);
        assert_eq!(on("⇧⌘I", KeyPlatform::Linux), ["Ctrl", "Shift", "I"]);
        assert_eq!(
            on("⌘⌥⇧C", KeyPlatform::Windows),
            ["Ctrl", "Alt", "Shift", "C"]
        );
        assert_eq!(on("⌘⇧7", KeyPlatform::Linux), ["Ctrl", "Shift", "7"]);
        assert_eq!(on("⇧⌘I", KeyPlatform::Mac), ["⇧", "⌘", "I"]);
        assert_eq!(on("⌘↵", KeyPlatform::Linux), ["Ctrl", "Enter"]);
    }
}
