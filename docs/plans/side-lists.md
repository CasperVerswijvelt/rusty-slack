# Side lists (delete before landing)

User goal: find a direct message by name, see only what is unread, choose what Activity shows, and get back to things completed or archived in Later.

## Scope

In: DMs "Find a DM" field and "Unreads" switch; Activity "Unreads" switch and a kinds menu; Later tabs In progress, Archived, Completed with the verified moves; a shared row hold; empty states; docs; `docs/decisions.md` #131 -> #106 (the video clip line).
Out: Drafts & sent, Files, notification settings, any probe or `slack-live` use, new activity kinds (DMs, invitations, apps, reminders), archiving.

## Facts (add to docs/reference/slack-web-api.md and slack-behaviour.md with source and certainty)

- LIVE: `saved_items[]` has `date_completed`, `is_archived`, `state`; `saved.update` `mark=completed` and `uncompleted`; `saved.delete`; activity `is_unread`.
- PUBLIC (korotovsky/slack-mcp-server README, pkg/provider/edge/saved.go): `saved.list` `filter` is `saved` (in progress), `completed` or `archived`; response counts `uncompleted_count`, `completed_count`, `archived_count`; `saved.clearCompleted` exists.
- PUBLIC (help 55757634348435): from October 2026 To-dos replaces Later; the old tabs were In progress, Archived, Completed; archived items moved to Saved.
- PUBLIC (help 19693583638803): Activity filters in the All view include Unreads, Mentions, Threads, Reactions; a toggle shows only unreads in a view. PUBLIC (help 212281468): the DMs list has a search bar and a filter.
- GUESS, never sent: any `saved.update` mark for archive or unarchive; `activity.feed` `unread_only`.
- Not documented: what Slack does with a row read while Unreads is on. We follow our sidebar's rule.

A read with a public filter value is allowed; a write is only what is LIVE.

## Defaults taken (cheap to change)

1. Choices are saved per workspace in the store's `prefs` table, as the sidebar filters (`crates/core/src/sync/sidebar_filter.rs`): `dms_unreads`, `activity_unreads`, `activity_kinds`. The DM query and the Later tab are not saved; the query clears when the list closes, Later opens on In progress.
2. "Unreads" in DMs uses `draws_unread` (a muted DM shows only with a mention). The open conversation always shows. The query and the switch combine.
3. Name matching: words of the query, each matching any of the person's display, full or handle name, case-insensitive, by substring; a group DM matches when every word matches some member. One core function, with the member list's private `matches` (core/details/members.rs) moved onto it. Order stays newest first.
4. Activity's Unreads filters what is already loaded (`is_unread`), on every tab; nothing new is sent. When fewer than one page (30) of rows is in sight and there is more, older pages load by themselves, at most 5 per opening, tab, or choice change; after that a "Show older activity" row loads 5 more.
5. The kinds menu is for the All tab: Mentions, Threads, Reactions, ticked by default; the last ticked one cannot be unticked (disabled). Filtered locally, through the same path as Unreads. Other tabs ignore it, and the menu button is hidden there.
6. Rows of a tab in Later are checked locally too: a reply that ignores the filter shows no wrong item (Completed needs `date_completed > 0` or `state == "completed"`; Archived needs `is_archived`; In progress neither).
7. Moves: Complete (In progress), Move to in progress (Completed, `mark=uncompleted`), Remove (all three). Archived has open and Remove only: moving from it is unverified. No archive action is shown at all. Reminder actions stay on In progress only.
8. Archived and Completed load when their tab opens, and are reread while loaded on a `saved_*` event. Same page limits as today.
9. Hold: in DMs and Activity a row that stops matching because its state changed stays while the pointer is over the side list, a menu opened from it is open, or it has the keyboard cursor; then it folds away as a sidebar row does. A changed switch, kind, tab or query applies at once. Several at once fold together.
10. Later: a completed row leaves as it does today; no hold.

Decide yourself: spacing within existing tokens, icon choice from the existing set, file splits, exact names.

## Tasks

Order 1, 2, 3, 4, 5, 6 in one worktree. Each commits.

