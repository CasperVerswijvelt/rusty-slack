# Issue batch 4

Branch `issues-4`, base main f6f6caf. This file is deleted before landing.

Autonomous work: no waiting on Casper. An unsettled small detail follows Slack, stays cheap to change, and is listed in the task's report (the close step logs it in `docs/review-later.md`).

Out of scope: #69 rebuilds, new shortcuts, message emoticons, settings panes, compact layout, status emoji outside the places in T3, the format strip, app icon.

Checked against main: none of the items exists yet. The avatar (`rail.rs self_tile`) is a plain element. Pins rows already carry `author_status`, only the drawing lacks it. The strokes are 1.8 in `icons.rs` against 1.45 in `rail_icons.rs`.

## T1 Split `crates/core/src/source.rs` (own early commit)

- [x] Move `api_base`, `Source`, `DemoWorkspace` to `source/select.rs` (re-exported, paths unchanged), and the slash command, app action, block and view methods (about lines 616 to 694) to a supertrait `AppSource` in `source/apps.rs`: `pub trait SlackSource: AppSource`. Default bodies stay, so a fake adds only `impl AppSource for X {}`. Generic callers bound on `SlackSource` need no change.
- Acceptance: no behaviour change, no test assertion changed, `source.rs` at most about 690 lines.

## T2 Profile menu on the rail avatar

Goal: press your avatar to change your status, presence and pause, or reach your profile, as in Slack.

- [x] Profile menu, in order: header (your display name, presence line, no url); "Set a status" or the current status plus "Clear status"; "Set yourself as away/active"; "Pause notifications" or the paused line plus "Resume notifications"; separator; "Profile" (opens your own profile as pressing your name does); "Preferences..."; separator; "Sign out of <workspace>".
- [x] Workspace menu keeps: header (name, url), "Sign in again" when the session ended, "Preferences...", "Sign out of <workspace>". Status, away and pause move to the profile menu. "Sign in again" shows in both while the session ended.
- One surface builder and shared items for both menus in `workspace_menu.rs` (split into a second file if it helps); one state value `Option<WhichMenu>` replaces `ws_menu: bool`, so only one can be open. The pause menu opens at the avatar.
- The avatar is a `clickable` with role button, label, tooltip with your name, `has_popup`, focus ring, hover as other rail tiles. A second press closes. Placement beside the avatar, bottom aligned, inside the window at the smallest size (488x360): it must stay fully reachable (scroll if needed).
- States: signed out or session ended, no `self_presence` yet, status set, paused, long names (truncate), profile not loaded (no user id: "Profile" disabled).
- Motion: `appear_now`, as the workspace menu. No new tokens.
- Keyboard: Tab reaches the avatar, Enter opens, Tab and Enter reach every item, Esc closes. Arrow keys only if the shared code gives them cheaply.
- README lines on the workspace menu are updated.
- Tests (app): `avatar_opens_profile_menu`; `profile_menu_works_by_keyboard`; `each_menu_has_its_items` (both lists, in order); `profile_menu_opens_own_profile`; existing status, away, pause, prefs tests move to the profile menu; `profile_menu_fits_smallest_window`.

## T3 Status emoji in search, pins and @ autocomplete

Goal: see that someone is away or on holiday wherever their name is offered.

- [x] Core: `SearchRow` gets `author_status: Option<StatusChip>`, search `PersonRow` rows and `AcPerson` rows get `status: Option<StatusChip>`, filled through the existing `NameLookup::status` / `status::chip`. An expired status never shows: find how the message rows refresh on expiry and make the search and autocomplete caches follow the same signal, without timers of their own.
- [x] App: draw with `profile::name_chip` after the author name in search message rows, search people rows, pins rows and the @ rows; same chip size and gap as the message author; long names truncate, the chip does not. In the @ list the chip sits after the name as in Slack and does not change what is inserted.
- Demo: give one pinned author, one searched author and one person offered by @ a status if none has one now (invented names only).
- Tests: core `search_row_carries_author_status`, `expired_status_is_dropped_from_search_rows`, `ac_person_carries_status`, `expired_status_is_dropped_from_ac`; app one test per surface that the chip is there with its hover text.

## T4 Icons to match the rail (#84)

Model: opus

Goal: sidebar, channel header and view icons read as one family with the rail icons.

