# Themes

Never reaches main: deleted in the landing commit. Base `origin/main` b030683, branch `themes`.

User goal: make the client's colours my own, share them, and keep one look per workspace.

## Scope

In: custom theme of four colours with live preview, copy and import of theme strings (4, 8 and 10 colours), theme per workspace, darker sidebar for a custom theme, theme swatches with an apply button in messages, docs.
Out: fonts, account sync, other panes, window gradient (rail, title bar and sidebar are separate fills, so it touches every one of them), colour vision themes (no published values), darker sidebar for presets.

## Facts

Slack help article 205166337, read 2026-12-24. Stated: Share copies the theme, Import theme takes "legacy theme colors", a theme sent in a message shows "Apply Slack theme", a different theme per workspace is suggested, a light sidebar can be made darker with "Darker sidebars". Not stated: colour names, count and order, string format, the eight old fields, all-workspaces choice. The order of both forms fits published strings by what the colours look like, no source names the fields: Dracula `#282A36,#44475A,#50FA7B,#FF5555` (github.com/dracula/slack INSTALL.md: dark, grey, green, red) and Catppuccin Mocha `#1E1E2E,#F8F8FA,#CBA6F7,#1E1E2E,#11111B,#CDD6F4,#CBA6F7,#EBA0AC,#1E1E2E,#CDD6F4` (github.com/catppuccin/slack). Mark that as inferred in `docs/reference/slack-themes.md`.

## Model (slack-core)

```rust
// theme/custom.rs
pub struct CustomTheme { pub navigation: Rgb, pub selected: Option<Rgb>, pub presence: Option<Rgb>, pub badge: Option<Rgb>, pub sidebar_filled: bool }
impl CustomTheme {
    pub fn from_sidebar_color(c: Rgb) -> Self;      // old single colour: all None, sidebar_filled true
    pub fn from_preset(id: ThemeId) -> Self;        // the preset's frame, all None, sidebar_filled false
    pub fn colors(&self) -> [Rgb; 4];               // None resolved to the light value drawn today
    pub fn from_shared(s: &SharedTheme, current: Option<&CustomTheme>) -> Self;
}
pub fn palette(id: ThemeId, custom: Option<&CustomTheme>) -> Palette;
// theme/share.rs
pub struct SharedTheme { pub colors: [Rgb; 4], pub old_form: bool }
pub fn theme_string(colors: [Rgb; 4]) -> String;   // "#611F69,#1164A3,#007A5A,#E01E5A"
pub fn parse_theme(&str) -> Result<SharedTheme, ThemeStringError>;   // Display = the message the user reads
pub fn theme_in_text(&str) -> Option<SharedTheme>;
// settings.rs
pub struct ThemeChoice { pub theme: ThemeId, pub custom: Option<CustomTheme>, pub previous: Option<CustomTheme> }
impl ThemeChoice { pub fn apply_shared(&mut self, s: &SharedTheme); }
impl Settings {
    pub fn theme_for(&self, team: &str) -> &ThemeChoice;
    pub fn set_theme_for(&mut self, team: &str, choice: ThemeChoice);
    pub fn set_theme_per_workspace(&mut self, on: bool, active_team: &str);
}
```

Rules:

