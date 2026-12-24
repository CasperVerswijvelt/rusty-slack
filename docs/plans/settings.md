# Settings page and themes

Goal: a person can find and change how the app looks and behaves in one place, as in official Slack.
Casper asked for this on 2026-12-23 and wants no waiting on decisions: take the default here, note it, go on.

## What exists (origin/main ba81f51)

- Preferences is an in-window modal, 720x460, opened with Cmd+, (`ui/prefs.rs`): Themes, Notifications, General (tray icon only).
- `Settings` in `core/settings.rs:38`, saved to settings.json, global, applied live: zoom, theme, custom sidebar colour, active team, tray icon.
- 8 presets plus one custom colour. Light and dark only follow the system (`ui/window.rs:110`).
- In light a preset changes the frame, sidebar and rail. In dark only the frame and the selected row. `title_search_bg` and `tab_underline` stay aubergine.
- Fixed today: 24-hour clock (`core/view.rs:406`), display names (`core/model/mod.rs:517`), Enter sends (`ui/composer.rs:177`), pictures always shown. Sidebar and thread widths are not saved.

## Scope

In: tasks 1 to 6. Out: language, launch at login, spell check, custom notification sounds, a compact message layout (each is its own item in the roadmap order).

## Defaults taken (cheap to change)

1. The page stays the existing in-window dialog, larger (up to 860x620, never larger than the window less a margin). No separate window.
2. New settings are saved on this computer only, in settings.json. None of the new ones is written to Slack (channel sorting and Notifications already are, for the active workspace only: the page says so): the names of Slack's own preferences are not verified, and a wrong write would change his official client. Reading them goes on the #69 checklist.
3. Every new setting defaults to what the app does today. Two exceptions: Cmd+Enter now sends in lists, quotes and code too, and in dark a preset other than Aubergine tints the sidebar.
4. Sections, in order: Appearance, Notifications, Messages, Sidebar, General. Cmd+, opens the section last used in this run, Appearance the first time.

## Tasks

### 1. Settings data
Files: `core/settings.rs`. New fields: `appearance` (System, Light, Dark), `clock` (TwentyFour, Twelve), `names` (Display, Full), `enter` (Sends, NewLine), `show_media` (bool), `sidebar_width` and `thread_width` (optional).
Each field reads on its own: a missing or unknown value falls back to its default and never resets the others.
Tests: an old file loads with today's behaviour; an unknown value keeps the other fields; round trip.

### 2. The page
Files: `ui/prefs.rs`, `ui/prefs/*`. The five sections, and one shared radio choice row in place of the inline one in `prefs/notifications.rs:121`.
Zoom gets a control in Appearance (the same steps as Cmd + and Cmd -). Also opened from: the app menu ("Settings…", Cmd+,), the tray menu and the workspace menu.
Every control works or is absent: no disabled placeholders.
Tests: each way in opens the page; a change is saved and applied live.
Look: headless snaps of every section, light and dark, at normal and smallest window size; compared with the current page's spacing and type sizes.

### 3. Light, dark or follow the system
Files: `ui/window.rs`, `ui/theme.rs`, `ui/prefs/`. The choice wins over the system; System keeps following it live. Increase Contrast keeps working in each. `--theme` still wins for snaps.
Tests: the resolved appearance for each choice and system state; switching repaints without a restart.

### 4. Themes that reach everything they should
Files: `core/theme.rs`, `ui/theme.rs`. The tab underline follows the preset (the search field takes the popup fill on the search bar branch). In dark, a preset also tints the sidebar and rail, dark enough to stay a dark theme.
Message pane, links and buttons keep their colours, as in Slack.
Each preset shows a small preview of the sidebar with its colours.
Tests: the existing contrast rules hold for every preset in both appearances; Aubergine stays equal to today's tokens in light and dark.

### 5. Messages
12 or 24-hour clock everywhere a time is written (one formatter in core). Full or display names everywhere a person is named, except mentions being typed. Enter sends, or Enter adds a line and Cmd+Enter sends (Cmd+Enter sends in both). Pictures and previews shown or folded by default; `/collapse` and `/expand` still win for a conversation.
Tests: midnight and noon in both clocks; a person without a display name or without a full name; Enter in a list, in code and with an open suggestion list, in both modes; folding default against the commands.

### 6. Sidebar
Channel sorting moves here as well as in its menu. Sidebar and thread widths are remembered between starts, limited to what fits the window.
Tests: a saved width too wide for the window is limited, and the saved value is kept for a larger window.

## Rulings after the plan review (these win over the text above)

