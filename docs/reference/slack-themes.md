# Slack themes

Source of the colour data in `crates/core/src/theme.rs` (ruling 13). Values are sRGB hex, `#rrggbb`, or `#rrggbbaa` for an overlay (alpha last). One `Palette` per theme; the app (`ui/theme.rs`, `Theme::themed`) puts it over the Aubergine tokens of `slack-ui.md`.

## What each value feeds

| Palette value | App token | Light | Dark |
|---|---|---|---|
| `frame` | `frame` (rail, title bar) | yes | no |
| `frame_dark` | `frame` | no | yes |
| `sidebar_bg` | `sidebar_bg`, split background | yes | no (keeps `#211325`) |
| `sidebar_text` | `sidebar_text` | yes | no |
| `sidebar_text_strong` | `sidebar_text_unread` | yes | no |
| `hover` | `hover_sidebar` | yes | no |
| `selected_bg` | `sidebar_selected_bg` (selected row fill) | yes | yes |
| `selected_text` | `sidebar_selected_text` (also rail glyphs and labels) | yes | no |
| `rail_selected_tile` | `rail_selected_tile` | yes | no |
| `rail_hover` | `hover_rail` | yes | no |

Dark mode (the system's, or the choice in Preferences) keeps Slack's dark sidebar: a theme changes only the frame and the selected row there.

## Aubergine (default): sourced

Equal to the app's tokens (`slack-ui.md`, "Default theme: Aubergine"; a test pins it): frame `#611f69` (dark `#431349`), sidebar `#efe9f0`, text `#5e345e`, strong `#39063a`, hover `#39063a21`, selected `#1164a3`, selected text `#ffffff`, rail tile `#ffffff40`, rail hover `#ffffff26`.

## Clementine, Banana, Jade, Lagoon, Barbra, Gray, Mood Indigo: derived, not measured

Slack's current palettes are not published. Only one colour per preset is chosen, the frame hue (a guess from the theme's name, darkened until white text on it has contrast 4.5):

| Preset | Frame |
|---|---|
| Clementine | `#a84014` |
| Banana | `#7a5a00` |
| Jade | `#0b6b4d` |
| Lagoon | `#0b6a7a` |
| Barbra | `#a31b5c` |
| Gray | `#4a4d52` |
| Mood Indigo | `#3b3a8f` |

The rest follows how Aubergine's own values relate (`slack-ui.md`):

- `sidebar_bg`: white 90% over the frame (Aubergine: `#efe9f0` from `#611f69`).
- `sidebar_text_strong`: the frame mixed 40% toward black (Aubergine: `#39063a`).
- `sidebar_text`: strong text, 20% toward the sidebar (Aubergine's measured `#5e345e` is within 2 per channel).
- `hover`: strong text at 13% alpha (Aubergine: `#39063a21`).
- `frame_dark`: the frame mixed 30% toward black (Aubergine: `#431349` from `#611f69`, within 2).
- `selected_bg`: Slack's long-standing "Active Item" blue `#1164a3`; `selected_text` white; rail overlays white at 25% and 15%.

## Custom: derived from one sidebar colour

The chosen colour is `sidebar_bg`. In HSL, lightness shifts:

- `sidebar_text_strong`: black (`#1d1c1d`) or white, whichever has more contrast with the sidebar; pure black or white when that is still under 4.5 (mid greys).
- `sidebar_text`: strong text 15% toward the sidebar, kept only when contrast is at least 4.5.
- `frame`: sidebar lightness -0.35 (light colour) or -0.10 (dark one), then darkened until white on it has contrast 4.5. `frame_dark`: the frame 30% toward black.
- `selected_bg`: lightness -0.25 (light colour) or +0.15 (dark one), darkened until white text has contrast 4.5.
- `hover`: strong text at 13%; rail overlays as above.

Contrast is the WCAG ratio, `(L1 + 0.05) / (L2 + 0.05)` on relative luminance. A test checks 4.5 for 140 colours, mid grey and yellow among them.
