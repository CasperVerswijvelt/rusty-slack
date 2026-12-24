# Search controls

User goal: on the results page, order what was found and narrow it by person, place, date and content without typing modifiers.

Deleted at plan close. Never reaches main.

## Scope

In: sort (Messages, Files); chips From, In, Date, Has (Messages, Files where they apply); "Only my channels" (Channels tab); clear all; narrow and empty states; demo support.

Out (listed in the final report): file type filter (`type:` is not documented, `search.files` has no type parameter), "Only my channels" and "Exclude automations" on messages (no documented syntax, filtering pages locally would break totals and paging), filters on People, more than one person or place per chip pick, people search through a new API, the search panel, canvases, workflows, AI.

## Verified facts (go to docs/reference/search-filters.md with sources)

- `search.messages` and `search.files` (docs.slack.dev/reference/methods/...): `sort` = `score` (default) or `timestamp`; `sort_dir` = `desc` (default) or `asc`; `count` max 100; `page` max 100.
- Help article 202528808 documents `from:@name`, `in:#channel`, `before:`, `after:`, `on:`, `during:`, `has:pin`, `has::emoji:`, `is:saved`, `is:thread`, `with:`, `-in:`, `-from:`, quotes, `rep*`. The API page adds `in:<@U>`, `from:<@U>`.
- Not documented, so guesses: `has:link`, `has:file`, `has:reaction`, date format YYYY-MM-DD, `before:`/`after:` excluding their own day, a repeated modifier meaning OR, the desktop sort names and date presets.
- Unprobed: `sort` on the web-only `search.modules`.

## Design

One source of truth: the query text. Chips are read from the parsed query; a chip change edits only that modifier's tokens in the raw text, everything else stays byte for byte. Sort and "Only my channels" are not query syntax and live beside the query in the search state.

Sort: `SearchSort { Relevant, Newest, Oldest }`, labels "Most relevant", "Newest", "Oldest". Messages send score/desc, timestamp/desc, timestamp/asc. Files: Relevant stays on `search.modules` as today; Newest and Oldest use the documented `search.files`, because an ignored unprobed sort would show a false order.

A search is identified by (query, sort, only mine). Changing any starts a new `search_seq`, clears the affected tabs, and gives the list a new id, so it starts at the top. A late answer of the old sort is dropped by the existing seq guard.

## Tasks