General
- Casper said not to wait for decisions, so no mockup round: headless snaps go on a private page for him to judge afterwards. Log this and "controls that do nothing yet are left out" (departs from 2026-12-18) in docs/decisions.md.
- A section shows only once it has a working control: Messages and Sidebar arrive with part B. Each section has its own file.
- Files near 800 lines: core/view.rs, ui/intake.rs, core/sync/sections.rs, core/search_state.rs, ui/state.rs, ui/composer.rs. New logic goes in new files.

Task 1
- Part A adds only `appearance`. Every other field lands in part B with the control that uses it.
- The per-field fallback exists (`settings.rs:67`): extend it. An unreadable file is copied to `settings.json.bad` before the next save. A failed save shows a toast (`commands.rs:124` is silent).

Task 2
- The dialog's title stays "Preferences". Only the Mac app menu item says "Settings…".
- Zoom calls `sync_min_size`, like the keys (`keys.rs:205`).
- Tray: a `TrayCommand` that is in `shows_window()`, hidden when signed out.
- App menu: none exists; use Rune's `menu_item`, macOS only. It reopens a closed window. Check that Cmd+, fires once.

Task 3
- Also call `AppHandle::set_color_scheme` at launch and on change, so menus, file panels and window buttons follow.
- No override for `--theme`: snaps never load settings, so System keeps it working. The change is instant, as presets are.

Task 4
- Dark sidebar: `#211325` moved toward the preset's hue at the same lightness. Text 4.5:1, underline 3:1 on the pane. A custom colour uses the same rule, never the raw light colour. The preview tiles use the dark value in dark.
- Update docs/reference/slack-themes.md, slack-ui.md and the `themed` comment, which say the dark sidebar stays alone.

Task 5
- Clock: `hour_text` (`core/notify_prefs/schedule.rs:111`) also makes the `dnd_*` hours saved to Slack. Split off a fixed 24-hour function for the saved value first, with a test, before any label changes. One formatter in a new file, with the padding each place has today. Places: view.rs:406, search_state.rs:51, status.rs:149,235,241, due.rs:45, views/build.rs:479, notify_prefs/mod.rs:271, schedule.rs.
- Clock and names reach every Core, hidden workspaces too, by a command, and are passed at each Core start (ui/state.rs:635,655,683, ui/workspaces.rs:174, ui/commands.rs:589) so the old format never flashes. A display generation joins `RowKey` (built in model/view.rs:27 and views/build.rs:333), search's `RowsKey` and the people, channel and pill caches.
- Names: also `channels.rs:220`. Full name missing: display name, then handle. Applies to rows, sidebar, group DMs, search, viewer, typing line, notifications and reaction tooltips. Matching while typing a mention keeps using all names.
- Enter: both message boxes, New message, message edit and scheduled edit; not the forward note, forms or search. With suggestions open, plain Enter accepts in both modes and Cmd+Enter sends what is typed. One shared key handler after the suggestion check, not Rune's per-object flag, so open drafts follow a live change. The Send tooltip follows.
- Pictures: covers everything `is_folded` covers, clips too; link card text stays. Store an explicit fold or expand per conversation: today's set plus XOR (`ui/state.rs:443`) cannot express `/expand` when the default is folded. Changing the default clears single toggles where no command was given.

Task 6
- Save at the end of a user's drag only; a double-click reset saves "none". One thread width for all workspaces. Load with `with_width`.

## Order and landing

| Piece | Main files | When |
|---|---|---|
| 1 | core/settings.rs | first |
| 2a page, sections, radio row, zoom | ui/prefs* | after 1 |
| 2b app menu, tray, workspace menu | main.rs, both tray.rs, workspace_menu.rs | after 2a |
| 3 | window.rs, theme.rs, one picker | after 2a, beside 2b except main.rs |
| 4 | both theme.rs, tiles | after 3 and the search bar branch |
| 5a clock and the display route | core | first in part B |
| 5b names | core | after 5a |
| 5c Enter | composer.rs, message_parts.rs, format_strip.rs | beside 5a |
| 5d pictures | ui/state.rs, intake.rs | beside 5a and 5c |
| 6 | state.rs, window.rs, commands.rs | after 5d |

Part A = 1 to 4, part B = 5 and 6. Each part: fast gate, review, full gate once, land. The plan file is deleted with part B (kept on the branch until then, never on main).
README's features list and docs/decisions.md follow per part.

Landed: part A (tasks 1 to 4) is on main at 61a1671. Part B is open.

## Part B, checked against main cb29d9c (these win over everything above)