### [x] 1. Core: choices, DMs, Activity. Model: opus
Files: `core/src/sync/side_choices.rs` (new, pattern of sidebar_filter.rs), `views/data.rs`, `views/build.rs`, `activity.rs`, `sync/activity.rs`, `sync/command.rs`, a names matcher (new small module or display.rs), `details/members.rs`.
- `Command::SetDmsUnreads(bool)`, `SetActivityUnreads(bool)`, `SetActivityKind { kind: ActivityKindChoice, on: bool }`; an extra "load 5 more" command or the existing page command reused.
- `DmRow` gains `names: Vec<String>` or equivalent (all forms, per member) and `out_of_sight: bool`; `ActivityItem` rows gain `out_of_sight: bool`; the lists carry their choices. Core never drops a filtered row, it flags it, so the app can hold it. Include the choices and the open conversation in the build key (`cached_view`).
- `pub fn name_matches(names, query) -> bool`.
- Core tells whether the list is empty because of a filter (`Empty` enum with reasons: nothing at all, no unreads, kinds, query), so the copy is chosen from data.
Tests (core): name match by display, full, handle, group member across words; a read DM is out of sight only with Unreads on; the open one stays; muted without mention is out, with mention in; choices survive a restart of Core on the same store and are per workspace; junk pref reads as default; the last kind cannot be turned off; Unreads loads older pages until a page is in sight and stops at 5; a page reply after the tab or workspace changed is not misfiled; no request carries a new parameter.

### [ ] 2. API and core: Later tabs. Model: opus
Files: `slack-api/src/methods/channels.rs` (`saved_list(filter: SavedFilter, cursor)`), `types/saved.rs`, `core/src/saved.rs`, `core/src/sync/later.rs`, `views/data.rs` (`ViewKind::Later(LaterTab)` or a tab in the view), demo/saved.rs (one completed, one archived item, and the filter honoured).
- `enum LaterTab { InProgress, Archived, Completed }`; per tab state loading, ready, failed (retry as the other lists).
- A complete, uncomplete, undo or remove updates all loaded tabs optimistically and rolls back on failure. A saved mark on messages stays driven by in progress as today.
Tests: each tab sends its filter; a wrong item in a reply is dropped; complete moves the row to Completed and back, also on a failed write; a gateway event rereads only loaded tabs; a slow reply does not undo a newer move; a failed tab leaves the others.

### [ ] 3. App: shared hold
Files: `ui/sidebar_hold.rs`, new `ui/row_hold.rs`, `state.rs`, `menu.rs`, `intake.rs` (768 lines, limit 800).
- The rule (which rows stay, release, fold) moves to `row_hold.rs`, generic over list id, group and row id; the sidebar becomes one user of it, behaviour unchanged, its existing tests untouched and green. No second copy.
- motion-5 also works on a sidebar section's fold: keep edits in `folds.rs` minimal, merge main first.

### [ ] 4. App: DMs and Activity controls
Files: `views/dms.rs`, `views/activity.rs`, `views/side.rs`, a shared switch taken out of `prefs/rows.rs` when it fits.
- `side.rs` gets the shared controls: a "Find a DM" text input with search icon and a clear button (Esc clears first, then acts as today), an "Unreads" switch row (role switch, label), the kinds menu button (`Menu` with `.checked`), and the empty state with a button ("Show all messages", "Clear search", "Show all activity").
- Copy: "No unread messages", "No DMs match “x”", "No unread DMs match “x”", "No unread activity", and "No unread mentions" style per tab.
- Held rows fold through task 3's helper in the virtual list; Up/Down skip rows not drawn; the scroll does not jump.
States: loading, empty (each reason), failed, long names, scrolled, narrow. Switch and rows animate by existing tokens only.
Tests: typing filters and Esc or the clear button restores; Unreads hides read rows and the empty state's button turns it off; a row read under the pointer stays, then goes when the pointer leaves; the same with the keyboard cursor; a switch change applies at once; key navigation skips hidden rows.

### [ ] 5. App: Later tabs
Files: `views/later.rs`, tabs row shared from `activity.rs` into `side.rs`.
- Tabs In progress, Archived, Completed; actions per default 7; empty copy per tab ("Nothing in progress", "Nothing archived", "Nothing completed yet").
Tests: Complete moves an item to Completed, "Move to in progress" brings it back; Archived offers only open and Remove.

### [ ] 6. Docs and snaps
README features, docs/reference facts, docs/decisions.md (one line each: choices local per workspace; Activity Unreads filters locally; Later tabs read public filters, archive left out), the #131 -> #106 fix, `docs/live-testing.md` pending probe entry (below), headless snaps.
Snaps, light and dark: DMs, Later (three tabs), Activity with controls; DMs and Activity unread only; an empty result; a narrow window.

