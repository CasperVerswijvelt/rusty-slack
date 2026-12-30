# Slack themes

Source of the colour data in `crates/core/src/theme/` (ruling 13). Values are sRGB hex, `#rrggbb`, or `#rrggbbaa` for an overlay (alpha last). One `Palette` per theme; the app (`ui/theme.rs`, `Theme::themed`) puts it over the Aubergine tokens of `slack-ui.md`.

## What each value feeds

| Palette value | App token | Light | Dark |
|---|---|---|---|
| `frame` | `frame` (rail, title bar) | yes | no |
| `frame_dark` | `frame` | no | yes |
| `sidebar_bg` | `sidebar_bg`, split background | yes | no |
| `sidebar_bg_dark` | the same | no | yes |
| `sidebar_text` | `sidebar_text` | yes | no |
| `sidebar_text_dark` | `sidebar_text` | no | yes |
| `sidebar_text_strong` | `sidebar_text_unread` | yes | no |
| `hover` | `hover_sidebar` | yes | no |
| `hover_dark` | `hover_sidebar` | no | yes |
| `selected_bg` | `sidebar_selected_bg` (selected row fill) | yes | no |
| `selected_bg_dark` | the same | no | yes |
| `selected_text` | `sidebar_selected_text` (text on a selected sidebar row) | yes | yes |
| `selected_tile` | `selected_tile` (letter tile on a selected row) | yes | yes |
| `rail_selected_tile` | `rail_selected_tile`, `rail_letter_tile` (see below) | yes | yes |
| `rail_hover` | `hover_rail`, `hover_rail_letter` (see below) | yes | yes |
| `underline`, `underline_dark` | `tab_underline` | first | second |
| `badge_bg`, `badge_bg_dark` | `badge_bg` (letter avatars, the Activity thread icon, loading shapes) | first | second |
| `badge_text`, `badge_text_dark` | `badge_text` | first | second |
| `count_bg`, `count_text` | `count_bg`, `count_text` (count pills in the sidebar, rail and side views) | yes | yes |
| `presence`, `presence_dark` | `nav_presence` (active dot in the sidebar) | first | second |
| `rail_presence`, `rail_presence_dark` | `rail_presence` (active dot on the rail) | first | second |

`count_bg`, `count_text` and `presence` are unset unless picked: the app then draws its red pill with white text and its green dot. Where that green is under 3:1 on a preset's rail or sidebar, the preset sets a lighter or darker one for that ground. The counts are not `badge_bg`.