Git: branch feat/settings starts at origin/main. This file is untracked and git-excluded; its last committed copy is on local branch `settings-plan`. Never commit it to feat/settings. Pieces run one after another in this worktree, one commit each: 5a, 5b, 5c, 5d, 6. Then one review, fix wave, land.

Page
- New section "Messages" (`ui/prefs/messages.rs`) after Notifications, with groups in this order: Names, Time, Enter key, Pictures. New section "Sidebar" (`ui/prefs/sidebar.rs`) after Messages. Reuse `prefs/rows.rs` radio_row and switch_row.
- Wording follows Slack: Names "Full names" / "Display names"; switch "Show times with a 24-hour clock"; "When writing a message, press Enter to..." with "Send the message" / "Start a new line (use Cmd+Enter to send)" (the platform's key glyph as elsewhere; Ctrl on Windows and Linux); switch "Show pictures and previews" with a line that /collapse and /expand still set one conversation.

Display route
- One `Display { clock, names }` value in core (new file), sent by one command to every running Core (all workspaces, hidden too) and given at every Core start: `ui/state.rs` demo_workspaces, launch_all, start; `ui/workspaces.rs` launch_team; the test-support start in `ui/commands.rs`. A change bumps a generation that joins RowKey, RowsKey (search), BuildKey (`views/state.rs`), PeopleKey and AcKey, pill and channel names.

5a clock
- One formatter in core with two 24-hour forms, padded (09:30: rows, search, lists) and unpadded (9:30: pickers), and one 12-hour form for both: "9:30 AM", midnight "12:00 AM", noon "12:00 PM".
- Wire values split off first: `hour_text` (saved to Slack), `wire_time`, `read_time`, `hour_of` stay 24-hour always.
- Places: view.rs clock_label, search_state.rs stamp (search, activity, files), views/build.rs dm_time_label, schedule.rs clock and all its callers (send and remind options, quarter_hours, when_label, app step/time/date-time text, half_hours, time_label, dnd.rs), due.rs, status.rs (3), notify_prefs/mod.rs, and app text that reads them. Typed times accept both forms already; BAD_CLOCK names both already.
- Labels that are also used as values or parsed back must be split into label and value.

5b names
- The mode lives in `Names` so `Names::user` and `person_name` callers follow. Order for Full: real name, display name, handle. Display: as today.
- Suggestions while typing a mention, and all matching, stay as today. The inserted pill shows the chosen name form, as the sent message will.
- A second line that repeats the main name shows the other name instead, or nothing when they are equal. Profile card and app rows stay.
- Sidebar DM order follows the name shown.

5c Enter
- `El::return_inserts_newline(bool)` (Rune, a view override) may be used: it is read per frame, so an open draft follows a live change. Extra handling: Cmd+Enter sends in lists, quotes and code in both modes; with suggestions open Cmd+Enter sends what is typed and plain Enter accepts. In NewLine mode Enter in a list continues the list as today.
- Applies to channel and thread boxes, New message, message edit and scheduled edit. Not forward note, search, forms.
- Send tooltip key follows the mode.

5d pictures
- Per conversation: no command, explicit collapse, explicit expand; plus single toggles. Folded = explicit state or the default, XOR single toggle. A change of the default clears single toggles where no command was given. A default change is instant or eased per docs/motion.md as /collapse is.
- `fold_seq` is one app-wide counter while each workspace numbers its own commands: key it per workspace.

6 widths
- Rune has a width callback for drag, reset and key steps but no drag end: save once when `is_resizing` goes from true to false, and at once for a change while not resizing. Width equal to the default saves none.
- Load with `with_width`; the drawn width is limited so the message pane keeps its minimum in the current window, and the saved value stays for a larger window.
- Sort rows in the Sidebar section use `Command::SetSort`, active workspace only, with a note that it is saved to Slack, as Notifications has.

Files near 800 lines, new logic in new files: search_menu.rs 789, sync/sections.rs 781, clip_player.rs 761, ui/state.rs 758, search_state.rs 749, intake.rs 743, sync/serve.rs 735, messages.rs 731, sync/command.rs 721, rows/content.rs 698, view.rs 695, composer.rs 693.

Progress: [x] 5a  [x] 5b  [x] 5c  [x] 5d  [x] 6  [x] review (A)  [x] landed

Landed: part B is on main at ae7b1fd (2026-12-24). CI run 51477710626 was still running when the landing ended.

## Defaults taken while building

- Task 1: the failed save toast reads "Couldn't save your settings."
- Task 1: a later unreadable file replaces an older `settings.json.bad`.
- Task 1: a settings.json that exists but cannot be read at all also fails the save.
- Task 2: the dialog keeps 8 px from the window edges, as every modal does.
- Task 2: Appearance is Colour mode, Zoom, Themes, custom colour; Reset is disabled at 100%.
- Task 2: the Notifications note reads "These settings are saved to Slack, for the active workspace only. Other settings are saved on this computer."
- Task 2: signed out, the app menu's "Settings…" is disabled. The tray and workspace entries are absent.
- Task 2: the app menu item lets the window see Cmd+, first, so under another modal it does what the key does.
- Task 3: the picker's heading reads "Colour mode", above Themes.
- Task 3: the default focus ring (the system accent's light or dark shade, barely apart) and the sign-in web view still follow the system under a forced choice.
- Task 3: selected message text gets the app's own tint. Rune's is white at 20% whatever the system, invisible in light. Text fields tint with their text colour, so they already follow the choice.
- Task 4: a source colour with channel spread of 5% or less tints nothing (neutral grey); the hue comes in fully at 15%.
- Task 4: badges and letter avatars (`badge_bg`, `badge_text`) follow the preset everywhere, message pane included: they were Aubergine's own purple.
- Task 4: a saved custom colour has a "Custom" tile beside the hex field, which picks it again. Without one the place stays empty, so a pick moves nothing.
- Task 4: a tile's preview is the frame strip, two text bars and a selected bar.
- Task 4: the light tab underline is the preset's frame colour.
- Review: with a dialog open the toast sits at the bottom of the window, over the dialog, without its Undo or View: the dialog takes every press. The action is back in the pane if the dialog closes in time.
- Review: a failed zoom save on the sign-in screen without a workspace stays silent (the toast comes from a workspace's core, there is none).
- Review: a light badge keeps 3:1 against the sidebar and 2:1 against the white pane.
- 5a: the type is HourClock (core already has a Clock). The demo app's answer text stays 24-hour.
- 5a: the group heading is "Time". A time field already being typed in keeps its text until it next redraws from the value.
- 5b: the type is NameForm. The second line is form-independent: the real name, or the display name when the shown name is the real one.
- 5b: mention suggestions list, sort and match as before; only the inserted pill takes the picked name.
- 5b: the search field, the jump matcher and from:/in: hints find a DM by display name, real name and handle; a match on the shown name ranks first.
- 5b: Direct messages stay sorted by recent activity; names order only the sections sorted by name.
- 5c: the choices sit under the heading "When writing a message, press Enter to...", and name the chord as ⌘↵ (Ctrl+Enter off macOS).
- 5c: Cmd+Enter closes the suggestion list. Cmd+Shift+Enter does not send.
- 5c: New message with no text and no files sends nothing on Enter, as its disabled Send button says (it sent an empty message command before).
- 5c: the Send tooltip writes "Enter" off macOS.
- 5c: the scheduled edit is tested on a hand-published view, as scheduling is off (#70).
- 5d: the switch's note reads "/collapse and /expand still set one conversation."
- 5d: the change eases only conversations on screen that had no command. A playing video it folds pauses, as with /collapse.
- 5d: seen in a headless test only: `Runtime::click` on a Preferences row sends a scrolled list to its end; real pointer events keep it.
- 6: widths are saved in view points (the zoom is in them); the limit takes the measured card width.
- 6: the sidebar keeps the split's own message minimum (MAIN_MIN_W), the thread CHANNEL_MIN_W; the sidebar is limited first. With nothing saved, behaviour is as before.
- 6: a drag that ends at the width it started at writes nothing.
- 6: the thread no longer covers the messages in the middle of a drag (the grip went with it and the drag never ended); it is fitted at the release and the dragged width is kept.
- 6: the Sidebar section's heading is "Sort"; its note reads "Sorting is saved to Slack, for the active workspace only."
- Merge: pictures in an app dialog follow the fold setting and the open conversation's /collapse, as every `is_folded` picture does; left as main has it.
- Review: a person no name means is written as `@<user id>` in the field and recent searches, where it stays an id (no friendlier form of the query is shown anywhere).
- Review fix: a search names a person by the shown name when that resolves back to them, else display name, else handle. A handle match now beats another person's display or real name, so the handle always resolves (handles are unique). The query parser takes no typed id form.
- Review fix: mention pills in a box already open keep their old name after a names change. Rune has no relabel: amend_text drops a changed pill (the sent id), replace_with_pill adds an undo step and drops redo, rebuilding the field drops undo. New boxes use the new form. To and add-people chips follow at once.
- Landing: `Model::names` keeps sync/sections.rs under 800 lines after the merge.
- Review fix: Cmd+Enter during input method composition needs nothing: Rune hands every Return to the input method before the app sees it (checked headless, all boxes, both modes).