- `None` means "as drawn today": selected from the derivation, presence `presence_active` (differs light and dark), badge `danger` with white text (count pills are red today; `badge_bg` only feeds letter avatars, the Activity thread icon and loading shapes, and stays as it is for every theme).
- `sidebar_filled: false`: the navigation colour is the frame, the sidebar a light tint (`from_frame`). `true`: the navigation colour is the sidebar itself (`from_sidebar`, `apart_from` included). In dark the sidebar stays near black with the hue, as now.
- Exactly the old look: the palette of a theme read from an old file equals the old `palette(Custom, Some(c))` field by field.
- Aubergine is a hand-set table, so the first edit from it moves a few shades slightly. Accepted.
- A navigation colour too light for white text is darkened for the frame (`dark_enough_for_white`). The pane says so under the field while that is the case.
- A picked selected, presence or badge colour is drawn exactly, in light and dark, also when it hardly shows on its background (his choice, visible live). The text on selected and badge is near black or white, whichever has more contrast, pure black or white when that is under 4.5.
- New palette values: `selected_text` for a selected sidebar row in light and dark; `selected_tile` (the letter tile on a selected row: today's white overlay, but a black overlay when the selected colour is picked and its text is white, so the letter stays at 4.5); `count_bg`, `count_text`, `presence` as options.
- Today's `selected_text` splits by background. Frame (`rail.rs`), red banners (`messages.rs` 59, 83) and blue fills (`messages.rs:189`, `unread_bar.rs:63`, `pending_files.rs:569`, `signin.rs:115`, `day_jump.rs:249` calendar and picker): stay white through their own token. Selected sidebar rows (`sidebar.rs` 89, 203, 477, 498, `views/side.rs:83`): the row token, dimmed parts and away rings included. Count pills (`sidebar.rs` 265 and 270, `rail.rs:416`, `views/mod.rs` 365 and 370): `count_bg`, `count_text`.
- Presence: `avatar::dot` is told its place. Rail and sidebar (`rail.rs:297`, `sidebar.rs:522`, `views/dms.rs:75`) take the picked colour, the pane and popups keep the green.

String:

- Order: navigation, selected, presence, badge. Copy writes `colors()` as `#RRGGBB`, upper case, comma separated, no spaces.
- `parse_theme` takes values separated by commas and/or white space, any case, `#` optional, outer white space ignored. 4 values are the four; `sidebar_filled` stays as it is when a custom theme is in use, else false. 8 or 10 values, the old order (column background, menu background hover, active item, active item text, hover item, text, active presence, mention badge, then top bar background and text): 1, 3, 7 and 8 are used, `sidebar_filled` true, since the old themes coloured the sidebar itself.
- Errors: empty, bad colour (checked before the count: "\"#12345\" is not a colour. Use six digits, like #611F69."; the quoted piece is cut to 20 characters on a character boundary), wrong count ("A theme has 4 colours (or 8 in the old form), this has 5."). Never a partial result. UI copy says "colour".
- `theme_in_text`: exactly 4, 8 or 10 values, each with `#`, separated by a comma and optional spaces, with no further hex colour, letter or digit touching either end. The first one wins. 5 colours in a row is no theme.
- `apply_shared` (import and message): sets theme Custom; a custom theme that it replaces and differs from it goes to `previous`. Edits by hand do not touch `previous`, except one that starts from a preset and so replaces a saved, different custom theme.

Settings file (`settings.json`):

- `theme` stays. New `custom_theme` object. `custom_sidebar` is still written, as the navigation colour, so an older build shows something.
- Load: a valid `custom_theme` wins, else `custom_sidebar` through `from_sidebar_color`, else none. `previous_theme` is optional.
- An older build drops the new keys on its first save (`save` writes only known fields). Accepted: it leaves the shared theme name and `custom_sidebar`.
- `theme_per_workspace: bool`, default false. `workspace_themes: { "<team id>": { "theme", "custom_theme", "previous_theme" } }`, each entry read on its own: a broken entry (not an object, unknown theme) is dropped alone, a broken custom theme inside one falls back to none, and neither affects the others or the shared theme. Team id is `view.team_id`; signed out uses the shared theme; entries survive a sign-out.
- `theme_for`: the shared choice when `theme_per_workspace` is off or the team has no entry. `set_theme_for` writes the shared choice when off, the team's entry when on.
- Turning it on: an existing entry comes back as it was, a team without one keeps following the shared theme until its first change. Turning it off: the active team's choice becomes the shared one (the shared custom theme is kept when the team has none, a replaced one goes to `previous`); the entries are kept.

## Tasks (in order, one worktree, one commit each)

### 1. Core: custom theme and strings
Files: `crates/core/src/theme.rs` (690 lines, split into `theme/` first), new `theme/custom.rs`, `theme/share.rs`, `lib.rs`. Additive: the app keeps compiling.
Tests: `old_sidebar_color_draws_the_same` (all 12 swatches, white, black, mid grey: every Palette field equal to values from the old derivation, kept as `from_sidebar`); `any_custom_theme_reads` (a colour grid over all four, both sidebar modes, light and dark: text roles at 4.5); `picked_colors_are_drawn_exactly`; `theme_string_round_trips`; `parses_old_eight_and_ten`; `parse_rejects_with_reason` (table: empty, 3, 5, 9 values, short hex, non-ASCII, very long input); `finds_theme_in_text` (table with positive and negative cases).
Acceptance: above, fast gate.

### 2. Core: settings and migration. Model: opus
Files: `crates/core/src/settings.rs`, plus the callers in `crates/app` that read or write the theme (`ui/window.rs`, `ui/prefs/appearance.rs`, `ui/commands.rs`), with no new UI.
Tests: `old_settings_file_keeps_its_theme` (a literal old file with a custom sidebar, one with a preset, one with `custom_sidebar: null` and theme custom: same palette, and the same after save and load, and the file is not changed by loading); `broken_workspace_theme_is_dropped_alone`; `broken_custom_theme_falls_back_to_sidebar_color`; `workspace_theme_is_separate`; `switching_mode_loses_no_theme` (on, off in A, on in B: entries of A and B survive, shared custom kept); `applying_keeps_the_replaced_theme`; `new_file_still_has_custom_sidebar`.
Acceptance: above; the app draws the active team's theme and follows a workspace switch (app test `workspace_switch_changes_theme`, unless `tests/appearance.rs` already has the shape to extend).

### 3. App: tokens
Files: `ui/theme.rs` and the users listed under Rules, `avatar.rs`. No new UI.
Tests: extend `crates/app/tests/contrast.rs` or `ui/theme.rs` tests: `picked_colors_reach_sidebar_and_counts` (the pane's presence and blue and red fills unchanged), `default_tokens_unchanged` (every preset draws as on main).
Acceptance: demo snaps of the main window before and after are pixel equal in light and dark for a preset.

### 4. App: Appearance pane
Files: `ui/prefs/appearance.rs` (353 lines, custom part into new `ui/prefs/custom_theme.rs`), `ui/prefs.rs`, `ui/window.rs`.
Pane, below the preset tiles:
- Switch "Use one theme for all workspaces" above the presets (on by default). Shown only with more than one workspace, or when it is off.
- "Custom theme": rows "Navigation", "Selected item", "Presence", "Badge", each a colour well (button, opens the picker) and a hex field. The rows show the colours in use, a preset's too. A change makes the theme Custom, starting from the colours shown. Picking a preset tile is the reset; the saved custom theme keeps its tile until the next edit. A "Previous" tile shows when there is a `previous`; clicking swaps it with the custom theme.
- Picker: Rune's `ColorPicker` in a popover drawn after `prefs::modal`, like `controls::picker_view` (`window.rs:354`), kit from `day_jump::kit`, swatches `CUSTOM_SWATCHES`, no eyedropper, no `hex_field` (the row has one). Keeps `Hsv` while open (hue survives grey). While dragging the colour lives in separate preview state that `window::view` reads first, never in `settings`, since any `change_settings` saves. `on_commit` (each drag end, key step or swatch) saves. Escape first cancels a drag, then closes the picker only, never Preferences. A click outside closes it. Closing keeps what was committed. It closes with Preferences.
- Hex field: as today, a valid colour applies and saves, a bad one shows the error line and changes nothing. A field follows a change made elsewhere (picker, import, tile).
- Switch "Use the navigation colour for the sidebar", for a custom theme only, with a note that it shows in light mode.
- "Copy theme" (toast "Theme copied") and an import field "Paste a theme" with Apply (disabled while empty, Enter applies). An error shows under the field and clears on the next edit; success clears the field.
- Live preview: the window itself, plus the mini preview in the Custom tile.
States: default, hover, focus, picker open, error, narrow window (rows wrap, pane scrolls). Motion: popover uses the existing one; the theme change is instant, as today.
Tests (new `crates/app/tests/custom_theme.rs`; adapt `tests/prefs.rs:101`): `custom_color_edit_saves`, `picker_drag_saves_only_at_the_end`, `escape_closes_only_the_picker`, `bad_theme_string_changes_nothing`, `import_applies_and_saves`.
Acceptance: above; keyboard reaches every control; fast gate.

### 5. App: theme in a message, snaps, docs
- `MessageRow` gets `theme: Option<SharedTheme>` from `theme_in_text` over text spans only (never code), message text or the text of its blocks. Row under the message: four swatches and "Apply theme". Click runs `apply_shared` on the active team's choice and saves, toast "Theme applied". Nothing applies without the click. In the channel and thread pane, where `row_in` gets a list; not in Threads, Unreads, lists or search.
- The demo gets one message with a theme string (invented text). Demo snaps or tests that count messages are adapted.
- Tests: core `row_carries_a_theme` (yes, no, block message); app `theme_applies_only_on_click`.
- Docs: `docs/reference/slack-themes.md` (four colours, string, old order, sources, guesses), `docs/decisions.md` (one line each: string format and old import; themes saved here only, shared by default; what each colour feeds), README feature and Coming lists.
- Snaps in the scratchpad: pane with a custom theme in light and dark, picker open, paste error, main window with an applied theme, message swatches.

## Defaults taken

1. One theme for all workspaces stays the default; per workspace is a switch.
2. The navigation colour is the frame with a light tinted sidebar; a switch puts it on the sidebar itself (our form of "Darker sidebars"). Old single colour themes keep their coloured sidebar.
3. String order navigation, selected item, presence, badge (inferred from published strings).
4. A string does not carry the sidebar switch: a four colour import leaves it as it is, an old eight colour one turns it on.
5. Import and Apply keep one replaced custom theme as "Previous"; edits by hand have no undo.
6. Presence colour only on dots in the sidebar and rail, badge colour only on count pills.
7. A picked colour is drawn as picked even when it hardly shows; only text is corrected.
8. Window gradient, colour vision themes and a darker sidebar for presets left out.
9. Going back to an older build loses the new settings on its first save, except the navigation colour.

Decide yourself: spacing, exact wording not given here, helper names, token names.

## Status

- [x] Task 1
- [x] Task 2
- [x] Task 3
- [x] Task 4
- [x] Task 5
- [ ] Review
- [ ] Landed
