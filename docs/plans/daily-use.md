# Plan: daily use

Goal: close the gaps with official Slack that Casper meets every day: search beyond messages, stars and Later that follow other clients, and app messages with their buttons and menus.

Branch: `feat/daily-use`, cut from main at c84c443. Task branches merge into it. Contract: CLAUDE.md, Workflow contract (stage mvp, no PRs, land on main).

## Progress

- [x] 1 live shapes: merged here. Files use `search.modules` (`module=files`). People stay on `edge_users_search`, one page, because the tool hides the profile key names.
- [x] 3a mockup: **approved by Casper as is, 2026-12-22**. Throwaway local branch `daily/mock-3a` (dc8319a), images in /private/tmp/claude-501/-Users-casperverswijvelt-Developer-rusty-slack--claude-worktrees-bridge-cse-01Weuj8SqkTBFEGMs43WcWBn/ed6c4dd9-3f6e-5b38-90b8-ff5eb3c1ec77/scratchpad/daily-use-3a. Its splits `file_row_with` and `channel_info` are the start of task 4.
- [x] 3b mockup: **approved by Casper as is, 2026-12-22**. Throwaway local branch `daily/mock-3b` (b6b7815), images in /private/tmp/claude-501/-Users-casperverswijvelt-Developer-rusty-slack--claude-worktrees-bridge-cse-01Weuj8SqkTBFEGMs43WcWBn/ed6c4dd9-3f6e-5b38-90b8-ff5eb3c1ec77/scratchpad/daily-use-3b. Disabled controls use opacity 0.5 there, not the shared 0.67.
- [x] 5 stars and Later: merged here, review A after round 2.
- [x] 8 live sitting code: merged here, review A after round 2. Never built or installed by an agent. The step list is in docs/live-testing.md, "The sitting with Casper". The sitting is agreed for 2026-12-22 and starts only with him.
- [ ] 6: `daily/t6` plus fix wave `daily/t6-fix` (6d572fb, 1091 tests and fast gate green). Round 1 B (3 majors, all fixed). Next: round 2, one verifier on `daily/t6..daily/t6-fix`, then merge here. Leftover: image block titles show raw emoji codes, one line with the `label` helper in rows/content.rs. Task 7 must land with it: until then a card with only actions draws empty.
- [ ] 2a: `daily/t2` (6925701, stacked on t6). Review A-. Minors to fix in the wave after 2b's review: the client keeps its own edge scope beside `Model.edge_scope` (take `scope_id` as a parameter like its sibling calls); `SEARCH_COUNT` repeats core's `SEARCH_PAGE`; people `total` is wrong when a user does not parse; the two people fixtures are unused, delete them.
- [ ] 2b: `daily/t2b` (5ba4487, stacked on t2, tests and fast gate green). Not reviewed yet.
- [ ] 4 (approved, after 2b's review). Long names use `ui/fit.rs` if overflow-lists is on main by then. 2b adds `Command::ReopenSearch`, which nothing sends yet: task 4 picks the trigger (Back after opening a result).
- [ ] 7 (approved, after 6 and task 4's theme split)
- [ ] 9

Also open:
- Rebase on main before task 4 when these are in: overflow-lists (search.rs, sidebar, views, ui/fit.rs), overflow-dialogs, small-window (window.rs, files.rs, attachments.rs), saved-motion, date-chip, rail-icons, platform-windows.
- When the search work lands, add to docs/decisions.md, in the my-decision-log format, a line that supersedes "Search goes through the documented search.messages only" (2026-12-19): Casper approved file, channel and people tabs through search.modules. `daily/t2` already added the line on the tabs. Update docs/review-later.md:64 (it still says no tabs).
- Unprobed: whether `from:`, `in:` and dates work in `search.modules` for files.
- `mrkdwn_unmatched_backtick_and_angle_linear` is timing dependent and failed once under load.
- Decision before the sitting: sign slack-live with the hardened runtime in scripts/install-live-tool, so an injected library cannot fake the approval. Untested. Doing it later costs another Keychain prompt.

Notes for a resuming agent: subagents only have git in their own worktree, so start each with `isolation: "worktree"` and have it cut its branch there. No pre-commit hook is installed in this checkout: run `scripts/gate fast` by hand before each commit, with `~/.cargo/bin` on PATH.

## Scope

In: the tasks below, plus small fixes in the code they touch.

Out: sending a press from a normal app message (follow-up plan after the live sitting, see task 9), scheduled messages (#70), auto-update (#59), huddles, canvases, lists, Slack AI, app modals (`views.*`), Windows and Linux runs (own branches), lowering the memory cap (waits for Casper's readings on beta 2).

## Rulings and defaults

- Casper approved this phase on 2026-12-22 ("Ship the plan"): search tabs for files, people and channels; live stars and Later; clickable buttons and menus in app messages.
- Search tabs: Messages, Files, Channels, People. Each keeps its own rows, page and error while the search is open, and loads when first opened. This supersedes the 2026-12-19 line in docs/decisions.md ("no file, channel or people tabs"); task 2a commits the new line.
- Modifiers (`from:`, `in:`, dates) apply to Messages and Files. Channels and People use the plain words only.
- Channel result: a row click opens a channel you are in. One you are not in has a Join button and a row click does nothing, because joining is visible to others.
- File result: behaves as in the Files view (download, then Open and Show in Finder).
- Person result: opens the profile, anchored to the row. Its Message button starts the DM.
- Channels filter the cached and listed channels locally, no server search. Known gap: channels past the first 2,000 listed.
- An unconfirmed event shape is never used as data. Every `star_*` and `saved_*` event only triggers a reread of the list.
- `blocks.actions` is an undocumented web call, and a press can change something in another system. The app sends a press only for buttons of an app's ephemeral message (#91). In other messages links work and every other control draws disabled with a tooltip ("Not supported yet. Open in Slack to use it."). Sending there is built once a payload is confirmed live with Casper present.
- Small details not listed: the implementer takes a default and lists it in the report. Stop only for a product decision.

## Tasks

### 1. Live shapes for search (read only)
- How: the installed `slack-live` only, reads only. Read docs/live-testing.md first. No rebuild. If it prompts or fails on the Keychain, stop and report.
- Probe `search.modules` with `module=files` and `module=people`. docs/reference/slack-web-api.md:261 names `search.modules.people`, which the tool does not allow, so that stays unprobed.
- Output: `docs/reference/search-modules.md` with working params, field names and types, and paging fields, no values. Hand-made fixtures with fake values in the recorded shape.
- Fallbacks when it does not answer, marked "unprobed": Files use `search.files`, People use the existing `edge_users_search`.

### 2a. Search API, source and demo (after 1 and 6) · Model: opus
- Files: `slack-api/src/{client,types}.rs`, `core/src/source.rs`, `core/src/source/{client,session}.rs`, `core/src/demo/{search,source}.rs`, `core/src/demo/slack/mod.rs`, docs/decisions.md.
- Interfaces: `search_files(query, page) -> FilePage`, `search_people(query, page) -> PeoplePage` on the client and the `Source` trait.
- Tests: parsing on task 1's fixtures; request params and an error answer through the mock server.
- Demo returns files and people for the demo queries.

### 2b. Per-tab search state (after 2a) · Model: opus
- Files: `core/src/{search_state,search_ui}.rs`, `core/src/sync/{command,serve,files}.rs`, `core/src/model/view.rs`.
- Interfaces: `enum SearchTab { Messages, Files, Channels, People }`; `Command::Search { query, tab, page }`; `SearchView { query, tab, tabs }` with status, total, has_more, page and rows per tab; rows reuse `FileItem`, `BrowserRow`, `PersonRow`. `DownloadViewFile` also finds a file in the search results.
- Tests: `each_tab_keeps_its_own_page_and_error`; `a_late_answer_for_an_old_query_is_dropped_on_every_tab`; `switching_tab_loads_once`; `modifiers_are_stripped_for_channels_and_people`; `a_failed_page_keeps_loaded_rows`; `a_search_result_file_downloads`.
- Acceptance: message search behaves as before.

### 3a. Mockup: search tabs. 3b. Mockup: app message controls
- Two separate mockups, so one approval does not hold up the other.
- How: throwaway branches on the real app with demo data, headless snaps, dark and light, the current look beside the new one.
- 3a: tab bar with counts, one result page per tab, an unjoined channel, empty, loading, error.
- 3b: link button, default, primary and danger buttons, a select and an overflow menu, all disabled except the link; long labels wrapping; one alert-like message.
- List every size that is a guess rather than measured from official Slack.
- The report gives image paths. The feature session shows them to Casper. Task 4 waits for 3a, task 7 for 3b.

### 4. Search tabs UI (after 2b and Casper's OK on 3a)
- Files: `app/src/ui/{search,profile,channel_browser,add_people}.rs`, `ui/views/files.rs`. First commit: move the shared row views out for reuse, no change in look. `theme.rs` is at its 800-line limit: split it in its own commit before adding tokens (task 7 depends on that split).
- User goal: find a file, channel or person from the same field as messages. States: empty, loading, error with retry, long names, scrolled, next page. Tab content switches instantly; the underline fades over `Motion::SHORT`.
- Tests: one flow test: search, open each tab, open a result, come back to the same tab.
- Acceptance: a scripted snap check against the approved mockup's numbers.

### 5. Stars and Later follow other clients (#77) · Model: opus
- Files: `slack-api/src/gateway/events.rs`, `core/src/realtime.rs`, `core/src/sync/{sections,later,serve,full,mod}.rs`.
- Interfaces: `Event::StarsChanged` and `Event::SavedChanged`, carrying no data.
- Behaviour: such an event, and every reconnect after the first, rereads the list. Triggers within 2 s join into one read, and there is at most one reread a minute with a trailing one, so a flapping connection cannot storm the API. A reread that crossed our own write is dropped, marked dirty, and run again once the write settles.
- Tests: `star_event_rereads_once_per_burst`; `saved_event_only_triggers_a_reread` (a partial event keeps the reminder); `reconnect_rereads_stars_and_saved`; `first_connect_does_not_read_twice`; `crossed_reread_runs_again_after_the_write`; `rereads_are_limited_with_a_trailing_one`. Update the existing `later` event tests.
- Event names stay unconfirmed live, so #29 stays open; #77 closes on the reconnect path.

### 6. Interactive blocks: parse, store, rows (after 5) · Model: opus
- Files: `slack-api/src/types.rs`, `slack-api/src/types/{blocks,attachments}.rs`, `store/src/{content,schema,records,lib}.rs`, `core/src/rows/content.rs`, `core/src/sync/{content_records,users}.rs`, `core/src/demo/links.rs`.
- Interfaces: `Block::Actions { block_id, elements }`; section accessories beyond images; `enum Element { Button { action_id, text, value, url, style, confirm }, StaticSelect { action_id, placeholder, options, initial, confirm }, Overflow { action_id, options (each with an optional url), confirm }, Unsupported { label } }`. The message keeps `bot_id` and `app_id`.
- Rules: only `https`, `http` and `mailto` links are live. URLs go through `drop_token` before storage. A button `value` can hold an app's own secret: store it, redact it in `Debug`, never log it, and correct the comment at store/src/content.rs:3. Only text-bearing blocks replace the message body, so `rich_text` plus `actions` keeps its text. Date, user and channel pickers and legacy attachment actions become `Unsupported`.
- Tests: `actions_block_round_trips_through_the_store`; `rich_text_with_actions_keeps_the_body`; `message_with_only_actions_shows_fallback_text` (extended); `link_button_carries_its_target`; `unsafe_link_scheme_is_refused`; `unknown_element_keeps_a_label`; `debug_never_prints_a_value`.
- Demo: one alert-like message in a demo channel.

### 7. Interactive blocks UI (after 6, task 4's theme split, and Casper's OK on 3b)
- Files: `app/src/ui/{blocks,attachments}.rs`, existing menu and button components, the clickable wrapper with `None` for disabled controls.
- User goal: read an alert in full and follow its links without opening official Slack. States: link hover, disabled with tooltip, long labels wrapping to a second row, an updated message replacing its controls.
- Tests: one: a link button opens through the recording opener, a disabled one does nothing.
- Acceptance: a scripted snap check against the approved mockup's numbers.

### 8. Prepare the live sitting (code only) · Model: opus
- Goal: one tool rebuild and one Keychain prompt cover everything that waits for Casper.
- Files: `tools/slack-live/src/`, docs/live-testing.md.
- Add: `stars.list` to the reads; `drafts.*` for a scheduled self-DM message (#70); self-DM writes during a gateway recording (#29, #72); one `blocks.actions` press on a single message that Casper names and confirms on the spot, never picked by an agent.
- Research first what the web client sends for `drafts.*` and `blocks.actions` from public sources, and record it as unconfirmed in docs/reference/.
- Tests: the policy refuses everything outside the self-DM and a press without the confirmation.
- Never build, install or run it. The doc gets a step list for the sitting.

### 9. Close
- README: move what landed from Coming to Features. "Buttons and menus in app messages send" stays under Coming, with an issue filed for it.
- docs/decisions.md: one line on app message controls (links live, sending waits for a confirmed payload).
- Close #77. Closing review over the branch (it touches sync and data), land per the contract, delete this file.

## Order

1, 3a, 3b, 5 and 8 start first. 6 follows 5. 2a follows 1 and 6, then 2b. 4 and 7 follow their approvals. 9 last. A task that waits for Casper does not hold up the others: if only 4 and 7 are left, report and end.

## Look checks

Headless snaps for all of it. Casper judges the tab underline live at phase close.
