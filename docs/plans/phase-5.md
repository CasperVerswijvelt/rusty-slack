# Phase 5: views and navigation

Branch `feat/phase-5`, worktree `/Users/casper.verswijvelt/rusty-slack-phase5` (its own `target/`). Lands on `main` by the contract (rebase, `scripts/gate full`, fast-forward, push). Casper is away: every product choice takes a default, logged under "## Phase 5 defaults" in `docs/review-later.md` (choice, alternative, cost of changing later), and the plan ends with a "## Phase 5 live check" list there.

API shapes: `docs/reference/slack-web-api.md`. Shortcuts: `docs/reference/slack-behaviour.md`. Look: `docs/reference/slack-ui.md`, `reference-shots/`.

## Scope

In:
- Rail: Home, DMs (Cmd+Shift+K), Activity (Cmd+Shift+M; All, Mentions, Threads, Reactions filters; R marks read, C clears), Files, Later (A saves a focused message; "Remind me" sets a due time, no real reminder fires), More (menu: Unreads, Threads, Browse channels, Files). Every rail item is enabled. Ctrl+1 opens Home.
- Sidebar top group: Unreads (Cmd+Shift+A), Threads (Cmd+Shift+T, unread first), Later.
- Sidebar organisation: Starred, custom sections (create, rename, delete, move a channel, star and unstar), collapse per section, Option-click a header collapses or expands all, sort (Alphabetical, Recent activity) through Slack's section and prefs API.
- Channels: browser (Cmd+Shift+L) with search and join; leave from the channel row menu and the header; create channel modal; new message (Cmd+N) to start a DM or group DM.
- Read state: mark unread (Option-click a message, U on a focused message, row menu), Shift+Esc marks all read, Option+Shift+Up/Down previous or next unread, Option+Up/Down previous or next sidebar row, Cmd+[ and Cmd+] history, Cmd+J first unread.
- #25: a Refresh during a sync queues one more sync, keeping `refetch_selected`.
- #23: split `crates/app/src/ui/mod.rs` below 800 lines while adding the view modules.
- Demo mode shows every feature above (demo sections, saved items, activity, threads, files, browsable channels, users for Cmd+N).

Out (follow-up issues if real work): real reminders and notifications for due items, section reorder by drag, section emoji, Huddles, Drafts & sent, Directories, Unreads view sort and section filters beyond the default, Files filters, Slack Connect, `sidebar_behavior` modes.

## Rulings and defaults

