# Accessibility audit of rusty-slack, origin/main 249f3aca

**Verdict:** the base is good: names, landmarks, dialog focus and menus work. Two gaps block people. A screen reader user cannot move through messages, and suggestion lists and the emoji picker are silent. The default focus ring is under 3:1 on every surface in both modes.

**How I checked**
- **[V]** means seen in the running app (demo data, headless, accessibility tree plus Rune's own audit), or read or computed from source.
- **[I]** means inferred.
- The app was an existing debug binary from the issues-7 worktree. It holds all of 249f3aca plus a few later commits. Nothing was built or edited.
- **Not driven, source only or not covered:** profile card and editor, GIF picker, forward, schedule, app dialogs, PDF view, video and audio players, recording strip, sign-in, real toasts.
- Contrast uses sRGB blending, Rune's default, which the app does not override.
- **Sizes:** S is up to 40 changed lines, M is 40 to 150, L is more.
- App paths are under `/Users/casper/Developer/rusty-slack/crates/app/src/ui/`, core paths under `/Users/casper/Developer/rusty-slack/crates/core/src/`.

## Findings

### Messages
1. **Blocks. Message focus is invisible to assistive tech.** [V]
   - Shift+Up or Up blurs everything and keeps the focus only in app state (`commands.rs:541`), so the tree has no focused node. A screen reader says nothing while E, R, T and Delete act on a message the person cannot identify.
   - Tab then jumps to "Recent" at the top of the window, not to that message's toolbar or links.
   - Fix (M): put Rune's `a11y_focused` on the focused row, add its commands with `a11y_action`, and make Tab enter the row.
2. **Hard. A draft closes the message list to the keyboard.** [V] Shift+Up only works in an empty box (core `shortcuts/table.rs:492`). Otherwise the way in is one Tab per author, link and reaction. Fix (S): enter the list from F6 or add a chord that works with a draft.
3. **Hard. Focused message is nearly invisible.** [V] It gets only the hover fill (`message_row.rs:175-184`): 1.12:1 light, 1.17:1 dark. Fix (S): draw a ring or a 3 pt edge bar.
4. **Hard. Each message reads twice, in fragments.** [V] The article name is a full sentence (`message_row.rs:225`), but the avatar and name are two buttons with the same name, followed by time and text again. Fix (M): hide the avatar button and time from the tree, keep links and reactions.
5. **Hard. Missing from the message sentence** (core `a11y.rs:73`): [V]
   - sending state, shown only by 50% opacity (`message_row.rs:271`)
   - pinned, file names, and which reactions. Text is cut at 300 characters.
   - Fix (S).
6. **Polish.** [V] The list has no name or list role. Days and the "New" line are not headings (`day_chip.rs`, `message_parts.rs:228`). The hover toolbar has no `toolbar` role. Fix (S).

### Composer, suggestions, emoji
7. **Blocks. Suggestions are silent.** [V] For @, #, : and /, a list appears but focus stays on the text field, with no link to the chosen option and no selected state (`autocomplete.rs:355,451`). Enter inserts something unheard. Fix (S to M): `a11y_selected` and `a11y_focused` on the active option, and announce the count.
8. **Blocks. Emoji picker.** [V] Arrow keys give no sign of the current emoji (`emoji_picker.rs:406`) and category buttons expose no selected state (`:566`). Names are raw ("sweat_smile"). Fix (S to M): same as 7.
9. **Hard. Same pattern in search and the channel browser.** [V] Search marks the selected row but focus stays in the field (`search_menu.rs:352,611`). Down in the channel browser exposes no change (`channel_browser.rs:332`). [I] Probably the same in forward, new message, add people and VIP. Fix (S each, one shared helper).
10. **Hard. Formatting buttons do not say they are on.** [V] Active is only a fill (`format_strip.rs:174-190`). "Hide formatting" has no expanded state. Fix (S).
11. **Hard. Uploads are silent.** [V, source] The tile's name is only the file name. The progress bar has no role, and "Failed" is not announced (`pending_files.rs:395-460`). Fix (S).
12. **Polish.** [V] A message's "Not sent" line has no alert role (`message_parts.rs:197`). [I] A failed send may be unspoken.

### Rail, sidebar, header
13. **Hard. Rail items appear twice.** [V] The tile and its caption are separate buttons and Tab stops (`rail.rs:583,606`); the caption is 13 pt high.
    - The open view cannot take focus and exposes no selected state.
    - The Activity count is missing from its name.
    - "You" does not mention presence or paused notifications (`rail.rs:373-376`).
    - Fix (S).
14. **Hard. Too many Tab stops.** [V] Every sidebar row is one, about 25, with no arrow keys. Rune has `focus_group` for this; the app uses it once (`controls/choices.rs:46`). Fix (M).
15. **Polish.** [V] Section headers are good expandable buttons, but the sidebar is not a list. "Conversation details" does not contain the visible "#general" (`channel_header.rs:275`). Fix (S).

### Side views
16. **Hard. Row names leave out the content.** [V] (`views/side.rs:227`, `views/later.rs:251`, `pins.rs:194`)
    - DMs: "ada", with no unread count or preview in the name.
    - Activity: six rows, four of them "#firehose".
    - Later: no due date or author. Pins: author only.
    - The text sits in child nodes. [I] VoiceOver often skips children of a button.
    - Fix (M): build the sentence in core, as the sidebar does.
17. **Hard. Buttons without a name.** [V]
    - every Unreads message row (`views/unreads.rs:83`)
    - the action bar on each Files row (`file_actions.rs:238`) and Later row (`views/later.rs:269`), which only catch stray clicks
    - the viewer's backdrop and panel (`viewer/mod.rs:225-330,375`)
    - Fix (S): name the rows, make the click catchers groups.

### Viewer and media
18. **Hard. A zoomed picture cannot be panned by keyboard.** [V, source] Panning is drag only (`viewer/mod.rs:248`). The zoom slider has role slider but no focus or value (`viewer/controls.rs:173`); its plus and minus buttons do work. Fix (S to M).
19. **Hard. The large picture has no name** [V] (`viewer/mod.rs:235`). In the list it is "Open wide-291.png". Fix (S): use alt text, then file name.
20. **Polish.** [V, source] The clip seek slider has a name, value, range and keys. Only a real reader can judge how it sounds.

### Dialogs and Preferences
21. **Hard. Selected state missing** [V] on theme tiles (`prefs/appearance.rs:105`) and conversation details tabs (`details/mod.rs:426`). Fix (S).
22. **Polish.** [V, source] Confirmation text is not tied to the dialog as its description (`modal.rs`), and dialog titles are not headings. The small title button at `modal.rs:434` cannot take focus. Fix (S).

### Toasts
23. **Hard. Undo disappears after 10 s, other toasts after 5 s** (core `toast.rs:10,12`), and Undo is not offered over a dialog (`toast.rs:59`). [V, source] A slow reader or switch user misses it. Fix (S): hold the timer while the toast has focus or hover, or while a screen reader is active, and add a key for the last Undo.

### Contrast and focus ring

| Item | Light | Dark | Need |
|---|---|---|---|
| Body / secondary / placeholder on pane | 17.0 / 9.7 / 6.5 | 11.2 / 8.7 / 6.1 | 4.5, pass |
| Link on pane | 6.2 | 5.9 | pass |
| Link on another person's mention tint | 5.0 | **3.9** | 4.5 |
| Link on your own mention (yellow) | 5.9 | **3.7** | 4.5 |
| Mention while the message flashes | **4.2** | **2.9** | 4.5 |
| Danger text on pane / raised / saved row | 4.7 / **4.4** / **4.4** | **3.5** / **3.2** / **2.8** | 4.5 |
| "New" marker text | 4.7 | **4.2** | 4.5 |
| Inline code / on a hovered row | **4.3** / **3.9** | 5.9 / 4.9 | 4.5 |
| Muted sidebar row (50%) | **2.4** | **3.0** | 4.5 |
| Message being sent (50%) | **3.3** | **3.8** | 4.5 |
| Composer border | **2.0** | **2.0** | 3 |
| Star | **1.9** | 9.5 | 3 |
| Selected row against sidebar | 5.2 | **2.9** | 3 |
| Focus ring on pane / sidebar | **2.2** / **2.0** | **2.6** / **2.6** | 3 |
| Focus ring on selected row / rail | **1.1** / **1.3** | **1.6** / **2.3** | 3 |

24. **Hard. Default focus ring.** [V, computed] It is macOS's own ring colour at 50% (`window.rs:160`); on the other presets' light rails it is 1.04 to 1.37.
    - With Increase Contrast it becomes the link colour: 1.0 on the selected row and 1.8 on the light Aubergine rail, so it vanishes for the people who asked for it.
    - Fix (S to M): always set an app ring, with white on the rail and selected rows.
25. **Hard. Tokens to change** (`theme.rs:86-250`): dark danger, new marker and mention text, light code, muted opacity (`geometry.rs:552`). `raise_contrast` (`:255`) skips danger, new marker and link. Fix (S).
26. **Presets.** [V, computed]
    - Light: sidebar text 5.8 to 7.5, white on frame 6.2 to 11.0, selected row 5.2 to 5.4, presence dot 4.5 to 4.6. All pass. Muted rows are 2.1 to 2.4.
    - Dark: presets keep Aubergine's luminance, so its figures apply.
    - Custom themes: selected text and count text are kept at 4.5 or more. The presence colour is used unchecked (core `theme/custom.rs`), so the dot can vanish. Fix (S).
27. **Polish. Colour alone.** [V] Links differ from body text by 2.7:1 light and 1.9:1 dark, under the usual 3:1, and underlining is off by default. Turn it on when the system asks to differentiate without colour. Unread also uses weight, and own reactions also use a ring.

### Zoom, targets, system settings
28. **Hard at 200%.** [V] In a 1200x800 window nothing measured fell outside, but the message list was only 106 of 400 view points high. The 200% minimum window is 1464x1080 (core `min_window.rs:12`), larger than many laptop screens. Fix (M): collapse the formatting strip and tabs when the window is low.
29. **Hard on Windows.** [V, source] The system text size (`system_text_scale`) is never read. Fix (S): multiply it into zoom.
30. **Targets under 24 pt.** [V] Formatting buttons 21, rail captions 13, author names 21, replies link 16, "Also send" checkbox 16 (`composer.rs:437`), edit pencils 18 (`details/about.rs:156`), pin avatars 20. Text fields measure 18, but their boxes are larger. Fix (S).
31. **System settings.** [V, source]
    - Followed: Reduce Motion, Increase Contrast.
    - Own setting: "Automatically play animations". [V, source] It is not tied to the system's Reduce Motion.
    - Exposed by Rune but unused: reduced transparency (little effect here), differentiate without colour, bold text.

### Drag and drop
Every drag except panning (18) has a keyboard way: "Move to" and section up and down menus, bookmark and workspace move items, rail tab buttons in Preferences, and F6 grips for pane widths. [V] Shift+F10 opens a sidebar row's menu. [V, source] A conversation can move between sections; there is no manual order inside one for mouse or keyboard.

## Already good [V]
- F6 cycles search, rail, sidebar, main, composer and thread, and returns to the last focus in main.
- Dialogs I opened have a role and a name and take focus. Focus returned to the opener or composer on each Esc I checked.
- Sidebar rows read well ("general, draft", unread, mentions, muted, presence).
- Preferences uses real radio, switch and tab roles, and move buttons are named ("Move DMs up").
- New messages are announced politely, in batches, with a setting. A shortcut list exists.

## Tests and rules
**Now:** F6 order, focusable nodes have names (main window and thread only), one dialog trap, sidebar names, dialog titles, live toasts, menu focus return (`/Users/casper/Developer/rusty-slack/crates/app/tests/system/a11y.rs`), and preset sidebar contrast (core `theme/tests.rs`).

**Cheap additions:**
- **Rune's `a11y_audit()` over every scene.** The app does not use it. It found most of 13, 16 and 17 by itself. Needs a short allow list.
- **One contrast table test** over every preset in light and dark, covering the table above.
- **Focus test:** after Shift+Up, and after Down in each suggestion list, exactly one node is focused and named.

## Limits
- **Needs a real reader or person:** what VoiceOver, Narrator and Orca say for 1, 4, 7 and 16; whether announcements are too chatty; whether `a11y_focused` follows quickly enough while arrowing; the ring as drawn, since I computed its colour; comfort at 200%.
- **Rune:** no public builder for an active descendant, so `a11y_focused` is the route. I found no builder for heading level or position in a set. macOS text size is not exposed.

## Proposed tasks, most valuable first
Each is meant to fit under 45 minutes.

| # | Task | Findings | Files |
|---|---|---|---|
| 1 | Message focus reaches the tree, visible mark, actions, focus test | 1, 3 | `commands.rs`, `message_row.rs` |
| 2 | Active option in suggestions and emoji picker | 7, 8 | `autocomplete.rs`, `emoji_picker.rs` |
| 3 | Focus ring per surface | 24 | `window.rs`, `sidebar.rs`, `rail.rs` |
| 4 | Contrast tokens and preset test | 25, 26 | `theme.rs`, `geometry.rs`, core `theme/` |
| 5 | Row sentences for DMs, Activity, Later, Pins, Unreads | 16, part of 17 | `views/`, `pins.rs`, core view data |
| 6 | Rail: one button per item, state, counts (after 3) | 13 | `rail.rs` |
| 7 | Message sentence and duplicate children (after 1) | 4, 5, 6 | core `a11y.rs`, `message_row.rs`, `day_chip.rs` |
| 8 | Active option in search, browser, forward and others | 9 | `search_menu.rs`, `channel_browser.rs`, `forward.rs`, `new_message.rs` |
| 9 | Viewer: names, pan keys, slider | 18, 19, part of 17 | `viewer/` |
| 10 | Uploads, failed sends, toggle states, targets | 10, 11, 12, 30 | `pending_files.rs`, `format_strip.rs`, `message_parts.rs`, `composer.rs` |
| 11 | Selected states and dialog descriptions | 21, 22 | `prefs/appearance.rs`, `details/`, `modal.rs` |
| 12 | Audit rule test over all scenes (after 5, 6, 9) | keeps the bar | `tests/rules/`, `file_actions.rs` |
| 13 | Arrow keys in the sidebar, entry to messages with a draft (after 1, 3) | 2, 14 | `sidebar.rs`, `keys.rs`, core `shortcuts/` |
| 14 | Toast timing and Undo key | 23 | core `toast.rs`, `toast.rs` |
| 15 | System text size, differentiate without colour, low windows (after 3) | 27, 28, 29 | `window.rs`, `inline.rs` |

Then one VoiceOver pass by a person after tasks 1, 2, 5 and 7.