### 0. Split full files (own commit, no behaviour change)
`crates/core/src/sync/command.rs` (798), `sync/serve.rs` (790), `search_state.rs` (768), `search_menu.rs` (792 only if touched), `core/tests/search_tabs.rs` (779). Move cohesive blocks (the search commands' handling, search row building) to new modules so each touched file has 60+ lines of room. Public paths unchanged. Acceptance: existing tests pass unedited except for moves.

### 1. Sort, API to view data
Files: slack-api `client.rs`, `types/search.rs`, fixtures; core `source.rs`, `search_state*`, command and serve modules, `demo/search.rs`, `demo/slack/mod.rs`.
Interfaces: `search_messages(query, page, count, sort: SearchSort)`; `search_files_sorted(query, page, count, sort)` (`search.files`, form params as documented, returns `FilePage`); `Command::Search` gains `sort`; `SearchState.sort`.
Tests:
- api `search_messages_sends_sort`: each sort gives the documented pair.
- api `search_files_sends_sort_and_reads_page`: params, files, has_more from paging, against a fixture in the documented shape.
- core `sort_change_refetches_from_page_one_and_drops_the_old_answer`: the old sort's late answer changes nothing, page 1 and later pages use the new sort.
- core `sort_change_reloads_the_other_tab_on_visit`.
- core `files_relevant_uses_modules_newest_uses_search_files`.
- demo `demo_sorts`: newest and oldest are reverse orders; relevant ranks by hits, then newest, so it differs visibly from newest.

### 2. Filters in core
New `crates/core/src/search_filters.rs` (Rune free), using the existing parser in `search.rs` (token spans added there).
- `chips(query, tab, users, convs, today) -> Vec<FilterChip { kind, label, value: Option<String>, active }>`; kinds From, In, Date, Has on Messages; From, In, Date on Files; none on People; Only my channels toggle on Channels.
- `set_filter(query, FilterEdit) -> String` with edits `Pick(kind, token)` (replaces the positive tokens of that kind at the place of the first, else appends), `Remove(kind, token)`, `Clear(kind)`, `ClearAll`, `Date(DateChoice)`, `ToggleHas(HasKind)`.
- `DateChoice { Any, Today, Yesterday, LastDays(7|30|90|365), On(d), Before(d), After(d) }`; last N days is `after:` the day before the first included day, matching the parser's exclusive `after:`. The Date chip owns `on:`, `before:`, `after:`, `during:`.
- `people_options(text)` and `place_options(text)`: candidates with id, name, avatar or prefix, and checked state. Reuse `match_people` and `jump_results`; no second matcher. People: known users plus the lookup the @ picker or add people already uses; "Me" first (writes the own name). Places: joined channels, private channels and DMs; no group DMs (no documented form).
- The token written is the same one the search panel's completion writes; when that name would resolve to another id, write `<@U...>`. The chip always shows the name.
- Negated tokens (`-from:`, `-in:`) are never changed by a chip pick; the chip shows "Not Ana" when only negated ones exist, and Clear removes them with the rest. Quoted text is never read as a filter. A half typed `from:` with no value is kept and shows no value.
- Typed values the app cannot resolve show as typed. Two typed values show "Ana, Ben"; more "Ana +2".
- Only my channels: `SearchState.only_mine`, filters the local Channels tab by membership we hold.
Tests (table driven): `chips_show_typed_modifiers` (quotes, negation, two values, unresolved name, name with a space, each date form); `edits_keep_every_other_byte` (words, quotes, double spaces, other modifiers, negations); `pick_replaces_and_remove_drops_one`; `date_choices_round_trip` (choice to query to chip label, over a month and year edge); `ambiguous_name_writes_the_id`; `has_toggles`; `only_mine_filters_channels`; `edit_then_parse_gives_the_same_api_query_as_typed`.

### 3. The controls
New `crates/app/src/ui/search_controls.rs` (split pickers out when large); `search_results.rs`, `search.rs`, `state.rs`.
- Under the tabs: a row of chips on the left, "Sort: Most relevant" at the right. Rest chip: outline, label, chevron. Set chip: filled accent tint, "From: Ana", with an x that clears it. "Clear filters" text button after the chips when any is set. The row wraps in a narrow window; long values truncate with an ellipsis. Theme colours only, sizes from the existing search page tokens.
- Click opens: Sort and Has the existing `Menu` with checks (Has stays open or reopens per the menu's own rule); From and In a popover with the shared search box and `pick_list` rows (field focused, arrows and Enter work, checked row removes); Date a menu of presets plus "On...", "Before...", "After..." that open the `rune_kit::DatePicker` as `day_jump.rs` does.
- Esc closes the picker first, then the results as today. One picker open at a time. A tab, query or team change closes it.
- A chip change edits the field's current text (the ran query when the field is empty), puts the result in the field, and runs it on the current tab at page 1. So an unsent draft runs with it, nothing is lost. Chip and sort changes do not add to recent searches.
- Nothing left after clearing: no request, the page stays with "Type a word or pick a filter to search."
- No results with filters set: the existing text, plus "Try removing a filter." and a "Clear filters" button.
- While loading after a change the controls stay in place and usable; the list shows the page's existing loading state. Motion: menus and popovers use their existing open and close; the content swap uses what tabs use now; chips change without new motion.
- Accessible names: "From filter, Ana"; the x is "Clear From filter".
Tests (headless Runtime, `crates/app/tests/search_controls.rs`): `picking_a_person_updates_the_field_and_searches`; `typed_modifier_shows_on_its_chip_and_clears`; `chip_change_keeps_an_unsent_draft`; `sort_change_sends_the_sort_and_scrolls_to_the_top`; `escape_closes_the_picker_then_the_results`; `clear_filters_from_the_empty_state`; `clearing_everything_sends_nothing`.
Snaps, light and dark: at rest, picker open (From, and the date calendar), filters set, narrow (about 700 px), no results with filters.

### 4. Close
`docs/reference/search-filters.md`, `docs/decisions.md` (one line: sort and filters, `search.files` for dated orders), README features, live checks in `docs/live-testing.md`, defaults in `docs/review-later.md` if that is where the repo keeps them. Delete this file. Land.

## Rulings after plan review (these win over the task text above)

Core and API
- `SearchSort` lives in slack-api, re-exported by core. The source trait gets a defaulted `search_sorted`, so the test doubles stay as they are. Real sources to change: `source/client.rs`, `source/session.rs`.
- `Command::Search` stays as is and stays the only one remembered in recent searches. New `Command::RefineSearch { query, sort }` (not remembered) and `Command::SearchOnlyMine(bool)`.
- `search.files` answers `files.matches` and `files.paging`: its own reader into `FilePage`. Drop the share lists so rows look the same in every order. It is unprobed (not on the `slack-live` allowlist, do not rebuild that tool): say so in the docs.
- `begin()` replaces the whole `SearchState`: carry the sort over to a new query; a sort change resets Messages and Files only, Channels and People stay loaded. Closing results resets the sort. Back (`reopen`) restores rows and their sort together.
- `only_mine` is a local filter: no new seq, no request. It joins the cached rows key and the count.
- Blank query (all cleared): a blank state in core that drops pending requests and rows, allows tab switches, sends nothing.
- Chips are computed in core from the query that ran, as part of `SearchView`.
- Token form for ids is `from:@U1` (what the completion writes through `Users::search_name`), never `<@U1>`. A picked person who is only cached is loaded into the model before the token is built, so it always resolves to that person.
- People options are a command (`ViewState` holds no user records) over cached users, own variant of `match_people` behaviour without dropping you. Blank text lists Me, then recent DM people. No edge search, no bots (typed `from:botname` keeps working).
- Typed `from:me` shows "Me", text untouched.
- `after:` plus `before:` shows a range with both ends inside it ("17 Dec to 20 Dec"). A preset name only when the date matches it exactly today, else "After 17 Dec". Last 7 days includes today (`after:` today minus 7).
- Removing a token removes one adjacent space. With an unclosed quote, insert the new token before the open quoted part, so it is not swallowed.
- `FilterEdit` has no `Remove` except for typed double values; a checked row in a picker clears. Several typed values show joined, truncated by the UI.
- Presets: Any time, Today, Yesterday, Last 7 days, Last 30 days, Last 3 months, plus On, Before, After.
- Demo relevance: hit count then newest, applied in `search()`, not `matching()`.
- Splits: only a file this work grows, and always before it passes 800 lines. New logic goes in new modules. `sync/serve.rs` and `sync/command.rs`: split first in their own commit. New tests go in new test files.

App
- Blur by a press outside must keep the draft in the field; Esc still restores the page's query (`search_menu_focus.rs` pins that). Without this the draft is gone before a chip is pressed.
- List id and `Paging` reset on every sort, filter or only-mine change (id = team, query, sort, only mine).
- Menus close on each press (`menu.rs`): Has closes after a toggle. That is accepted.
- Calendar: reuse only the kit helpers of `day_jump.rs`, not its command or its channel limits.
- Picker search box: `emoji_picker::search_box`. Register the pickers in `overlay_open` and `modal_kinds` (`commands.rs`).
- Has chip appears on Files only when set, so results are never narrowed invisibly.
- Clear filters resets Only my channels only on the Channels tab.

Extra tests
- Core: `append_after_an_unclosed_quote`; `page_two_loads_after_a_sort_change`; `new_query_keeps_the_sort`; `back_restores_rows_and_sort`; `clearing_everything_drops_the_late_answer`; `picking_a_cached_person_sends_their_id`; `picking_one_of_two_same_names_sends_the_right_id`; `refine_adds_no_recent_search`; `sort_change_keeps_channels_and_people`; `sort_change_after_a_failed_page_and_during_page_two`; `only_mine_rebuilds_rows_and_count`.
- App: `draft_survives_a_press_outside_but_escape_restores`; `list_end_loads_page_two_after_a_sort_change`.

## Defaults taken

1. Sort is shared by Messages and Files, kept while results are open, back to Most relevant when they close.
2. One person or place per chip; picking another replaces it (OR for repeats is undocumented).
3. Date presets: Any time, Today, Yesterday, Last 7 days, Last 30 days, Last 3 months, Last 12 months.
4. Has offers Link, File, Reaction, Pin, "In a thread" (`is:thread`). `is:saved` only if the parser already passes it through.
5. Has is not shown on Files.
6. "Oldest" is offered, the API supports it.
7. Small details not listed: follow the nearest existing pattern and list it in the report.