Product defaults (each becomes a line in `docs/review-later.md`, Phase 5 defaults):
- D1 Sections use the web-only `users.channelSections.*` (lasting choice in the contract; Casper asked for defaults). Shapes are unprobed; a list call that fails or parses to nothing falls back to the built-in Channels and Direct messages sections, and writes then fail with a banner-free error toast. Alt: local-only sections. Cost: lenient parsers, and a wrong shape shows the fallback.
- D2 Collapse state is client-local, per workspace, in the core settings file (no API found). Alt: guessed `is_collapsed` on `set`. Cost: collapse does not sync between devices.
- D3 Sort: one sidebar-wide `channel_sort` pref, written with `users.prefs.set`; offered values Alphabetical (`default`) and Recent activity (`recent`); `priority` and `recent_dms` read as Recent activity. DMs always sort by recent activity, as Slack. Alt: per-section sort in the `channel_sections` pref. Cost: one parser.
- D4 Sections are not reordered (no API found); order is the API's linked list, unknown sections after. Alt: guess `next_channel_section_id` on `set`. Cost: a menu entry later.
- D5 Starred is the `stars` section; star and unstar move the channel into or out of it with `channels.bulkUpdate`. An unstarred channel goes back to the `channels` section (or the `direct_messages` section for a DM).
- D6 A collapsed section still shows its unread rows and the selected row (Slack's behaviour).
- D7 Later uses web-only `saved.*`. "Remind me" offers In 20 minutes, In 1 hour, In 3 hours, Tomorrow 9:00, Next week (Monday 9:00); it sets `date_due` only, shows "Due in ..." / "Overdue" on the item, fires nothing. Alt: documented `todos.*` (token scope unconfirmed). Cost: one source swap.
- D8 Activity uses web-only `activity.feed` + `messages.list` to fill bodies. Filters: All, Mentions (`at_*`, `keyword`), Threads (`thread_v2`), Reactions (`message_reaction`). R toggles read with `activity.markRead`/`markUnread`; C clears: marks read and hides the item until the next app run (no clear API found). Alt: C = read only. Cost: a hidden-key set.
- D9 Threads view uses web-only `subscriptions.thread.getView`, unread threads first then newest; opening a thread marks it with `subscriptions.thread.mark`. Each item shows the root and up to 2 latest replies; clicking opens the conversation with the thread pane (reuses the pane). Alt: inline reply in the view. Cost: a composer per item.
- D10 Unreads view: conversations with unread messages (from counts), mentions first then sidebar order, each group shows the messages after `last_read` (`conversations.history` with `oldest`, up to 20 per group, at most 25 groups). Esc on a group marks it read; "Mark all read" button with Undo for 10 s. Alt: Slack's sort options. Cost: a menu.
- D11 Mark all read (Shift+Esc and the Unreads button): optimistic at once, then `conversations.mark` per conversation, sequential, 1.2 s apart, honouring `Retry-After`; a failed one is unmarked. Alt: parallel. Cost: one constant.
- D12 Mark unread sends `conversations.mark` with the chosen message's ts minus 1 µs (as a ts string), so the chosen message and all after it are unread. The divider moves to the message at once.
- D13 Cmd+N picks people from users already known locally (cache, DM peers, message authors) and matches name, display name, real name; no `users.list` (decision 2026-12-18). Alt: edge `users/search`. Cost: people you never met are not findable.
- D14 Channel browser lists public channels with `conversations.list` (`exclude_archived`, 200 per page, at most 10 pages), filters locally, joined channels marked; sort by name; Enter or Join joins, View opens without joining is out (join only). Alt: edge `channels/search`. Cost: very large workspaces see the first 2000.
- D15 History back and forward: per workspace, max 50 entries, records conversations and views (Home, DMs, Activity, Later, Files, Unreads, Threads), not thread panes.
- D16 Option+Up/Down move over the visible sidebar rows (top group items included, collapsed rows skipped); Option+Shift+Up/Down over unread rows only, wrapping off. Cmd+J scrolls to the "New" divider of the open conversation, or does nothing when there is none.
- D17 Files view: `files.list` (documented), 50 newest files visible to you, name, type, sharer, channel, date; click downloads through the existing download path. Alt: Files stays disabled. Cost: one view.
- D18 Create channel modal: name (normalised to lowercase, spaces to `-`), Private toggle; on success the new channel opens. No member invite step.
- D19 Row menus: right-click a sidebar row gives Star or Unstar, Move to section (list + New section), Mark as read (when unread), Leave channel (channels only). Close DM is out. Right-click a section header: Rename, Delete (custom only), Collapse all.
- D20 Section collapse animates its rows' height over MEDIUM (a size change, docs/motion.md); views swap instantly like conversations do.
- D21 (taken after the T10 critique) Rail DMs, Activity and Later work as in current Slack desktop: their list replaces the sidebar column (same width, its own header), and the item you pick opens its conversation in the message pane; the sidebar comes back on Home. Unreads, Threads and Files stay in the message pane. Alt: all lists in the message pane (as first built in T10). Cost: a sidebar slot that swaps content; going back is a move of two list views.

Decide yourself (implementers): names of private helpers, test fixture contents within the shapes doc, icon glyph choice from the existing icon set style, copy wording following Slack where a shot or the shapes doc has it. List each such pick in your report.

Model rule: tasks marked `Model: opus` touch protocol, sync or read-state logic.

## Tasks

Order: T1, T2 in parallel worktrees (disjoint crates), then T3 to T7 in the feature worktree in order, then T8 to T13 (app, strictly sequential). Each task: tests first, commits its work on `feat/phase-5` with the plan tick in its last commit, runs the touched crates' tests and `scripts/gate fast`. The full gate runs once, at landing.

- T1 API layer. Model: opus
  - Files: `crates/slack-api/src/{types.rs,client.rs,lib.rs}`, new modules allowed (`src/methods/*.rs`) to keep files under 800 lines, `src/gateway/events.rs`, `tests/client.rs`, `tests/gateway.rs`, `tests/fixtures/*.json`.
  - Methods (one async fn each on `Client`): `channel_sections(cursor)`, `create_section(name)`, `rename_section(id,name)`, `delete_section(id)`, `move_channels(insert: &[(String, Vec<String>)], remove: &[(String, Vec<String>)])`, `prefs_get(names)`, `prefs_set(name,value)`, `threads_view(current_ts, limit)`, `thread_mark(channel, thread_ts, ts, read)`, `activity_feed(types, cursor, limit)`, `activity_mark(entries, read)`, `messages_list(&[(channel, Vec<ts>)])`, `saved_list(cursor)`, `saved_add(channel, ts, due)`, `saved_update(channel, ts, Update)`, `saved_delete(channel, ts)`, `conversations_list(cursor, limit)`, `join(channel)`, `leave(channel)`, `create_channel(name, private)`, `open_conversation(users)`, `files_list(page, count)`.
  - Gateway events: the four section events, `thread_marked`, `saved_added`/`updated`/`deleted` (lenient).
  - Tests: one wiremock test per method asserting the form fields sent and the parsed result (`sections_list_follows_cursor`, `sections_set_sends_name_and_emoji`, `bulk_update_sends_insert_and_remove_json`, `bulk_update_omits_empty_remove`, `threads_view_parses_root_and_replies`, `activity_feed_parses_mention_thread_reaction`, `messages_list_sends_message_ids_json`, `saved_add_sends_item_fields`, `conversations_list_pages`, `create_channel_name_taken_is_error`, `open_conversation_joins_users`, `files_list_parses`, ...); gateway parse tests for each new event incl. unknown fields.
  - Acceptance: every method above exists with a test; fixtures hand-written from the shapes doc; no network.
- T2 Split `ui/mod.rs` (#23) and add view routing. App only, parallel to T1 in worktree `/Users/casper.verswijvelt/rusty-slack-phase5-app` on branch `feat/phase-5-app`, merged into `feat/phase-5` by its implementer.
  - Move `State` sub-areas into modules (`ui/state.rs` construct and launch, `ui/intake.rs` view intake and wake, `ui/commands.rs`, `ui/window.rs` main_window), each under 800 lines; `mod.rs` under 800.
  - Add `ui/views/mod.rs` with an app-side enum `Pane::{Conversation, View(ViewKind)}` placeholder only if needed by T8; no new visible behaviour. Snap flag `--view <name>` plumbing in `scripts/run` and `main.rs`/`startup.rs` that opens a named view in demo snaps (only `home` valid now).
  - Tests: existing suite green; a rule test `mod_rs_under_800_lines` in `crates/app/tests/ui_boundary.rs` style (fails if any `crates/app/src/ui/*.rs` exceeds 800 lines).
  - Acceptance: no behaviour change, scroll bench unchanged (run it before and after, report both numbers).
- T3 Core: sidebar sections, star, sort, collapse. Model: opus
  - `SlackSource` gains section, prefs methods (defaults returning `Unsupported` so fakes compile). Store schema 9: `sections` table (id, name, kind, next_id, position) and `section_channels` (section_id, channel_id, position). Collapse set and sort in core settings (D2, D3).
  - View: `sidebar()` becomes `sidebar(convs, sections, sort, collapsed, names)`: order Starred, custom and other sections by list order, Channels, Direct messages; channels not in any section fall into Channels or Direct messages; `SidebarSection` gains `id`, `kind`, `collapsed`, `can_rename`, `can_delete`; collapsed sections keep unread and selected rows (D6).
  - Commands: `CreateSection{name, with_channel: Option<String>}`, `RenameSection{id,name}`, `DeleteSection{id}` (its channels return to Channels/DMs), `MoveToSection{channel, section}`, `SetStarred{channel, starred}`, `SetCollapsed{section, collapsed}`, `SetAllCollapsed(bool)`, `SetSort(Sort)`. Optimistic, rolled back with an error on failure.
  - Realtime: the four section events update the model.
  - Demo: Main demo gets Starred (2 channels, 1 DM) and a custom section "Projects" (3 channels); writes work in memory.
  - Tests (core): `sections_order_follows_linked_list`, `unsectioned_channels_fall_into_defaults`, `collapsed_section_keeps_unread_and_selected`, `move_to_section_sends_insert_and_remove`, `star_moves_into_stars_section`, `failed_move_rolls_back`, `delete_section_returns_channels`, `sort_recent_orders_by_latest`, `section_event_upsert_renames`, `sections_fallback_when_list_fails`, `collapse_survives_restart`.
- T4 Core: read state, navigation, #25. Model: opus
  - Commands: `MarkUnread{channel, ts}` (D12), `MarkAllRead` and `UndoMarkAllRead` (D11; undo within 10 s re-marks to old cursors), `Refresh` queues (#25).
  - Pure functions in new `crates/core/src/nav.rs`: `next_row(order, current, dir)`, `next_unread(order, current, dir)` over `ViewState::sidebar_order()` (top group ids + visible rows, D16); `History` (push, back, forward, cap 50, D15) kept in the app-free core but owned per workspace by the app State; `first_unread_ts(view)` for Cmd+J.
  - Tests: `mark_unread_sets_cursor_before_message`, `mark_unread_moves_divider`, `mark_all_read_spaces_calls_and_rolls_back_failure`, `undo_mark_all_read_restores_cursors`, `refresh_during_sync_runs_again_with_refetch` (#25), `next_row_skips_collapsed`, `next_unread_stops_at_ends`, `history_back_forward_truncates_on_push`, `history_caps_at_50`, `first_unread_is_divider_ts`.
- T5 Core: Unreads, Threads, DMs views. Model: opus
  - `Command::OpenView(ViewKind)` with `ViewKind::{Home, Dms, Activity(ActivityFilter), Later, Files, Unreads, Threads}`; `ViewState.view: Option<ViewData>` with ready-to-draw rows (reuse `MessageRow` building from `view.rs`/`rows`).
  - Unreads (D10): groups with title, kind, rows; `MarkGroupRead{channel}`. Threads (D9): items with root row, reply rows, unread count, unread first; `ViewState.threads_unread` for the sidebar bold state; opening a thread marks it. DMs: one row per DM/MPIM, newest first, last message preview text (from the cache or a 1-message history fetch), unread state.
  - Demo: unreads across 3 channels, 3 followed threads (2 unread), DMs with previews.
  - Tests: `unreads_groups_mentions_first`, `unreads_group_mark_read`, `threads_unread_first_then_newest`, `opening_thread_marks_it`, `dms_view_newest_first_with_preview`, `view_switch_is_instant_and_keeps_selected_conversation`.
- T6 Core: Activity, Later, Files. Model: opus
  - Activity (D8): items with kind (mention, thread, reaction), actor, conversation, time, message row; filter in `OpenView(Activity(filter))`; `ActivityMarkRead{key, read}`, `ActivityClear{key}`; `RailBadge` gains `activity` unread count.
  - Later (D7): `SaveMessage{channel, ts}`, `UnsaveMessage`, `SetDue{channel, ts, due: Option<i64>}`, `CompleteSaved`; items with message row and due label from `tz.rs`-style pure fn `due_label(now, due)`; `MessageRow.saved: bool` so the toolbar shows Saved.
  - Files (D17): items with name, kind, sharer, channel, date; download uses existing `Download`.
  - Demo: 6 activity items of all kinds (3 unread), 3 saved (one overdue, one due tomorrow), 8 files.
  - Tests: `activity_filters_by_kind`, `activity_mark_read_sends_entry`, `activity_clear_hides_until_restart`, `save_marks_row_saved`, `due_label_cases` (in 20 min, tomorrow, overdue), `complete_removes_from_list`, `files_list_rows`.
- T7 Core: channels and new message.
  - Commands: `BrowseChannels{query}` (D14; list cached after the first load), `Join{channel}` (opens it), `Leave{channel}` (removes the row, selects the next row), `CreateChannel{name, private}` with pure `normalize_channel_name` and validation errors as data, `OpenDm{users: Vec<String>}` (conversations.open, then open it), `PeopleSearch{query}` over known users (D13).
  - Demo: 12 browsable channels (5 not joined), 15 known users.
  - Tests: `browse_filters_and_marks_joined`, `join_adds_row_and_opens`, `leave_removes_row_selects_next`, `normalize_channel_name_cases`, `create_name_taken_is_error_data`, `open_dm_with_two_users_is_mpim`, `people_search_matches_display_and_real_name`.
- T8 App: sidebar organisation. (App tasks T8 to T13: each adds its demo snap with `--view` or a scene, a fresh critique reviewer checks the snaps against `reference-shots/` and `slack-ui.md`, findings fixed in the same task.)
  - Sidebar header with chevron and compose icon (compose = Cmd+N, enabled in T12, disabled until then), top group (Unreads, Threads, Later rows; enabled when their views land: T9, T11), section headers with chevron and collapse (MEDIUM size change), Option-click collapse all, header menu (Rename, Delete, New section, Sort: Alphabetical, Recent activity), row right-click menu (D19 minus Leave until T12), rename and new-section modal.
  - Tests (app): `section_header_click_collapses`, `option_click_collapses_all`, `row_menu_star_moves_row`, `new_section_modal_creates`, `sort_menu_sends_sort`.
- T9 App: Unreads and Threads views, rail Home, view keys Cmd+Shift+A, Cmd+Shift+T, Ctrl+1; Esc in Unreads marks the focused group; Mark all read with Undo toast. Tests: `cmd_shift_a_opens_unreads`, `unreads_esc_marks_group`, `threads_view_opens_thread`, `home_rail_returns_to_conversation`.
- T10 App: DMs and Activity views, rail DMs and Activity (badge), Cmd+Shift+K, Cmd+Shift+M, filter tabs, R and C keys on the focused item. Tests: `cmd_shift_k_opens_dms`, `activity_filter_tabs`, `activity_r_marks_read`, `activity_c_clears`.
- T11 App: Later and Files views, rail Later and Files, More menu (Unreads, Threads, Browse channels disabled until T12, Files), A key and toolbar Save, Remind me submenu (D7). Tests: `a_saves_focused_message`, `remind_me_sets_due`, `later_complete`, `files_click_downloads`.
- T12 App: channel browser modal (Cmd+Shift+L), join, leave (row menu, header menu), create channel modal, new message (Cmd+N, compose icon) with people picker chips. Tests: `cmd_shift_l_browse_and_join`, `leave_from_row_menu`, `create_channel_flow`, `cmd_n_two_people_opens_group_dm`.
- T13 App: read-state keys and close. Option-click and U mark unread, Shift+Esc mark all read, Option(+Shift)+Up/Down, Cmd+[ and Cmd+], Cmd+J. Tests: `option_click_marks_unread`, `u_marks_unread`, `shift_esc_marks_all`, `option_down_next_row`, `option_shift_down_next_unread`, `cmd_bracket_history`, `cmd_j_scrolls_to_divider`. Also: phase 5 defaults and live check in `docs/review-later.md`, decisions log lines for any settled lasting choice (none expected), `docs/reference/slack-behaviour.md` notes. Scroll bench run reported.

## UI task check (T8 to T13)

- Goal: reach every Slack place and organise the sidebar as on desktop Slack.
- Everything created is usable in the task: a new section can take channels in T8; a created channel opens in T12; a saved message shows in Later in T11.
- States per view: loading (placeholder rows, as the sidebar), empty (one line of copy, Slack's wording where known: "You're all caught up" for Unreads), error (one line plus Retry), long (scrolls, virtualised like the message list), scrolled (kept per view while the app runs). Swaps between views and conversations are instant (D20, motion.md); menus appear at once and fade out over SHORT; collapse animates height over MEDIUM.
- Shared components: `clickable`, `modal`, the message row renderer, `switcher` for loading to content fades, the existing popover menu from `message_actions`. A new list component only if the message list cannot host view rows (implementer states why).
- Device: Mac only (headless snaps); live feel at Casper's phase close.

## Open questions

None waiting: Casper asked for defaults. All are D1 to D20 above.

## Preflight (plan review, adopted; these override the task text above where they differ)

Cross-cutting:
- P1 Toast: T3b adds `ViewState.toast: Option<Toast{text, undo: Option<Command>, seq}>`, dismissed by a core timer (5 s, 10 s with undo). Section, save, mark-all and channel write failures use it, not `ctx.fail()`. T8a draws it (fade in and out over SHORT).
- P2 Sort comes from userBoot `prefs.channel_sort` (already parsed in `types.rs`), cached in a schema 9 `prefs` key/value table, written with `users.prefs.set`, updated by the existing `PrefChange` event. No `prefs_get`. Collapse lives in a schema 9 `collapsed` table (resets on a schema bump: logged cost).
- P3 One `docs/decisions.md` line, "default while away": phase 5 uses web-only `users.channelSections.*`, `users.prefs.set`, `saved.*`, `activity.*`, `messages.list`, `subscriptions.thread.*`. Written in T13.
- P4 `ViewState.view: Option<Arc<ViewData>>`, rebuilt only when its inputs change (generation counter), never on typing or presence publishes.
- P5 800-line limit: new demo data in `demo_sections.rs`, `demo_views.rs`; `serve.rs` match only dispatches, logic in `sync/sections.rs`, `sync/views.rs`, `sync/channels.rs`; new model state in its own structs; new trait methods in a `SlackSource` split file if `source.rs` would pass 800; new realtime handlers in `realtime_sections.rs`; new API types in `src/types/*.rs`; new API tests in new files (`tests/sections.rs`, `tests/views.rs`, `tests/channels.rs`).

Per task:
- T1 splits into T1a (sections, prefs_set, threads, activity, messages.list, gateway events, `counts` with `thread_counts_by_channel=true` parsing `threads{has_unreads, mention_count}`) and T1b (saved, conversations list/join/leave/create/open, files.list). Add `Error::Unsupported` (in T1a) and cover it in `user_message` (`serve.rs:44`).
- T2: the new enum is `Main::{Conversation, View(ViewKind)}` (`Pane` exists). `ui/messages.rs` (818) is split too. No `--view` flag: views get named scenes in `crates/app/tests/scenes.rs` and demo snaps go through those.
- T3 splits into T3a (schema 9, `sidebar()` with `selected` and hidden set, sort, collapse, fallback) and T3b (commands, rollback, toast, realtime, demo). Keep every row and add `ChannelRow.collapsed_hidden: bool` (Cmd+K and rail badge walk all rows; collapse animation needs them). Keep empty `standard` sections, hide empty built-ins. Section order follows the linked list; fixed order only in fallback. In fallback Star, Move and New section render disabled. Rows in a section follow the sort pref; the DM section always sorts by recency. Top group items (Unreads, Threads, Later) are core data in `ViewState.top_items` with bold state.
- T4: new `Model::mark_unread` moves the cursor and `divider_cursor` back and suppresses auto-read (`ViewedLatest`) until the conversation is opened again; Esc still marks read. Our own backwards echo in `marked()` is kept. Undo of mark all read cancels queued calls and re-marks those already sent; a conversation whose old cursor was `None` is restored locally only. #25: an `AtomicBool refetch_again` next to `sync_again`. History lives in core `Model` with `Command::Back`, `Command::Forward` (navigating does not push).
- T5: while a view is shown no conversation counts as open (no auto-mark, notifications as when away, Esc does not mark the hidden conversation). View messages stay in memory, never in the cache (logged: no offline views). Unknown authors through `sync/users.rs`. DM previews: 30 newest DMs, once per run, 4 at a time.
- T6 splits into T6a (Activity) and T6b (Later, Files). `RowKey` gains a saved generation so `MessageRow.saved` updates. Files download looks the file up in the Files view state by file id. Thread mark on open only for threads the last `getView` called unread (that belongs to T5).
- T7 is `Model: opus`. Join, Create and OpenDm insert the returned channel (`m.joined(conv_record(..))`) before opening; an MPIM with a sparse reply runs `sync_fresh` first. The optimistic insert is idempotent with `Event::Joined`/`Left`. Leave selects the next row. `Store::known_users()` for D13.
- T8 splits into T8a (generic `ui/menu.rs` with submenus, form modal with a text field, toast; all added to `modal_open()`/overlay gating and the root chain) and T8b (sections UI). Section keys become `section-{id}`. Option-click: test through the press with mods if the headless runtime can hold Option, else through the `State` method.
- Keys: Ctrl+1 and Ctrl+0 are checked before the Cmd early return in `global_keys`; Option(+Shift)+Up/Down go in `on_key_preview` so they work from the composer; A and U go in `message_key`; Activity has its own item focus. Opening a view closes search.
- T12 splits into T12a (browser, join, leave, create) and T12b (Cmd+N people picker).

Extra logged costs: sections' `channel_ids_page` is not paged (later channels show under Channels); Unreads opens cost up to 25 history calls; DM previews up to 30 calls per run; the browser up to 10 calls (a rate limit leaves a partial list).

Final task order: T1a and T2 in parallel; T1b; T3a; T3b; T4; T5; T6a; T6b; T7; T8a; T8b; T9; T10; T11; T12a; T12b; T13.

## Progress

Tick here, in the task's last commit.

- [x] T1a API: sections, prefs_set, threads, activity, messages.list, counts threads, gateway events, Error::Unsupported
- [x] T2 App: split ui/mod.rs and messages.rs (#23), Main enum, 800-line rule test
- [x] T1b API: saved, conversations.*, files.list
- [x] T3a Core: schema 9, sidebar sections view, sort, collapse, fallback
- [x] T3b Core: section commands, rollback, toast, realtime, demo sections
- [x] T4 Core: mark unread, mark all read and undo, nav, history, #25
- [x] T5 Core: views infra, Unreads, Threads, DMs
- [x] T6a Core: Activity
- [x] T6b Core: Later, Files
- [x] T7 Core: browse, join, leave, create, open DM, people search
- [x] T8a App: menu, form modal, toast
- [x] T8b App: sidebar sections UI
- [x] T9 App: Unreads, Threads views, Home
- [x] T10 App: DMs, Activity views
- [x] T10b App + core: DMs and Activity lists in the sidebar column (D21). Model: opus
- [x] T11 App: Later, Files, More menu, save and remind
- [x] T12a App: channel browser, join, leave, create
- [x] T12b App: new message (Cmd+N)
- [x] T13 App: read-state keys, docs, live check

## Review state

- Round 1 at c27514d (base a8c5b13): areas correctness (core sections and read state; core views and channels), protocol and security, architecture, UI and product.
- Pending for the fix wave from the T12b critique: sidebar keeps the conversation selected while New message shows; people dropdown not under the To field; chips without avatar; no divider under To; browser search text too big; create form 20 px gap and focus ring.
- Scroll bench: p50 0.72 / p95 1.41 ms against phase 4 p50 0.54 / p95 1.02 ms (rise from phase 5 core work, cause open).
- Flaky under load: `image_handles_are_evicted`, `evicted_image_reloads_without_extra_wake` (passed alone).
- Round 1 result: 2 blockers (mark-all batch never cleared so a later Undo undoes an old batch; section rename sends emoji "" and erases it), 7 majors (mark unread overwritten by queued mark-all; undo re-mark loop not cancelled by a new batch; Unreads view not rebuilt on read changes; Later body lost after switching conversation; write-failure handling copied in 5+ places with InvalidAuth inconsistent; view_key swallows message keys while Activity is open; Activity focus_id read from the wrong UI state), minors as listed by the area reports. All go to fix waves (no verify step, per my-review: every finding fixed anyway). Waves: A1 core read state, sections, API; A2 core views, Later, channels; B app and T12b critique. Round 2: verifier plus a review of the fix commits (sync code touched).
- A1 done (98dcd2f), A2 done (1bfe2b0). Bench cause: hidden hover toolbar on every row since ea3fff2; default: build it only for the hovered or focused row (wave B). Wave B done (3d106d8): bench messages p50 0.25 / p95 0.80 ms, 907 nodes. Round 2 running: verifier on B1-B2, M1-M7, m1-m7 plus a correctness review of c27514d..3d106d8.
- Round 2 verifier: B1, B2, M1-M7, m1-m7 fixed. New major N1: an in-flight mark-all mark (read_marks.rs:84-99, rate-limit retry) lands after a Mark unread and leaves the channel read (read_state.rs:94-98 drops only queued entries). M7 fix has no test that fails without it (needs items shifting under the index). Correctness review of the fix diff: N1 as above; N2 an undo mark-back in its rate-limit wait sends the old cursor after a newer mark all read (read_marks.rs:154); N3 hover toolbar of the previous row vanishes without the SHORT fade when the pointer moves row to row (messages.rs:463-475, message_actions.rs). Wave C (one more local fix plus an independent verifier) fixes N1-N3 and pins M7.
- Wave C done (5e530fa): N1-N3 fixed, M7 pinned; bench p50 0.26 / p95 0.82 ms. Independent verifier: N1-N3 and M7 fixed for their cases, 0 blockers, 4 new majors in the wave C read-mark code (all need Slack rate limits during Mark all read): R1 Undo after a Mark unread sends the pre-mark-all cursor last (read_marks.rs:86-103); R2 the late mark-all echo turns the sidebar read while Slack is unread (model.rs:704-730 own_unread_echo matches only the held cursor); R3 a rate-limited resend of the held cursor lands after the user read the channel (read_marks.rs:90); R4 the N2 batch check drops a needed mark-back (read_marks.rs:193-195, 162).

## Fix wave D (ruled: go with the recommendation)

- [x] D: per-channel read marks send the channel's current intended cursor at send time; tests for R1-R4.
  Model: opus

Then a fresh review; land at A- or better; a remaining major stops the merge and is reported.

## Earlier open decision (resolved)

Round 2 plus one local fix and a verifier left 4 majors (R1-R4), so per my-review they go to Casper; no grade of A- yet, so feat/phase-5 is not merged. Recommendation: one more fix wave (Opus) that replaces the snapshot sends with one per-channel queue that always sends the channel's current intended cursor at send time (latest intent wins, echoes matched by sent cursor), with tests for R1-R4; then a fresh correctness review and land. Alternative: waive R1-R4 (rate-limit races only), file one issue, and land now.

## Wave D review (a703601): stopped, not merged

Fresh review: R1-R4 fixed and pinned, but 2 new blockers, 0 majors, 3 minors. Per the ruling, a remaining major stops the merge.
- X1 blocker: read_state.rs:144-146 with read_marks.rs:177-178. `acked` is only set by our own sends; another device's echo or reconnect counts move the cursor but leave `acked` stale, so next_mark skips a needed send. Repro: read C1 here, mark unread on the phone, open C1 here: nothing sent, Slack stays unread. Normal multi-device use, no rate limit needed.
- X2 blocker: read_state.rs:131-133, model.rs:712. `sent` is never cleared, so a later echo from another device at a ts we once sent is dropped as our own; `sent` grows all session.
- Minors: read_marks.rs:31-36 wrong "Could not mark as unread" toast when a later cursor fails; read_marks.rs:163-165 doc says Ok means Slack holds it; read_marks.rs:175-179 two concurrent send_mark for one channel with out-of-order replies.
- Reviewer's suggested fix: update or clear `acked` when an echo or reconnect counts move the cursor; treat an echo as own only while it matches an unechoed sent cursor (remove on echo).
Ruling: fix X1 and X2 (Opus), fresh correctness review, merge at A- or better. If that review finds another blocker in read state, rebuild it on the simpler model (Slack's read position from events and reconnects is the only truth; a local mark shows optimistically and the next server value replaces it; no echo bookkeeping), log that as a phase 5 default, review, then land.

- [x] E: fix X1 and X2 with a test each.
  Model: opus
- Wave E done (90a2425). Fresh review: 0 blockers, 2 majors: (M1) a rate-limited send leaves its cursor in `sent`, so a later echo from another device at that ts is dropped (X2 again); (M2) stale counts or full-sync cursors are sent back to Slack as intent and our own corrective echo is dropped, undoing a user's read on every device. Echo bookkeeping is the root cause in both, so per the ruling's intent read state is rebuilt on the simpler model (phase 5 default).

- [x] F: rebuild read marks on the simple model (Slack is the only truth, optimistic local marks, no echo bookkeeping); tests.
  Model: opus
- Wave F done (f1b1503, -204 production lines). Fresh review: 0 blockers, 3 majors: (G1) read_marks.rs:106-120 a failed send drops a newer unsent wish; (G2) a single read waits behind the whole mark-all queue (1.2 s spacing each) and a queued mark-all wish overwrites a newer read from another device; (G3) review-later.md lines 20, 175, 191 contradict the code. Minor: failure toast text from the current unread flag. Follow-up (pre-existing): counts or full sync fetched before a send settles can show the old state until the next server value.

- [x] G: fix G1-G3 and the toast minor (one local fix, then an independent verifier; a remaining major stops the merge).
  Model: opus
- Wave G done (2765196, +70 production lines). Undo of mark all stays spaced 1.2 s (implementer's choice to avoid rate limits; log as a phase 5 default at landing). Verifier: G1-G3 fixed; toast minor partly fixed (latest can move while a mark-all wish waits). New major H1: read_state.rs:104-112 `server_read` clears a mark-all wish on any server cursor at or after it, without knowing when that value was fetched. A full sync (serve.rs:666-670), reconnect counts or an older queued event read before a landed Mark unread can clear a later Mark all read wish, so Slack stays unread. Needs a slow sync plus Mark unread then Mark all read in that window. Stopped per the ruling; not merged.
Ruling: fix H1 by removing the clearing rule; a queued Mark all read mark sends the channel's newest message position at send time; regression test; verifier; land at A- or better, else report and keep the branch.

- [x] H: Mark all read wishes resolve to the newest message at send time; drop server_read clearing; H1 test.
  Model: opus
- Wave H done (969d46e, -2 production lines). Verifier: H1 fixed (test fails without the fix), toast minor fixed. New blocker B1 (ask Casper): read_state.rs:111-113 resolves a queued Mark all read wish to latest(channel), and count_message moves latest for new messages, so a message (with its mention) arriving after Mark all read but before that channel's send (up to N x 1.2 s) is marked read on Slack and never surfaces. New majors: M1 read_marks.rs:110,136 a busy channel keeps `current` false and resends without spacing, blocking the drain; M2 read_state.rs:206-211 Undo skips a channel whose mark resolved past the saved cursor. Test queued_mark_all_does_not_move_back_past_other_device_read passes without its echo line. Stopped per the ruling; not merged; branch kept.
- Verifier's proposed fix: resolve a Mark all read wish to max(wish, newest server cursor seen for that channel while it waits), recorded in marked, apply_counts and keep_last_read without clearing the wish; a stale value only raises it to a point Slack once held, at or below the newest message at Mark all read time. Fixes H1, B1, M1 (resolved value no longer moves with new messages) and M2 (sent cursor stays the saved one unless another device read further). Cost: one map, three one-line updates.
Ruling: take the verifier's model; tests for H1, B1, M1, M2; fresh verifier; land at A- or better, else report and keep the branch.

- [x] I: Mark all read wish = position at press time, raised only by newer server cursors, never lowered; tests H1, B1, M1, M2.
  Model: opus
