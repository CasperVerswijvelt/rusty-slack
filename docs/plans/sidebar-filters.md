# Sidebar filters and row menu

Branch `sidebar-filters` only; this file is deleted before landing. User goal: act on any conversation from its
sidebar row, and see only the conversations that need attention.

C = `crates/core/src`, A = `crates/app/src/ui`.

## Scope

In: row menu items (mute, notifications, copy, close a DM), closing DMs, filters (whole sidebar and per section), hide
muted, small bugs in the code touched.
Out: Slack's "Active only" filter, per section sort, a preferences pane (feat/settings owns the prefs files), drag and
drop, writing `sidebar_behavior` or any other unverified pref to the server, Cmd+Enter windows.

## Defaults taken (Slack documents none of these unless said)

| # | Question | Default |
|---|---|---|
| D1 | Filter choices | "All conversations", "Unreads only", "Mentions only"; a section can also be "Same as sidebar" (its start value). A section's own choice wins over the sidebar's (documented) and survives a change of the sidebar's |
| D2 | Where | Slack's "Manage my sidebar" button at the top of Home (documented), left of the existing compose button, menu "Filter", "Sort" (the existing choices), "Hide/Show muted conversations" (documented labels). Per section: a "Filter" submenu in the section header menu (documented) |
| D3 | What matches | Unreads: what the sidebar draws bold or with a badge (`draws_unread`), so a muted conversation only with a mention. Mentions: a badge; an unread DM or group DM counts, as Slack gives it a badge |
| D4 | Hide muted | Off at first. A muted conversation with a mention still shows (Slack: numbered badges still show) |
| D5 | Collapsed plus filter | A collapsed section keeps showing what it does today, minus what the filter hides |
| D6 | Nothing matches | The section header stays (its menu is the way back) with no text under it. The empty rule for sections without conversations is unchanged |
| D7 | When a row leaves | The open conversation always shows. A row that stops matching because its state changed (read, muted) stays while the pointer is over the sidebar list or a menu opened from it is open, then folds away; with the pointer elsewhere it folds at once. Changing a filter, hide muted, or a section's collapse applies at once |
| D8 | Kept where | This computer, per workspace, in the store beside the collapsed sections. Lost when the cache is reset, as those are |
| D9 | `sidebar_behavior` from boot prefs | Read only, and only while the user made no choice here: `hide_read_channels` = Unreads, `show_mentions_only` = Mentions, `hide_read_channels_unless_starred` = Unreads with Starred on All; any other value or no key = All |
| D10 | Close | DMs and group DMs, "Close conversation", no confirmation, does not mark it read. The neighbour opens when the closed one was open, as after Leave |
| D11 | Closed DM returns | On a new message, an `im_open`/`mpim_open` or `*_created` event, when the server lists it as open, or when the user opens it. Unread state from before the close does not bring it back |
| D12 | Leave confirmation | As now: private channels confirm, public ones do not |
| D13 | Copy | Submenu "Copy": "Copy name" (`#name` for channels, the shown name for DMs), "Copy link" (`https://<team>/archives/<id>`). A toast confirms like the message's copy link |
| D14 | Mark as read | Existing item stays, only for unread conversations |

Everything smaller: decide yourself, nearest existing pattern in the same file.

## T1. Close a DM (core, api, store, demo). Model: opus

Files: `crates/slack-api/src/methods/channels.rs`, C/source.rs, C/sync/channels.rs (or a new file beside it),
C/sync/command.rs, C/sync/serve.rs, C/realtime.rs, C/sync/users.rs, C/sync/full.rs, C/sync/launch.rs, C/demo,
docs/reference/slack-web-api.md.

- `Client::conversations_close(channel)`: documented method `conversations.close`; `no_op`/`already_closed` are success.
- `Command::CloseConversation { channel }`: optimistic hide (the existing `hidden` set and `hidden_gen`), neighbour opens
  through the same helper as `leave`, server call, on failure unhide (only if nothing changed it since) and the toast
  "Couldn't close the conversation. Try again." through `write_failed`. Ignored for channels.
- The hidden set is persisted per workspace, so the cached start does not flash a closed DM and an old unread count
  (`merge` keeps unread DMs) does not bring it back.
- Handle `mpim_open` too, if the gateway types lack it. A message for a DM not in the model: after the triggered sync the row is there.
- Demo: close works; demo boot no longer lists it as open.