- [x] Rule, measured, not judged: rendered stroke 1.33 pt as in the rail, accepted 1.2 to 1.45 pt at the drawn size, so the stroke in view units follows the drawn size (a size variant from one shape through the macro, not a copied path). Round caps and joins. Outer corners 1.5 to 2 view units. Shape fills the same 3.5 to 20.5 box as the rail glyphs (round and narrow shapes by eye). Ink extent in the sidebar follows `docs/reference/slack-ui.md` (divide by 0.8): first level about 13 pt wide, header icons about 15.5 pt. Text positions and row heights do not move.
- [x] Home, DMs, bell, bookmark/Later, files, more: one shape source shared with `rail_icons.rs`. Filled variants (star, bookmark) use the same outline.
- In scope: sidebar top rows, section headers, row marks, sidebar header; channel header, tabs and bookmarks bar; title bar; view and pane headers (threads, Later, scheduled, files, search, side controls); any menu, toolbar or settings use of the same shape follows. Not in scope: format strip icons (scripted check), media player icons, check marks, chevrons unless their weight looks off beside the new ones.
- Own drawings only. Nothing traced or copied from Slack. The header note in the icon file says so.
- Tests: none for looks. `scripts/check-header-snap` and `scripts/check-snap` stay green.
- Before and after snaps, light and dark, at the same window size. Replace the README pictures (`docs/images`) at their present pixel sizes and content if icons in them changed; write the command used beside the plan of that commit message.
- #84 asks for a mockup first: superseded by Casper's request for autonomous work. A fresh reviewer who did not draw them judges the snaps instead. His own look is logged in `docs/review-later.md`.

## T5 Prune `docs/review-later.md`

- [ ] Remove settled, outdated, duplicate and history-only entries; trim stale halves; put lines 769 to 793 under their own heading. Keep every open question, live check and unruled default. Keep the "Phase 5 defaults" heading (linked from `slack-behaviour.md`). Target clearly under 800 lines; no entry is removed only to hit a number.

## Order

T1 and T5 (docs only) first in this worktree, then T3 here. T2 and T4 in their own worktrees and branches `issues-4-menu`, `issues-4-icons`, merged into `issues-4`. T4 leaves `self_tile` in `rail.rs` and `workspace_menu.rs` alone; T2 leaves icon statics alone; T3 owns demo status data.

Then: one review (correctness, sonnet side areas folded in) plus an icon judge on snaps, one fix wave, land.

## Close

- [ ] Defaults logged in `docs/review-later.md`, README features match, #84 closed, this file deleted.

## Rulings and defaults

- "Preferences" and "Sign out" are in both menus: Slack has them in both, and nothing gets harder to reach.
- "Pause notifications" keeps its separate menu, now beside the avatar.

## Plan review rulings (win over the task text above)

Paths under `crates/`.

- T1: `pub trait AppSource: Send + Sync`, exported in `core/src/lib.rs`. Moves `me_message` through `app_commands`. Fakes that override moved methods (`core/tests/pins_support/mod.rs`) move them to their `impl AppSource`. Fix the doc link in `core/src/interact/uses.rs`. A second commit gives one pinned author in the demo data a lasting status (UDEMO7 already serves search and @), so T4's before snaps already have it.
- T2: core gets `self_id: Option<String>` and `self_name: String` in the view state (`core/src/model/view.rs`), with a test. "Profile" anchors the card on `rail-self`, tracked with `profile::track`. The key `rail-self` goes on the clickable wrapper, same size (`app/tests/small_window.rs`). Keep `workspace_menu::popover` as name and file (`record/stops.rs` and `motion_rules.rs` name them). One `close` helper; new keys are `profile-menu-*`. Scrolling through `bounds::surface` and `bounds::scrolling`. Convert the `ws_menu` users in `commands.rs`, `workspaces.rs`, `app_dialog/mod.rs`; the sidebar header (`tile_pressed`) keeps opening the workspace menu. Move the tests in `notify_menus.rs`, `scenes/notify.rs`, `scenes/profile.rs`, and the `status-menu-active` scene. Update README line 72, `docs/live-testing.md` line 936, the comment in `status_modal.rs`. Session ended: status, away and pause behave as today. Presence unknown: no line. `avatar_opens_profile_menu` also asserts that a second press closes. T2 adds no icons.
- T3: expiry follows `status_key(tz)` (`core/src/model/mod.rs`), which the timer in `sync/status.rs` already bumps. Add it to `RowsKey` (search, messages and people) and the autocomplete keys, and the emoji generation to both people keys. `@` rows: `AcData.statuses: Arc<HashMap<id, StatusChip>>` looked up in `person_entry` as presence is, not a field on `AcPerson` (server results are built once); `AcRow` carries `status`. `person_row` takes an `Option<StatusChip>`: search fills it, the pickers pass `None`. `NAME_STATUS_GAP` becomes `pub(super)` and is used everywhere.
- T4: one static per stroke bucket from one shape macro (`$body:expr`), unique names, only the buckets the in-scope sizes need. Glyphs under 12 pt and the 40 pt file tile keep theirs. First-level sidebar box about 16.5, sidebar header about 20, a deliberate change. Channel header and tabs keep the sizes in `docs/reference/channel-header.md`, stroke only. The rail's stacked sheets only where the icon means the Files view or tab; single files and attachments keep one document. The rail's two bubbles for DMs and the Messages tab.
- Order: T1 and T5, then T2, T3 and T4 in parallel, each in its own worktree, cut after T1.