## A probe must record
- `saved.list` with `filter=completed` and `filter=archived`: which items come back, `state`, `todo_state`, `is_archived`, `date_completed` and the keys of `counts`.
- From the official client: the request of Archive and Unarchive on a Later item (method, `mark` or other field, value), and whether `mark=uncompleted` brings an archived item back.
- `activity.feed` with `unread_only`: accepted, and paging with it.
- `saved_*` event shapes when an item changes state in another client.

Devices: web/headless snaps only; nothing needs a phone or Casper.

## Rulings and log

From the plan review (these win over the text above):

General
- R1. `core/src/sync/command.rs` is at 798 lines and a test fails above 800: first move a coherent group of variants or helpers out, or carry all choices in one `Command::SetSideChoice(SideChoice)`.
- R2. Core has one pure function per list, `(rows, query, held ids) -> visible indices + Option<Empty reason>`, called by the app once per view build. The app never filters.
- R3. Empty reason order: query, then Unreads, then kinds. Its button clears only that one. The empty state replaces the list only after the last fold has ended.
- R4. A switch, kind, tab or query change is instant (no row folds). Only the switch control itself animates.
- R5. The unread badge in the rail does not follow the choices. The kinds menu closes on a tick like every menu.

DMs
- R6. `ViewBody::Dms` becomes a `DmList` (rows plus the choice); `dms()` keeps returning the slice.
- R7. Name match also covers the row's shown name (member not loaded). Build on `autocomplete::score` and the `aliases` source; `details/members.rs::matches` moves onto the shared one only if its behaviour stays the same.
- R8. DM rows have no keyboard cursor today and get none: pointer and menu hold only. A closed DM just goes.

Activity (replaces default 4)
- R9. Kinds use the existing `ActivityKind`, no new enum.
- R10. Only while a filter hides something: core pages until 10 rows are in sight, at most 3 pages per opening, tab or choice change; the app's own end-of-list paging leaves it alone then. After that a "Show older activity" row sends the existing `LoadMoreActivity`, which resets the budget. While it pages with nothing in sight: the loading bars; then the empty copy plus that row.
- R11. Cleared items leave as today, never held. The cursor moves over visible rows only. A row with the keyboard cursor (only when moved by keys) is held until the cursor leaves it or the list closes; release is per row.
- R12. The first page load must respect `toggled` too, so a read in flight does not come back as unread (`sync/activity.rs:181`; see `refresh_loop` line 90).

Later
- R13. `ViewKind::Later(LaterTab)`, as Activity; fix the equality checks (`later.rs:71,193`, `rail.rs:156`).
- R14. Completed and archived entries live in lists of their own, outside `open` and `entry()`, so message marks and Save are untouched. A read replaces only its own tab. Archived wins over completed. `state == "completed"` without a date counts as completed in `from_api`, so uncomplete works.
- R15. Order: Completed by completion date, Archived by saved date, newest first; no due or Overdue label there. Bodies are filled for the shown tab too. The new tabs read at most 2 pages (100) and say so in a footer line when there are more.
- R16. A gateway reread is one sequence: all loaded tabs read, then applied together, under the present 60 s limit.
- R17. Per the rule that unbuilt controls show disabled (2026-12-18): "Archive" on In progress and "Move to in progress" on Archived show disabled through the clickable wrapper (`None`). Nothing is sent. (Replaces "No archive action is shown" and default 7's last part.)

Hold (replaces task 3's generic design)
- R18. Share one small helper (previously drawn, now out of sight, held or keeps -> held ids; per-row release and fold) used by the sidebar, DMs and Activity. `gone`, sections and collapse stay in the sidebar. The side list column gets its own `on_hover_change`, header included, and the workspace switch clears its hold.
- R19. Folds inside `virtual_rows` work (Unreads does it: `views/unreads.rs:174` with `switcher::fold`). Leave hidden rows out of the count through one visible index list per view (drawn or `fold_moving`). The virtual key moves to the fold wrapper under a new key; update `scroll_into_view(item_key)` in `views/activity.rs`.
- R20. `docs/motion.md` gets the side-list hold and the instant switch; docs/decisions.md gets a line for the keyboard cursor hold.