Tests (core `tests/core/close_dm.rs`): `closing_hides_the_row_and_calls_close`, `closing_the_open_dm_opens_the_neighbour`,
`a_refused_close_brings_the_row_back_with_a_toast`, `a_message_brings_a_closed_dm_back` (also mpim),
`a_message_during_the_close_wins_over_its_answer`, `a_closed_unread_dm_stays_closed_after_a_sync_and_a_restart`,
`opened_elsewhere_or_by_boot_returns`, `opening_it_here_returns_it`, `close_is_ignored_for_channels`. Api: request shape and `already_closed`.

## T2. Filters and row data (core)

Files: C/view_sidebar.rs, C/view.rs, C/model/view.rs, C/nav.rs, C/views/build.rs, C/sync/sections.rs (781 lines: new code in
new file C/sync/sidebar_filter.rs), C/sync/launch.rs, C/sync/full.rs, C/permalink.rs, C/notify_prefs.

- `enum Show { All, Unreads, Mentions }`; `SidebarLayout` gains `show: Show`, `section_show: BTreeMap<String, Show>`,
  `hide_muted: bool`. `SidebarSection` gains `show: Option<Show>` (own choice); the view exposes the sidebar's `show`, `hide_muted`, `sort`.
- One decision function: `out_of_sight(row state, selected, collapsed, show, hide_muted) -> bool`. `ChannelRow.collapsed_hidden`
  becomes `out_of_sight` (rename all uses) and is set from it for collapsed and filtered sections alike. Rows stay in
  `rows`, so Cmd+K, the badges and the Unreads view still see every conversation.
- `draws_unread` becomes the one shared unread test.
- Option+Up/Down and the neighbour after leave or close walk rows in sight.
- Commands `SetSidebarShow{show}`, `SetSectionShow{section, show: Option<Show>}`, `SetHideMuted{hide}`: change, store, publish. No server call.
  Deleting a section forgets its choice.
- Boot: D9.
- `channel_link(team_url, channel) -> String` beside `permalink`. The `ChannelBell` of any conversation available to the view
  synchronously without computing it per row on each publish (for example an `Arc` snapshot of the notify prefs with a method); the header uses the same source.

Tests (core `tests/core/sidebar_filter.rs`): `unreads_only_keeps_unread_mentions_and_the_open_one`, `mentions_only_counts_unread_dms`,
`a_section_choice_wins_and_same_as_sidebar_follows`, `hide_muted_keeps_a_muted_mention_and_the_open_one`,
`a_collapsed_section_also_filters`, `a_section_with_no_match_keeps_its_header`, `cmd_k_badge_and_unreads_view_ignore_filters`,
`option_arrows_skip_rows_out_of_sight`, `choices_survive_a_restart_per_workspace`,
`slacks_value_is_the_start_only_without_a_local_choice` (table of all values, unknown and missing), `no_choice_is_sent_to_the_server`,
`channel_link_shapes`.

## T3. Row menu (app)

Files: A/section_menus.rs, A/notify_menu.rs, A/message_actions.rs (shared copy helper).

Order: Mark as read (if unread) | Star, Move to | "Mute/Unmute channel|conversation" (`SetMuted`), "Notifications" submenu (the
very items of the header bell, one function builds both), "Copy" submenu | Leave (channels) or "Close conversation" (DMs).
Mute and Notifications are offered for the kinds the header bell offers them for. No separator without items around it.

Tests (app, `tests/row_menu.rs`): items per kind (public, private, DM, group DM, muted); mute and unmute from a row that is not open;
a notification level set for a row that is not open changes that one; copy name and link reach the clipboard hook; close removes the row and opens the neighbour.

## T4. Filter controls and motion (app)

Files: A/section_menus.rs, A/sidebar.rs (581 lines: split before 800), A/intake.rs, A/folds.rs, A/state.rs, app scenes, README.md,
docs/motion.md, docs/reference/slack-behaviour.md, docs/decisions.md.

- "Manage my sidebar" icon button (tooltip and accessible name) in the Home header with the same style, size and spacing as its neighbour; must fit
  the narrowest sidebar width with a long workspace name truncating. It shows an accent state while a filter or hide muted is on.
- Section header menu: "Filter" submenu, current one checked, "Same as sidebar" first with the sidebar's choice named.
- Rows filtered in or out ease through the existing row folds (`fold_flips`, `row_fold`), also in open sections. First load,
  workspace switch and Reduce Motion do not animate. Several rows leaving together fold as one.