Dark mode (the system's, or the choice in Preferences) also takes the theme's hue on the frame, the sidebar and the rail. Unread text is the same for every theme. The rail overlays start the same for every theme. Selected text is white, but on a picked selected colour it follows the colour, as in light. The pane, links and buttons never change.

## Text and marks on the sidebar, rail and top bar

Every text has 4.5 and every ring, mark, dot and icon 3 on the ground it is really drawn on, hovered, selected and muted rows included (`theme/grounds.rs`). The surfaces stay as derived or picked. What moves, in this order:

- The sidebar hover, our own overlay, is weakened until the sidebar text and rings read on it. Where no strength does, it turns the other way (white or black).
- `sidebar_text` then takes the closest lightness that reads, plain and hovered, else near black or white, else pure.
- The selected letter tile under white text is weakened, or darkens, until its letter reads.
- The rail's tile and hover are weakened to 3 under icons and 4.5 under a letter; the active workspace's ring goes from white at 60% up.
- A muted row is the faintest from 50% that reads; a side list's preview is faded from 85% only as far as it reads.
- The presence dot also has 3 on the hovered row.

## Turned to a theme's hue

Aubergine keeps the app's own tokens. For the other themes, `sidebar_bg_dark`, `sidebar_text_dark`, `hover_dark`, `underline_dark` and the badge values are Aubergine's value in the theme's hue (the frame's for a preset, the chosen colour's for a custom one): the HSL saturation stays, and lightness is set so the relative luminance equals Aubergine's, so nothing gets brighter and contrast holds. A source whose channels spread by 5% or less (Gray, white, black, greys) gives a neutral grey, and the hue comes in fully at 15%. The light `underline` is the frame. A custom colour whose light `badge_bg` would be under 3:1 on its sidebar takes the closest lightness of the same hue that gives 3:1 there and 2:1 on the white pane, with black or white `badge_text` if the derived one no longer reads. Tests check 4.5 for the text roles and 3 for the underline on the pane.

## Aubergine (default): sourced

Equal to the app's tokens (`slack-ui.md`, "Default theme: Aubergine"; a test pins it): frame `#611f69` (dark `#431349`), sidebar `#efe9f0`, text `#5e345e`, strong `#39063a`, hover `#39063a21`, selected `#1164a3` (dark `#1268a9`), selected text `#ffffff`, rail tile `#ffffff40`, rail hover `#ffffff26`.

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
- `selected_bg`: Slack's long-standing "Active Item" blue `#1164a3` (dark `#1268a9`, so it reaches 3:1 on the dark sidebar); `selected_text` white; rail overlays white at 25% and 15%.

## Custom: four colours and a switch

| Colour | Feeds | Unpicked |
|---|---|---|
| Navigation | the frame with a light tinted sidebar; with the switch on, the sidebar itself | the preset's frame colour |
| Selected item | `selected_bg`; its text and letter tile follow | derived from navigation |
| Presence | `presence` | the app's green |
| Badge | `count_bg`; its text follows | the app's red |

A picked selected, presence or badge colour is drawn exactly, in light and dark, also when it hardly shows on its background. A presence dot under 3:1 on the sidebar or the rail is the exception: it is drawn lighter or darker in its hue, and the saved colour stays. Otherwise only text is corrected for contrast: on a selected row and on a count pill it is near black or white, whichever reads better, and pure black or white when that is under 4.5. A selected tile under white text is darkened (black, 25% at most) so its letter still reads.

The switch ("Use the navigation colour for the sidebar") is our form of Slack's darker sidebars. In dark the sidebar stays near black with the hue either way.

- Off: the frame is the navigation colour, darkened until white text on it has contrast 4.5, and the rest follows as for a preset.
- On: the navigation colour is `sidebar_bg`. In HSL, lightness shifts:
  - `sidebar_text_strong`: black (`#1d1c1d`) or white, whichever has more contrast with the sidebar; pure black or white when that is still under 4.5 (mid greys).
  - `sidebar_text`: strong text 15% toward the sidebar, kept only when contrast is at least 4.5.
  - `frame`: sidebar lightness -0.35 (light colour) or -0.10 (dark one), then darkened until white on it has contrast 4.5. `frame_dark`: the frame 30% toward black.
  - `selected_bg` (unpicked): lightness -0.25 (light colour) or +0.15 (dark one), darkened until white text has contrast 4.5. In dark it takes the closest lightness that has 3:1 on the dark sidebar and 4.5 under white text.
  - `hover`: strong text at 13% (fitted as above); rail overlays as above.

A theme saved before the four colours (one sidebar colour) is the switch on with nothing picked, and draws as it did, but for a hover or letter tile its text did not read on.

## Theme strings

Copy writes navigation, selected item, presence, badge as `#RRGGBB`, upper case, comma separated, no spaces: `#611F69,#1164A3,#007A5A,#E01E5A`. Import takes commas or white space, any case, `#` optional. A message offers a theme when it holds 4, 8 or 10 values, each with `#`, separated by commas, not glued to a letter, digit or further colour; code is not read, and nothing is applied without a click.

The old form has eight values (column background, menu background hover, active item, active item text, hover item, text, active presence, mention badge), or ten with the top bar background and text. Values 1, 3, 7 and 8 are used and the sidebar switch is turned on, since those themes coloured the sidebar itself. Four values say nothing about the switch, so it stays as it is.

### Sources and what is inferred

- Slack help article 205166337, read 2026-12-24, states: Share copies the theme, Import theme takes "legacy theme colors", a theme sent in a message shows "Apply Slack theme", a different theme per workspace is suggested, and a light sidebar can be made darker with "Darker sidebars".
- It does not state the colour names, their count and order, the string format, the eight old fields or an all-workspaces choice.
- Inferred: the order of both forms. It fits published strings by what their colours look like, but no source names the fields: Dracula `#282A36,#44475A,#50FA7B,#FF5555` (github.com/dracula/slack, INSTALL.md) and Catppuccin Mocha `#1E1E2E,#F8F8FA,#CBA6F7,#1E1E2E,#11111B,#CDD6F4,#CBA6F7,#EBA0AC,#1E1E2E,#CDD6F4` (github.com/catppuccin/slack).
- Guesses: the preset hues above, and what each of the four colours feeds beyond its name.

Contrast is the WCAG ratio, `(L1 + 0.05) / (L2 + 0.05)` on relative luminance. A test checks 4.5 for 140 colours, mid grey and yellow among them.