- D7 hold: the app keeps the row drawn while the pointer is over the list or its menu is open; only for flips caused by row
  state, not when `show`, `hide_muted` or `collapsed` changed. A held row that matches again just stays. Workspace switch drops holds.
- Scroll position does not jump, keyboard focus on a leaving row moves as `keep_focus` does now.

States: all hidden, one row, many, long name, light and dark, loading (no fold), filter plus collapsed.

Tests (app `tests/sidebar_filter.rs`): `a_read_row_stays_under_the_pointer_and_folds_when_it_leaves`, `a_read_row_folds_at_once_without_the_pointer`,
`a_filter_choice_applies_at_once_with_the_pointer_there`, `the_open_conversation_stays_and_leaves_after_moving_on`,
`a_new_mention_folds_its_row_in`, `the_manage_menu_is_reachable_when_nothing_matches`, `no_fold_on_first_load`, `menu_open_holds_the_row`.
Snaps through the scenes harness: row menu (channel, DM), Manage menu, unreads only, section filter menu, dark one. 

## Close

Merge origin/main, review to A- or better, delete this file, decisions log lines (D1, D2, D7, D8), README, land by the contract, CI once.

- [x] T1
- [x] T2
- [x] T3
- [ ] T4
- [ ] Review
- [ ] Landed

## Live checks for Casper's sitting

- Real values of `sidebar_behavior` in `client.userBoot` prefs, and whether a section's own filter is on the server.
- `conversations.close` with the web session: `im_close`/`mpim_close` comes back, and a new message reopens the DM.

## Rulings

From the plan review. These win over the text above.

Close (T1):
- R1. Closing deselects as `Model::left` does, also when no neighbour exists or a pane view is open.
- R2. A pending-close set: a sync that runs while the close is in flight must not unhide it (`sync/full.rs` `open_dms`), and
  `hidden_gen` is bumped again on success. Only a newer message, or the user opening it, wins over a pending close.
- R3. The hidden record holds the conversation's latest ts at close. Counts or a boot with a newer latest ts unhide it (socket gap,
  restart). This is what D11 means by "unread from before".
- R4. Every change of the hidden set is persisted (`realtime.rs`, `realtime_messages.rs`, `sync/channels.rs`, `sync/full.rs`): one function changes and saves it.
- R5. A message for a DM not in the model: clear its sync throttle on close and use `sync_fresh`, so close, message, close, message within 3 minutes works.
- R6. The echo `im_close`/`mpim_close` of our own close is ignored when the DM was reopened since.
- R7. Hidden conversations do not count in `draws_unread` users: `top_items`, the Unreads view, badges (`views/build.rs`).
- R8. Opening a closed DM here calls the existing `conversations.open` path, so Slack lists it as open again.
- R9. Storage: the existing `prefs` table (`store/src/sections.rs`). No schema bump: that would reset the cache.
- R10. Flow tests go beside `core/tests/channels.rs` or `core/tests/realtime` (those have the fake Slack), as new files.

Filters (T2):
- R11. The one decision is made where mute is known (`model/view.rs`), not in `sidebar()`; adapt `core/tests/sections.rs` to it.
- R12. Section choices follow id changes like the collapsed state (fallback to real ids, `pending:` to real id). A stale entry of a deleted section is harmless: no cleanup.
- R13. D9 is per field: hiding muted does not drop Slack's `show`. The boot value is cached in `prefs` so a start does not flash All. `types/boot.rs` gets the field.
- R14. An unread DM without a badge (after Mark unread) matches Mentions, unless muted. A muted DM with new messages shows under hide muted, since those count as mentions.
- R15. No `Arc` snapshot: a synchronous `Core` accessor over `Model::bell`, called when a menu opens.

App (T3, T4):
- R16. Menus have one submenu level. "Notifications" holds the levels and the temporary mutes flat; one builder for the header bell and the row.
- R17. The row offers "Unmute" also when only temporarily muted, and it clears both kinds of mute.
- R18. The app stops calling `hidden_when_collapsed`; it uses the row's `out_of_sight` for collapsed and open sections.
- R19. The hold also covers the row that was open and no longer is, and unfiltered collapsed sections. `kept_row_motion.rs` and `section_motion.rs`: move the pointer away where they test the fold.
- R20. "Same as sidebar" has no dynamic label. "Sort" is not in the Manage menu (it is in every section menu).
- R21. Leave stays as D12: Slack confirms only for private channels. Not blocking: listed in the report.
- R22. Rows leaving together may fold per row or as a run, whichever `folds.rs` does today for a collapse, as long as they move together.
