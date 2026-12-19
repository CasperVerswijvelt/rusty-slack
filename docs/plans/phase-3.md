# Phase 3: search, workspaces, presence, typing, Windows and Linux

Branch `feat/phase-3` (worktree `/Users/casper.verswijvelt/rusty-slack-p3`), cut from main b8964c7. Casper is away: every open choice takes a default, listed below and copied to `docs/review-later.md` "## Phase 3 defaults" at close. Nothing waits on him.

## Scope

In:
- Search: title-bar search field, Cmd+F (prefilled `in:#channel`), Cmd+G, modifiers `in:`, `from:`, `before:`, `after:`, `on:`, `during:`, `has:`, `is:thread`, `-` exclusion, quotes; results view; a result jumps to the message in context (thread replies open the thread).
- Multiple workspaces: rail tiles, switching (click, Cmd+1..9, Ctrl+Tab, Ctrl+Shift+Tab), add a workspace (sign-in helper), sign out, one Core (and gateway) per workspace, unread dot and mention badge per tile, notifications from all workspaces (click switches workspace).
- Presence: active and away dots through gateway `presence_sub` and `presence_change` (both forms).
- Typing: receive `user_typing` and show Slack's line; send our own throttled `typing` frames.
- Windows and Linux: build and test; keyring backends (Windows Credential Manager, Linux Secret Service) behind `SessionStore`, same session format; sign-in helper builds there; CI jobs on windows-latest and ubuntu-latest; `docs/platforms.md` lists what is unverified.
- Issues fixed here: #14 (mute), #11 (im_created, mpim_joined, im_close), #4 (mrkdwn scan), #1 (self-mention highlight), #6 (sign-in error text), #5 (history race, since T6 rewrites history loading).
- Demo: a second demo workspace and every phase 3 feature (search, presence, typing, muted channel, two tiles).

Out (stay filed or new issues at close): `search.modules` (files, channels, people tabs), search autocomplete beyond modifier hints, presence on message avatars (Slack shows none), #2, #3, #8, #10, #12, #15, #16, #17, #18.

## Hard rules for every task

- Secrets only in the platform store and memory. Never in logs, errors, fixtures, SQLite.
- Tests never hit the network. Agents never write to Casper's workspace (no typing frames, searches, sign-ins with his session) and never run the Keychain probe or `slack-probe`.
- Headless only: no windows, no real notifications. Never run the sign-in helper.
- Each worktree builds with its own target dir: `export CARGO_TARGET_DIR=<worktree>/target` in every cargo command. Heavy runs go through `~/dotfiles/claude/tools/heavy-slot` (exit 75: rerun the same command).
- Tasks touching `crates/app` run one after another. Logic in `slack-core`, Rune only in `crates/app`, motion tokens only in `ui/motion.rs`.

## Waves

Plan review split the big tasks (answers below override the task text):
- Platform track, beside everything else: T2a (keyring targets) then T2b (CI rounds).
- W1, in parallel, own worktrees: T1, T3 (and T2a).
- W2, core, in sequence: T4a, T4b, T5a, T5b, T6a, T6b.
- W3, app, in sequence: T7a, T7b, T7c, T8, T9, T10.
- W4: T11 docs, closing review (correctness and architecture), land.

## Plan review answers (override the task text)

All:
- New core state goes in new modules (`presence.rs`, `typing.rs`, `search_state.rs`), keeping `sync.rs` and `model.rs` edits small.
- Demo and tests use a recording `GatewaySender`; `Command::Typing` and `Command::Search` never reach the network in demo or snap runs.
- App tasks (T7a to T10) run the scroll bench before merging: `cargo test --release -p rusty-slack --test scroll_bench -- --ignored --nocapture` through heavy-slot; p95 within 10% of #firehose and under 8.3 ms.
T1:
- `connect()` creates the outgoing channel; `live()` drains stale frames on each new connection before its loop. One per-connection id counter for pings and frames.
- `slack_api::Presence` is `Copy`. `presence_change` takes `user` or `users`. Unknown presence values drop the event.
- `muted_channels`: comma split, trimmed, empties dropped; `all_notifications_prefs` parse failure gives empty.
- Adds `Team.icon: Option<String>` (`image_132`, else `image_68`, lenient) and `Client::history_range(channel, oldest: Option<&str>, latest: Option<&str>, inclusive: bool, limit) -> Result<History>` with fixtures. Fixtures hand-written with `U1`, `C1` placeholders.
T2a: keep the name `KeychainStore`, doc comment only. Keyring features move into target tables. Guard: `compile_error!` for any OS other than macOS, Windows, Linux, plus an `#[ignore]` round-trip test against the real store that nobody runs in agent or CI runs. Download quarantine and other macOS bits stay `cfg(target_os = "macos")`.
T2b: trigger CI by adding `feat/phase-3-ci` to `on.push.branches` on the CI branch (and `workflow_dispatch` for later), push, poll `gh run list`/`gh run view`. Skip GPU or display tests with `RUSTY_SLACK_SKIP_GPU=1` through one helper in `crates/app/tests` (early return). At the end delete the remote CI branch and remove `feat/phase-3-ci` from the trigger again on the merged version.
T3: row code is `crates/core/src/rows.rs` and `view.rs`. `NameLookup` gains `fn me(&self) -> Option<&str>`; `Span::UserMention` gains `is_self: bool`; broadcast mentions keep their span kind and style. `from:"Ann Lee"` takes a quoted value. `Has` values known locally: link, file, reaction, pin. Only `in:` and `from:` negate; `-before:` stays a word. `before:`/`after:` exclusive, `on:` the whole day in the core `Tz`; `during:<month>` without a year is the latest past one. The linear test compares 100k against 25k (at most 8x), no wall-time bound.
T4a (launch, sign-out, badges, settings, `rail_target`) and T4b (second demo workspace, `Source::Demo { live, workspace }`):
- `Core::launch_team(data_dir, team: String, sessions: impl SessionStore + Clone + Send + 'static, tz)` loads its own secret on its thread (Keychain never on the main thread). `Core::launch_all` reads `team_ids()` and starts one per team. A team without a secret ends in `Status::NoSession`; the app drops it when another workspace exists.
- The core thread keeps its store; `SignOut` drops the SQLite handle, deletes `cache-<team>.sqlite` plus `-wal`/`-shm` (errors ignored), then `delete(team)`.
- `Status::SignedOut` from an auth failure in one of several workspaces does not show the global sign-in screen: the tile shows signed out (dimmed), its menu offers "Sign in again" (the add flow) and Sign out.
- `rail_badge` reads `conv.muted` (false until T5b). `Notification.team_id` from the core's configured team. `rail_target`: `Number` is 1-based, `count == 0` gives None, `Next`/`Prev` with one workspace give None.
- Media disk cache stays shared (`<data dir>/media`, hashed names).
T5a (presence, typing, the `Realtime` sender) and T5b (mute #14, DM events #11):
- `Realtime::gateway` clones the sender; `Ctx` keeps `Mutex<Option<GatewaySender>>`. Throttle uses `tokio::time::Instant`. Typing expiry spawns a publish timer, as `went_offline`. `ViewState.typing: Vec<TypingEntry>`, `typing_line` formats from it. Subscription: self plus IM peers (no group DM members). T5a adds `ViewState.self_avatar: Option<MediaKey>`.
- `ImCreated`/`MpimJoined` trigger a sync (no `conversations.info`). `ImClose` adds to a model `hidden` set, cleared by `ImCreated` or a new message.
- Muted DMs do not notify either.
T6a (search state, command, rows, demo search) and T6b (jump window, newer paging, #5):
- Trait change: `SlackSource::history_range(channel, oldest, latest, inclusive, limit)` replaces the narrower method where it fits.
- Search rows: strip markers, parse mrkdwn, map highlight ranges onto spans by plain-text offset.
- Jump to a conversation not in the sidebar opens it through the `OpenChannel` path. A jumped window stays in the model only, never written as the cached latest page. `Model.history_gen` per channel, bumped on open, refresh and jump; stale responses dropped. `ViewedLatest` is ignored while the channel has newer pages.
T7a (State to `workspaces: Vec<Workspace>` with one workspace, no UI change, tests green), T7b (rail tiles, switching, add, menu, sign out, `check-snap` updated for two tiles), T7c (notifications from all workspaces with team id on click, #6):
- Decoded image cache keyed by team id plus media key. `rail::view(tiles: &[TileData], active, t)`, `TileData` built in `mod.rs`. New rail constants beside the existing ones. "+" directly under the last tile, then Home and the rest. Menu: small popover in `workspace_menu.rs`, fade-out SHORT; sign-out confirm reuses the delete-confirm modal pattern. `begin_modal` adapts to many cores. Ctrl+Tab handled in `global_keys`, tested by key events. `active_team` restored only when that core exists, else the first. Add flow reuses the sign-in launch in `signin.rs` and a new `State::add_session`.
T8: rail self avatar uses `self_avatar`. Away ring 1.5 px stroke. Typing line row always reserved (channel 19.5 px, thread 18.75 px, one line box) (no layout shift), opacity fade. Muted dim applies to text only. #1 other-user mention tint: the link colour at 15% alpha. Presence colour: the measured `presence_active` already in `theme.rs`.
T9: the title bar exists (`TITLE_BAR_H` 32, `titlebar(false)`, key "title-bar" in `ui/mod.rs`); the field goes in it. Search row rendering in `search.rs` reusing the span renderer (`pub(super)` if needed). Error copy "Couldn't search. Try again.", empty "No results". Esc: dropdown open closes it; field with text clears it; results open and field unfocused closes the results. If it runs long, the people and channel suggestions move to T10.
T10: `Motion::HIGHLIGHT_HOLD` in `motion.rs` documented as a hold (as `SNAP_SETTLE`) and in `docs/motion.md`; the fade uses the Rune animation path with a delay. Scroll to the row index, centre with an estimated height, correct after layout (riskiest item). Appending newer rows below does not shift the view.
T11: `decisions.md` also supersedes "MVP scope: one workspace" and logs outgoing gateway frames (presence_sub, typing) and local-only sign-out. "## Phase 3 live check" covers search, jump, two workspaces with real sign-in, presence, typing both ways, muted channel, and Windows and Linux smoke runs.

Each task: its own branch `p3/<task>` from the current `feat/phase-3`, commits there, task review, fix wave, then the last implementer merges it into `feat/phase-3` (`git -C /Users/casper.verswijvelt/rusty-slack-p3 merge --no-ff p3/<task>`, fast gate green after the merge). App tasks get a critique round (fresh reviewer compares demo snaps against `reference-shots/` and `docs/reference/slack-ui.md`) before the task review.

## Tasks

### [x] T1 slack-api: gateway frames, new events, search, mute prefs
Model: opus
Files: `crates/slack-api/src/gateway.rs`, `gateway/events.rs`, `client.rs`, `types.rs`, `tests/gateway.rs`, `tests/client.rs`, new fixtures `search_messages.json`, `user_boot_prefs.json`.
Interfaces:
- `pub enum OutFrame { PresenceSub { ids: Vec<String> }, PresenceQuery { ids: Vec<String> }, Typing { channel: String, thread_ts: Option<String> } }`; serialized with the gateway's incrementing `id`, `thread_ts` only when set.
- `#[derive(Clone)] pub struct GatewaySender`; `fn send(&self, f: OutFrame) -> bool` (false when the gateway is gone). `Gateway::sender(&self) -> GatewaySender`. `live()` gets a select arm that writes queued frames; frames queued while disconnected are dropped (core resends presence_sub on `Connected`).
- `Event` gains `PresenceChange { users: Vec<String>, presence: Presence }` (single `user` form folded into `users`), `ManualPresenceChange { presence }`, `UserTyping { channel, user, thread_ts: Option<String> }`, `PrefChange { name: String, value: serde_json::Value }`, `ImCreated { channel: String, user: Option<String> }`, `MpimJoined { channel: String }`, `ImClose { channel: String }`. `pub enum Presence { Active, Away }`.
- `Client::search_messages(&self, query: &str, page: u32, count: u32) -> Result<SearchPage>`: GET `search.messages`, `sort=score`, `sort_dir=desc`, `highlight=true`. `SearchPage { total: u32, page: u32, pages: u32, matches: Vec<SearchMatch> }`, `SearchMatch { ts, channel_id, channel_name: Option<String>, is_im: bool, is_mpim: bool, user: Option<String>, username: Option<String>, text: String, thread_ts: Option<String> }` (`thread_ts` from the permalink's `thread_ts` query param). Text keeps the U+E000/U+E001 markers.
- `UserBoot` gains `muted: Vec<String>`, parsed leniently from `self.prefs.muted_channels` (comma list) and `self.prefs.all_notifications_prefs` (JSON string, `channels.<id>.muted == true`); either may be absent.
Tests (`tests/gateway.rs`): `presence_change_single_and_batched_forms`, `manual_presence_change_parsed`, `user_typing_parsed_with_optional_thread`, `im_created_mpim_joined_im_close_parsed`, `pref_change_parsed`, `sender_writes_presence_sub_and_typing_frames` (local ws server sees the JSON), `sender_after_shutdown_returns_false`. (`tests/client.rs`): `search_messages_parses_matches_and_paging`, `search_messages_thread_ts_from_permalink`, `search_messages_sends_query_and_highlight`, `user_boot_reads_muted_channels_both_forms`.
Acceptance: tests green, fixtures hold no real tokens, ids or names.

### [x] T2 Windows and Linux: keyring backends, helper, CI
T2a done (keyring targets, guard, helper on Linux, `docs/platforms.md`); T2b done (CI green on macOS, Windows, Linux).
Model: opus
Files: `crates/auth/Cargo.toml`, `crates/auth/src/keychain.rs` (name stays; doc comment says platform store), workspace `Cargo.toml` if needed, `crates/app/Cargo.toml` only for target cfgs, `crates/core/src/media/download.rs` only if it fails to build, `.github/workflows/ci.yml`, `scripts/gate` (portable bash), new `docs/platforms.md`.
Interfaces: `SessionStore` unchanged; `keyring` features per target (`apple-native` on macOS, `windows-native` on Windows, `sync-secret-service` plus a crypto feature on Linux) through target tables. Same service `rusty-slack`, account team id, secret JSON. No in-memory mock backend may be selected on any target (a compile-time check or test asserts the backend).
CI: keep the macOS job; add `windows-latest` and `ubuntu-latest` jobs that install the toolchain, Linux system packages (webkit2gtk 4.1, gtk3, dbus, xkbcommon, etc. as Rune and wry need), cache with `Swatinem/rust-cache`, and run `scripts/gate full` with `RUSTY_SLACK_SKIP_SNAP=1` (bash shell on Windows). Tests that need a GPU or a display are skipped there through one env check, listed in `docs/platforms.md`. Add `workflow_dispatch`. To prove it, push `feat/phase-3-ci` (a branch name only for CI, never main) and run `gh workflow run ci.yml --ref feat/phase-3-ci`; poll with short `gh run view` calls (each under 3 minutes). Up to three CI rounds; if a platform is still red, record the failure in `docs/platforms.md` and report it.
Tests: `auth` test `platform_backend_is_native` (or a `compile_error!` guard), existing auth tests stay green.
Acceptance: macOS gate green locally; CI green on all three, or the red parts recorded with the error; `docs/platforms.md` lists per feature verified on macOS, built on CI, unverified on Windows and Linux (sign-in helper, notifications, Secret Service at runtime, GPU rendering).

### [x] T3 core: search query parser, mrkdwn fixes
Files: new `crates/core/src/search.rs`, `crates/core/src/lib.rs`, `crates/core/src/mrkdwn.rs`, view row code that marks mentions (`crates/core/src/view.rs` or `rows/`), core tests.
Interfaces:
- `pub struct SearchQuery { pub terms: Vec<Term>, pub filters: Vec<Filter> }`; `pub enum Term { Word { text: String, negate: bool }, Phrase { text: String, negate: bool } }`; `pub enum Filter { In { name: String, negate: bool }, From { name: String, negate: bool }, Before(NaiveDate), After(NaiveDate), On(NaiveDate), During(DateRange), Has(String), IsThread }`.
- `pub fn parse(q: &str) -> SearchQuery` (dates `YYYY-MM-DD`, `today`, `yesterday`; `during:` a month name, `YYYY-MM` or a year; an unparseable modifier stays a word).
- `pub fn api_query(q: &SearchQuery, resolve_user: &dyn Fn(&str) -> Option<String>) -> String` (`from:@Name` becomes `from:<@U1>` when resolvable, `in:#name` stays, dates as `YYYY-MM-DD`).
- `pub fn highlight(text: &str) -> (String, Vec<std::ops::Range<usize>>)` strips U+E000/U+E001 and returns byte ranges.
- `pub struct LocalMsg<'a> { text, channel_name, author_name, author_id, ts, in_thread: bool, has_reaction: bool, has_file: bool, has_link: bool, pinned: bool }`; `pub fn matches_local(q: &SearchQuery, m: &LocalMsg, tz) -> bool` for demo search.
- mrkdwn #4: unmatched `*`, `_`, `~` no longer scan to end of line (linear time).
- #1: mention spans in view rows carry `self_mention: bool` (true only for the signed-in user, `@here`, `@channel`, `@everyone` keep today's style decision: treat as self).
Tests: `parse_modifiers_and_terms`, `parse_quoted_phrase_and_negation`, `parse_dates_and_during`, `unknown_modifier_stays_word`, `api_query_resolves_from_to_user_id`, `highlight_strips_markers_into_ranges`, `matches_local_applies_each_filter`, `mrkdwn_unmatched_markers_linear` (100k-char line of markers parses under 50 ms in debug), `mention_of_other_user_is_not_self`.

### [x] T4 core: workspaces, second demo workspace, sign-out
Model: opus
Depends: T1, T3 merged.
Files: `crates/core/src/sync.rs`, `source.rs`, `demo.rs`, `demo_media.rs`, `notify.rs`, `settings.rs`, new `crates/core/src/workspaces.rs`, core tests.
Interfaces:
- `Source::Demo { live: bool, workspace: DemoWorkspace }`, `pub enum DemoWorkspace { Main, Second }`. Second: team `TDEMO2` "Northwind Labs", own users and 6 channels, 2 DMs, one unread channel and one mention, its own self user, live ticks at a slower rate. Main keeps today's data and ids.
- `Core::launch_all(data_dir: PathBuf, store: &dyn SessionStore, tz) -> Vec<Core>`: one Core per team in `sessions.json` order, each with its cached preview first; a team without a secret is skipped.
- `ViewState` gains `team_id: String`, `workspace_icon: Option<MediaKey>` (team icon from userBoot when present; demo generates one), and `rail_badge() -> RailBadge { unread: bool, mentions: u32 }` (unread excludes muted conversations once T5 lands; T4 counts all).
- `Notification` gains `team_id`.
- `Command::SignOut`: stops the realtime connection, deletes the session (`SessionStore::delete`: platform store item and `sessions.json` entry), deletes `cache-<team>.sqlite`, sets `Status::SignedOut`. Never calls Slack. Demo: only in memory.
- `Settings` gains `active_team: Option<String>`.
- `workspaces.rs`: `pub enum RailKey { Number(u8), Next, Prev }`, `pub fn rail_target(current: usize, count: usize, key: RailKey) -> Option<usize>` (Number 1..9 out of range gives None, Next and Prev wrap).
Tests: `second_demo_workspace_has_own_team_and_data`, `launch_all_one_core_per_session_in_order`, `launch_all_skips_team_without_secret`, `sign_out_deletes_session_and_cache_file`, `rail_badge_counts_unread_and_mentions`, `rail_target_numbers_and_wrap`, `notification_carries_team_id`, `active_team_round_trips_in_settings`.

### [x] T5 core: presence, typing, mute, DM events
Model: opus
Depends: T4.
Files: `crates/core/src/realtime.rs`, `model.rs`, `sync.rs`, `view.rs` / `rows/`, `notify.rs`, `demo.rs`, `source.rs`, core tests.
Interfaces:
- `Realtime` exposes an optional `GatewaySender` (demo and tests: a recording channel).
- Presence: `Model.presence: HashMap<String, Presence>`. Subscribed ids: self plus every open DM peer, at most 500, sent as one `PresenceSub` on each `Connected` and again when the list changes. `ManualPresenceChange` sets self. View: sidebar DM rows `presence: Option<Presence>`, `ViewState.self_presence`, DM header presence, jump items presence.
- Typing in: `UserTyping` records (channel, thread_ts, user) with expiry 6 s; a message from that user in that channel clears it; self never shown. `ViewState::typing_line(channel: &str, thread_ts: Option<&str>) -> Option<String>`: "Ana is typing", "Ana and Bo are typing", "Several people are typing" (3 or more). Names are display names.
- Typing out: `Command::Typing { channel, thread_ts }` sends at most one frame per 3 s per (channel, thread); not sent in snap mode or for an empty composer (the app only sends on a non-empty edit).
- Mute (#14): muted set from `UserBoot.muted` and `PrefChange` (`muted_channels`, `all_notifications_prefs`). `should_notify` never notifies for a muted conversation. Sidebar row `muted: bool`; a muted row is not bold for plain unreads, still shows a mention badge. `rail_badge` unread skips muted.
- #11: `ImCreated` and `MpimJoined` add the conversation (fetch its info through the existing source path; users resolved as today), `ImClose` hides it from the sidebar.
- Demo: presence for every demo user (some away), live ticks flip one presence and send a typing event 2 s before a demo message; one muted channel in each demo workspace.
Tests: `presence_sub_sent_on_connect_with_dm_peers`, `presence_sub_resent_when_dm_opens`, `presence_change_updates_dm_rows`, `typing_line_formats_one_two_many`, `typing_expires_after_6s`, `message_clears_typing`, `own_typing_never_shown`, `typing_frames_throttled_per_conversation`, `muted_channel_never_notifies`, `muted_row_not_bold_but_keeps_mentions`, `pref_change_updates_mute`, `im_created_adds_dm`, `im_close_hides_dm`, `demo_live_emits_presence_and_typing`.

### [x] T6 core: search and jump to a message in context
Model: opus
Depends: T4 (and T1, T3).
Files: `crates/core/src/sync.rs`, `source.rs`, `model.rs`, `view.rs` / `rows/`, `demo.rs`, core tests.
Interfaces:
- `SlackSource::search(&self, api_query: &str, page: u32) -> Result<SearchPage>`; `SlackSource::history_after(channel, oldest, limit)` (inclusive false). Demo: local search with `search::matches_local` over demo messages, 20 per page, newest first with matched terms wrapped in the highlight markers.
- `Command::Search { query: String, page: u32 }` (page 1 replaces, later pages append), `Command::CloseSearch`. `ViewState.search: Option<SearchView { query, status: Loading | Done | Error(String plain words), total: u32, has_more: bool, rows: Vec<SearchRow> }>`; `SearchRow { channel_id, channel_label ("#name", DM partner, group names), author, avatar: Option<MediaKey>, ts, thread_ts: Option<String>, time_label, date_label, text spans with highlight ranges }`. A newer query's results win over an older one's (sequence number).
- `Command::JumpToMessage { channel, ts, thread_ts: Option<String> }`: opens the channel with a window around `ts` (`history_before(latest = ts, inclusive)` 25 plus `history_after(ts)` 25), sets `ViewState.highlight: Option<(String, String)>` (channel, ts) for the app to scroll to; a reply opens the thread with the reply highlighted. Scrolling to the bottom of a jumped window loads newer pages until the latest; the channel then behaves as today. Mark-read does not advance past what is loaded.
- #5: history responses carry a per-channel generation; a stale response is dropped.
Tests: `search_rows_resolve_channel_author_and_highlights`, `newer_search_wins_over_older`, `search_error_is_plain_words`, `search_pages_append`, `demo_search_applies_modifiers`, `jump_loads_window_around_ts_and_sets_highlight`, `jump_to_reply_opens_thread`, `newer_pages_load_after_jump_until_latest`, `mark_read_stops_at_loaded_end_after_jump`, `stale_history_response_dropped`.

### [x] T7 app: multiple workspaces
Depends: T4, T5, T6 merged.
Files: `crates/app/src/ui/mod.rs`, `ui/rail.rs`, `ui/signin.rs`, `main.rs`, `startup.rs`, `notify.rs`, new `ui/workspace_menu.rs` if needed, app tests.
Interfaces: `State { workspaces: Vec<Workspace>, active: usize, .. }`, `Workspace { core: Core, view: Arc<ViewState>, ..per-workspace UI state (composers, selected, thread, jump, at_bottom, reported, search) }`. Global: theme, zoom, prefs, switcher, notifier, sidebar width.
- Rail: tiles stacked from the top (30 x 29, pitch 38, x 13.5, first at y 38.5), active tile with the ring, others without; white unread dot top right (8 px, 2 px rail-coloured border) when `rail_badge.unread`; red count badge (12 x 13 as the Activity badge) when mentions > 0 (badge wins). Home and the other rail items move down under the tiles. Tooltip-free.
- Switching: click, Cmd+1..9, Ctrl+Tab, Ctrl+Shift+Tab (via `rail_target`); instant swap, as a channel switch; `active_team` saved in settings (not in demo or snap).
- Add: the bottom "+" runs the sign-in helper and appends the new teams (already-signed-in teams are replaced, not duplicated); disabled in demo, snap and under `CLAUDECODE`.
- Workspace menu: clicking the active tile opens a menu: workspace name, url, "Sign out of <name>". Sign out asks to confirm ("Sign out of <name>?", body "You can sign in again at any time.", buttons Cancel, Sign Out); then `Command::SignOut`, the tile goes, the next workspace becomes active; the last one leads to the sign-in screen.
- Notifications from every workspace; title as today, subtitle the workspace name when more than one; a click switches to that workspace first.
- #6: sign-in failure shows plain words ("Couldn't sign in. Try again.", detail never raw).
- Demo shows both demo workspaces.
Tests: `demo_shows_two_workspace_tiles`, `cmd_number_switches_workspace`, `ctrl_tab_cycles_workspaces`, `other_workspace_unread_shows_dot`, `sign_out_removes_tile_and_activates_next`, `notification_click_switches_workspace`, `add_workspace_disabled_in_demo`, `signin_failure_text_is_plain`.

### [x] T8 app: presence, typing, mute, self-mention
Depends: T7.
Files: `crates/app/src/ui/sidebar.rs`, `avatar.rs`, `rail.rs`, `messages.rs`, `composer.rs`, `thread.rs`, `quick_switcher.rs`, `theme.rs`, app tests.
- Presence dot: sidebar DM avatars (dot 7 incl. a 1.5 ring in the sidebar colour at the avatar's bottom right; active filled `presence_active`, away a hollow ring in the sidebar text colour), DM header, switcher DM rows, rail self avatar (29 x 29 at the bottom, dot 9).
- Typing line under the composer, in the gap below its box, 12 pt, secondary text colour, left aligned with the composer text; appears at once, fades out over SHORT; channel and thread composers each show their own.
- Send typing: `on_input_change` sends `Command::Typing` when the text is non-empty and changed.
- Muted rows dimmed (sidebar text at 50% opacity) and not bold for plain unreads.
- #1: self mentions keep the yellow highlight, other mentions use Slack's blue link-style tint.
Tests: `dm_rows_show_presence_from_view`, `typing_line_shows_under_composer`, `typing_sent_on_edit_not_on_empty`, `thread_composer_shows_own_typing_line`.

### [x] T9 app: search field and results
Depends: T8.
Files: new `crates/app/src/ui/search.rs`, `ui/mod.rs` (keys, title bar), `ui/messages.rs` only for the results reuse of row pieces, app tests.
- Title-bar field 296 x 22 at x 228.5, y 5 (`slack-ui.md`), placeholder "Search <workspace name>". Click, Cmd+G focus it empty; Cmd+F focuses it with `in:#channel ` (or `in:@partner `) prefilled for the open conversation.
- While typing: a dropdown under the field (field width, 8 radius) with modifier hints ("in:", "from:", "before:", "after:", "has:"), each inserting its prefix, and the matching people and channels from jump items (inserting `from:@name` or `in:#name`). Enter runs the search; Esc closes the dropdown, a second Esc clears.
- Results replace the message pane (thread pane closes): header `Search results for "<query>"`, count "N results", rows with channel label, author, time, avatar, text with highlights (bold on a yellow tint as Slack). Loading and error states through the switcher fade. Scrolling to the end loads the next page. Esc or the X closes results and returns to the conversation.
Tests: `cmd_f_prefills_in_channel`, `enter_runs_search_and_shows_results`, `modifier_hint_inserts_prefix`, `results_page_appends_on_scroll_end`, `esc_closes_results`.

### [x] T10 app: jump to a message from search
Depends: T9.
Files: `ui/search.rs`, `ui/messages.rs`, `ui/thread.rs`, `ui/motion.rs` (new hold token), app tests.
- Clicking a result sends `Command::JumpToMessage`, closes results, scrolls the highlighted row to the vertical centre, the row gets the Slack highlight tint that holds `Motion::HIGHLIGHT_HOLD` (2 s) and fades out over MEDIUM. A reply opens the thread pane with the reply highlighted.
- Scrolling down after a jump loads newer messages (core) without a jump in the view.
Tests: `result_click_opens_channel_and_highlights`, `reply_result_opens_thread`, `newer_messages_load_after_jump_without_jump`.

### [ ] T11 docs and close
Files: `docs/decisions.md` (lasting choices: search through `search.messages`; one Core per workspace; platform stores keep the session format), `docs/review-later.md` ("## Phase 3 defaults" from the list below, "## Phase 3 live check"), `docs/platforms.md` check, `README.md` features if it lists them, delete this plan file.

## Defaults (Casper away; each goes to review-later)

1. Search uses the documented `search.messages` only, sort by relevance, 20 per page; `search.modules` (web-only, undocumented, unprobed) is not used, so no file, channel or people tabs. Alt: `search.modules` after a probe. Cost: a new source method and tabs.
2. Results open on Enter, not live while typing; the dropdown offers modifier hints and local people and channels only. Alt: live results. Cost: debounce plus more search calls.
3. Cmd+G opens search (Cmd+K stays the switcher, as phase 2). Alt: none. Cost: one key.
4. A result click shows a window of 25 before and 25 after; the row is highlighted for 2 s, then fades over 250 ms (implicit motion: Casper to judge live). Alt: no flash. Cost: one token.
5. Rail: every workspace tile stacked at the top (pitch 38), Home and the rest below; unread dot 8 px, mention badge wins. Slack's real multi-workspace rail was not measured. Alt: a single tile with an expandable switcher (Cmd+Shift+S). Cost: rail layout only.
6. Sign out is local only: forget the session in the platform store, `sessions.json` and the cache file; Slack's session is not revoked (`auth.signout` not called). Alt: revoke too. Cost: one API call, which also ends the browser session.
7. Clicking the active tile opens the workspace menu (name, url, Sign out). Alt: a context menu. Cost: small.
8. Active workspace remembered in `settings.json`. Alt: always the first. Cost: none.
9. Notification subtitle is the workspace name when more than one workspace is signed in. Alt: prefix the title. Cost: copy.
10. Presence: subscribed for self and open DM peers only (cap 500); dots on DM rows, DM header, switcher DM rows and the rail self avatar, never on message avatars (as Slack). Away is a hollow ring. Colour `presence_active` (the measured token, not the 2019 `#2bac76`). Alt: also message avatars. Cost: subscription growth.
11. Typing indicator expires 6 s after the last event (not documented); text "X is typing", "X and Y are typing", "Several people are typing"; shown under the composer; sending throttled to one per 3 s per conversation (documented). Thread typing uses `thread_ts` when the event carries it (not documented); otherwise channel only.
12. Muted conversations never notify, not even for mentions; the row is dimmed and not bold, the mention badge stays. Mute read from `muted_channels` and `all_notifications_prefs` (shapes from public knowledge, unprobed). Alt: mentions still notify. Cost: one rule.
13. Windows and Linux: keyring `windows-native` and `sync-secret-service`; CI builds and tests, but GPU and display tests are skipped there and nothing is run interactively. Alt: none. Cost: none.
14. Second demo workspace "Northwind Labs" (invented name).
15. Self mentions and `@here`, `@channel`, `@everyone` keep the yellow tint; other user mentions get the blue tint (#1).

## Decide yourself

Spacing and sizes not listed: follow `docs/reference/slack-ui.md`, else the closest existing constant. Copy not listed: Slack's own wording when known, else short plain words. Internal names, private helpers, module splits. Log any new default in this file under "Defaults (added)".

## UI task check

- T7 goal: switch between signed-in workspaces and add or remove one. States: one workspace (single tile, no badges), many, signing in (helper running: "+" disabled), sign-out confirm, last sign-out (sign-in screen). Swap is instant (Slack swaps instantly); the menu appears at once and fades out over SHORT. Shared: clickable wrapper, modal.
- T8 goal: see who is around and who is typing. States: unknown presence (no dot), active, away; typing none, one, two, many; it appears at once and fades out over SHORT.
- T9 goal: find a message. States: empty field, typing (hints), loading, results, no results ("No results"), error (plain words), long list (paging). Loading to results through the switcher. Shared: switcher, clickable, avatar tile.
- T10 goal: read a found message in context. States: jumped window, loading newer, at latest.
- Look checks: demo snaps on the Mac only (headless); a fresh critique reviewer per visual round.

## Defaults (added)
- T10 fixes: result rows use the message hover (`row_hover`). Alt: a stronger hover or a "Jump" affordance. Cost: one token.
- T9 fixes: the result stamp follows the message clock (24-hour, "Dec 14th at 16:28"). Alt: a 12/24 preference read by both. Cost: a setting plus two call sites.
- T9 fixes: the query field already draws at weight 400; the heavy look is white on purple, so no change. Alt: weight 300 (renders the same). Cost: none.
- T8: the thread composer's bottom space is the typing line height (`TYPING_ROW_H`, 18.75 px) instead of the measured 9.6. Alt: a tighter line height that clips nothing. Cost: a few px less reply list height.
- T2a: Linux Secret Service uses keyring `crypto-rust` (no OpenSSL to install). Alt: `crypto-openssl`. Cost: one feature name.
- T2a: Windows downloads get no Mark of the Web (quarantine stays a macOS-only no-op elsewhere). Alt: write the `Zone.Identifier` stream. Cost: one cfg'd function.
- T2b: no `RUSTY_SLACK_SKIP_GPU` switch: no test failed for want of a GPU or display on CI (UI tests use the CPU painter). Alt: the helper anyway. Cost: one helper and an env line when a test first needs it.
- T2b: `scripts/gate full` runs `cargo test --no-fail-fast` so one CI round shows every failing test binary. Alt: stop at the first. Cost: one flag.
- T2b: CI runs on `workflow_dispatch` too, with `CARGO_INCREMENTAL=0`, `Swatinem/rust-cache` (pinned to a commit) and a 60 min job timeout. Alt: push and PR only, no cache. Cost: a few workflow lines.

- T1: `search.messages` is a form POST like every other call (token in the body, never the URL), not a GET. Alt: GET with the token in the query. Cost: one line, but puts the token in URLs.
- T1: mute prefs read from top-level `prefs` (where the recorded real userBoot has `all_notifications_prefs`) and from `self.prefs`, merged and sorted. Alt: `self.prefs` only. Cost: none.
- T1: `Team.icon` is None when only `image_34` is set (the recorded default-icon shape); the app draws initials. Alt: fall back to `image_34`. Cost: one key.
- T1: `presence_change` with no users is dropped. `pref_change` without a value gives `Value::Null`; without a name it is dropped.
- T3: `during:<month>` without a year takes the current month as already begun (this year), later months the previous year. Alternative: strictly past months. Cost: one comparison in `search::during`.
- T3: `parse(q)` reads `today` in the system zone; `parse_at(q, today)` is the testable form. `Has` accepts any value; an unknown one matches nothing locally. A `from:` with an unresolved name goes to Slack as `from:@name`.
- T3: `-before:`, `-after:`, `-on:`, `-during:` stay a word with the dash kept; `-has:`/`-is:` and unknown `-x:y` are negated words.
- T4a: `SessionStore::load(team)` reads one team's secret (default through `load_all`; `KeychainStore` reads only that item). Alt: `load_all` per core. Cost: one trait method.
- T4a: the team icon is cached in the workspace table (`icon_url`, schema 7: every cache resets once). Alt: memory only, initials until the first sync. Cost: one column.
- T4a: the mute flag is `ChannelRow.muted` (false until T5b); `rail_badge` reads the sidebar rows. Alt: a `ConversationRecord` column. Cost: one field.
- T4a: `Status::SignedOut { by_user }`; after a user sign-out the core ignores further commands. Sign-out from `Core::start(Source::Session)` (today's post-sign-in path) changes memory only: T7 starts added workspaces with `launch_team`. A failed platform store delete still signs out; the session returns at the next launch. Alt: an error status. Cost: one branch.
- T4b: the second demo ticks every 9 s (main 5 s), its users take avatars `demo:avatar-6..12` (two more avatar colours, so all 13 differ), and it shares the main demo's custom emoji. Alt: its own emoji set. Cost: a profile field.
- T4b: both demo teams get a generated icon `demo:team-<id>` in cache and userBoot, so the main demo's `workspace_icon` is now set (the app draws none until T7). Alt: initials for the main demo. Cost: one line.
- T7a: each workspace owns its image handles (`Media`), sharing one decoder cache, instead of one map keyed by team id plus media key (no per-draw key allocation). The decoded-size budget is per workspace. `State` derefs to the active workspace's `WsUi`. Alt: one map with a team-keyed pair. Cost: budget split in `media.rs`.
- T7c: `rune-notify` has no subtitle, so a notification from one of several workspaces gets the body `<workspace>: <body>` (core sets `Notification.subtitle`). Alt: a native subtitle in rune-notify. Cost: one format in `notify.rs`. Every sign-in failure shows one fixed sentence (the old `NotFinished` text too); over the main view only a failure shows the banner, a cancel is silent. The workspace name prefix counts only signed-in workspaces. Alt: keep that sentence. Cost: one match arm.
- T7b: red count badge uses `danger` (not the aubergine `badge_bg`), text capped at "99+" (`count_label`). Unread dot is 8 white plus a 2 ring outside it (12 across). Tile pitch 38 and the dot are derived; Home and the rail items follow the tile stack (they sit lower than before). Alt: aubergine badge. Cost: one token.
- T7b: `rail::view` takes a fourth argument `can_add` (the "+" renders disabled in demo, snap, under `CLAUDECODE` and while the helper runs). Alt: the rail reads `State`. Cost: one parameter.
- T7b: "Sign in again" runs the same helper as "+" (the helper picks the team; same team replaces). Every team the helper returns is added, the first one active. Alt: a per-team re-sign-in. Cost: helper arguments.
- T7b: `ViewState.workspace_url` (host, from the cached `team_url`) feeds the menu; the demo teams get `<team id>.slack.com`. A switch (key, click, notification) closes the menu and the sign-out confirm; rail keys do nothing while a modal is open. After signing out of the active workspace the one now at its index (else the last) takes over.
- T7b: Rail: the active workspace's tile never shows a dot or badge, as Slack (`tile_badge`); alt: show it; cost: one condition.
- T7b: a helper run from "+" or "Sign in again" that fails shows the red banner "Couldn't sign in. Try again." with Dismiss over the main view (a cancel shows nothing there), and clears the sign-in screen's note. Alt: a toast. Cost: one flag.
- T5a: over 500 DM peers the presence subscription keeps the most recently active DMs; ids go sorted, you first. Alt: sidebar order. Cost: one sort.
- T5a: core cannot tell a snap run, but snap runs are demo only, so `Command::Typing` there reaches only the demo's recording sender; T8 needs no guard. Typing frames go out only while connected; one that could not be sent starts no throttle.
- T5a: a typing user not yet known shows as "Someone" until `users.info` answers. Alt: hide until named. Cost: one fallback.
- T5a: demo presence: you active, every second other user away (outside the pinned data); each tick flips the next user. Typing comes 2 s ahead only of the live ticker's plain message in the open conversation, never on `DemoTick`. Alt: typing before every message. Cost: planning each event ahead.
- T5b: a muted row has `ChannelRow.unread` false (the app draws it not bold with no change), `muted` true and its mention count; "unread" in the view means drawn as unread. Alt: raw `unread` plus a `bold` flag. Cost: one field, and the app switches.
- T5b: muted is the union of two lists, `muted_channels` and `all_notifications_prefs`; a `pref_change` replaces only its own list; an unreadable value changes nothing. A sync takes boot's lists unless a mute `pref_change` came in while it ran (one generation counter: then all lists stay until the next sync). The cache keeps the union only. Alt: per-pref generations and a per-pref cache. Cost: a counter per pref, a table column.
- T5b: a DM hidden by `im_close` or `mpim_close` shows again when a sync lists it open, on `im_open`, or with a new message. `mpim_close` is not in Slack's documented events; it is parsed like `im_close`. Alt: ignore it. Cost: one variant.
- T5b: only DM events (`im_created`, `mpim_joined`, an unknown `im_open`) queue a follow-up sync when one is running; other sync asks keep being dropped while one runs. Alt: every ask queues one. Cost: more syncs on reconnect bursts.
- T5a: the demo's planned message lands in the conversation its typing showed in, even when another opened in the 2 s between.
- T5b: mute is cached in a `muted` table (schema 8, every cache resets once), so the cached sidebar shows it before the first sync. Alt: memory only. Cost: a muted row shows bold until sync.
- T5b: an `im_close` for the open conversation keeps its row until another conversation opens. Alt: hide at once. Cost: the header title would go blank.
- T5b: demo mutes #random (unread, 3 mentions) in the main workspace and #lab-notes in Northwind, through `Profile.muted` outside the pinned data.
- T6a: search highlights map onto spans by finding each highlighted word in the parsed text after the one before; a word only inside markup (a link address, a mention id) highlights nothing. Text, link and code block spans carry ranges. Alt: an offset map inside the mrkdwn parser. Cost: a parser change.
- T6a: result rows show `time_label` "14:05" and `date_label` "December 14, 2026" in the core zone. Alt: Slack's "Today", "Yesterday". Cost: a clock in the row builder.
- T6a: a result outside the sidebar is labelled from the match: "#name", the DM person (fetched like authors), a group DM's handles from its `mpdm-` name. `SearchView.rows` is an `Arc<Vec<SearchRow>>` rebuilt only when matches or names change.
- T6a: a later page is only asked once the last page of the same query is done (or failed, which retries it) and has more; a blank query does nothing. A failed search shows "Couldn't search. Try again." on the search only; invalid auth signs out as elsewhere.
- T6a: a `from:` name (`from:@ann`, `from:ann`, `from:"Ann Lee"`, `from:@"Ann Lee"`) and an `in:@` name (`in:@ann`, `in:@"Ann Lee"`) is matched against the handle, display name or real name of users in memory (authors seen, DM people, you), any case, lowest id on a tie, and sent as `<@U1>`; an unmatched one goes to Slack as typed, quoted when it holds a space. `in:#name` and `in:name` are channels. Alt: every cached user. Cost: a store query by name.
- T6a: demo pins are `Profile.pins` (conversation, top-level messages back from the newest), outside the pinned data (digest unchanged). Demo search scans an index of the demo store built at the first search and again after a store write (about 0.25 s in a debug build for the main demo; repeat searches skip it) and takes `<@U1>` or any demo user's name for `from:`/`in:@`.
- T6b: a jump selects the conversation at once with no rows until the window answers; a failed window falls back to the cached latest page and the error status. Alt: keep the old view until the answer. Cost: a navigation counter.
- T6b: a reply jump centres the channel window on its parent (highlighted there) and flashes the reply in the thread through `ViewState.thread_highlight`. Alt: a field on `ThreadView`. Cost: none.
- T6b: a conversation the sidebar lacks is named from the open search's match (else "#<id>"), never joins the sidebar, and ends when another conversation opens. Alt: `conversations.info`. Cost: a new source method.
- T6b: while a jumped window has newer messages, latest-page refetches (refresh, reconnect) write the cache only and keep the history generation; live messages wait for the newer pages; Esc marks read up to the last loaded message. Opening the jumped conversation from the sidebar goes back to its latest. Older pages of a jumped window are not cached either. Newer pages hold 100. Alt: a refresh leaves the jump. Cost: one branch in `fetch_history`.
- T6b: which end of a `history_range` with more than `limit` messages Slack answers (closest to `oldest` or to `latest`) is unprobed; code handles both orders. The demo and test fakes answer either way.
- T6 review: messages after a ts (the after half of a jump, each newer page) trust only an answer that holds its whole range or is empty: a first page with more is kept when a second call finds nothing between the ts and it (2 calls when Slack starts at `oldest`). Else later calls ask for 999 (Slack's most) and lower the `latest` bound to the lowest of the page's oldest message, the midpoint, and the ts plus half the page's span; of a whole range they keep the messages closest to the ts (3 calls at a steady rate, 500 or 1000 a day up to 3 years back). At most 12 calls; past that the search gives up and the conversation leaves the jump for its latest messages (the highlight stays only if its row is there), so no window waits on a page it cannot load. Alt: probe Slack's order once and page one way. Cost: a probe run with Casper's session, then deleting the halving branch.
- T6 review: a refetched latest page that overlaps a jumped window (all newer pages loaded) joins it: the window's older rows go to the cache and older pages cache again. Alt: keep the window detached until it reopens. Cost: one cache write in `fetch_history`.
- T6 review: when the after search gives up, the app silently shows the latest messages. Alt: a notice such as "Couldn't load messages after this one". Cost: one view-state flag plus a line of copy.
- T8: `ChannelMention` also gets the link tint (not yellow): it is not about you. `@here`, `@channel` and `@everyone` get a core `Span::Broadcast`, drawn with the yellow self tint (default 15).
- T8: the main demo's #firehose gets one mention of you near its end (pin digest updated), so the default view shows both mention kinds. Typing shows in demo only on the live ticker; the scene snap `presence-typing` shows it.
- T8: the rail self avatar has no initial (core has no own name): a plain tile until the image loads. The DM header dot sits left of the title, 9 across, with no gutter ring. Test builds record `Typing` in `State::sent_typing()`, apart from `sent_commands()`.
- T9: the field gets the hint dropdown on focus (an empty field lists the five modifiers); a plain word also offers people (`from:@name`) and channels (`in:#name`), so nothing moves to T10. Hints are picked by click only, no arrow keys or Tab. Alt: keyboard selection. Cost: a selection index.
- T9: Enter runs the search and drops the field's focus, so Esc closes the results; in the field Esc closes the dropdown, then clears the text (dropdown stays shut until the next edit), then leaves the field. Cmd+F and Cmd+G do nothing over a modal. Opening a conversation (sidebar, switcher, notification) closes the results first.
- T9: the field at rest is the measured translucent pill; focused it takes the pane colour with dark text (Slack's look, derived). Placeholder white at 70%. Search hit tint `search_hit` is Slack yellow (`#f2c744`) at 40% (25% in dark), bold. Alt: reuse `highlight_yellow` (too pale). Cost: one token.
- T9: result rows are plain, not clickable, until T10 adds the jump (a row with no action would render dimmed). `SearchView` gains `page` (the next page and the retry of a failed one are `page + 1`) and `count_label()`; core `search_hints` and `ViewState::search_prefill` decide the dropdown and Cmd+F text (group DMs prefill nothing).
- T9: the title bar's left stretch is keyed `title-drag` (the field covers the old click target in tests).
- T10: Rune's `Tx::scroll_center_in_instant` mounts the virtual row from the list's estimates and places it again from its layout in the same frame, so the app only calls it when the list mounts (`on_mount`). Measured error against the list's centre: under 1 px (headless, demo). Alt: scroll to an offset computed from the estimate, then correct. Cost: our own correction code.
- T10: a jumped list with newer messages does not stick to its end (`stick_bottom` off while `has_newer`), so a page landing below never moves the view; it sticks again at the latest. The next newer page is asked when the offset is within 400 px of the end (`LOAD_NEWER_DISTANCE`), once per last message. Alt: only at the very end. Cost: a visible wait.
- T10: the tint is Slack's yellow at 20% (`row_editing`'s colour). It holds `HIGHLIGHT_HOLD` from `Motion::ENTRANCE` (375 ms) after its list mounted, so it is seen whole: Rune lands an animation inside a pane that is still opening at once. Then it fades over MEDIUM, and each pane sends `HighlightSeen` when its tint ended; core also drops a highlight its pane cannot show (thread closed or changed, row missing). Mention chips on a tinted row use `mention_flash`. Reduce Motion keeps the fade (an opacity change). Alt: start the hold at mount. Cost: a pane opening eats its hold.
- T10: the hold starts from `after_presented` callbacks (the host answers them each frame; headless tests and scenes answer them by hand), not from a state change in the mounting frame, which Rune would draw already faded.
- T10: a click on a result sends `JumpToMessage` then `CloseSearch`; the field keeps its text. A list that mounts again after its jump started (results opened and closed) ends the flash at once and is not centred again. Search results hover with `row_hover`.

## Rulings and notes

- T1 A (1 round), T3 A (1 round), T4a A (2 rounds), T4b A- (1 round; the demo_workspaces major was refuted: planned for T7a, which must use it)
- T5a A (1 round), T7a B then fixed (round 2 found one new major, fixed and verified)
- has:pin demo data and a pin field: T6a
- Closing docs (T11), "## Phase 3 live check": a jump 500 or more messages back shows no gap after it, through every newer page to the latest.
- T5b B then fixed (round 2 A); T5 landed
- T2 B then fixed (round 2 A); CI green on macOS, Windows, Linux in run 50427329285 (before the fix wave); issue #19 filed
- Phase 3 review: drafts typed during a slow first sync can be lost on quit (`flush_drafts` gives up after `FLUSH_WAIT`). Filed as #19.
- T7b visual critique 1 major (active tile badge), fixed; round 2 A
- T7c B (docs major), fixed; T7 landed
- T6a B, T6b B, fixed over 3 rounds (Slack history order handled both ways); T6 A
- T8 B, fixed over 3 rounds (broadcast span, typing row height); T8 A. Light self-mention fill kept: Slack's base-hgl-3 #fffae0.
- T9 D (sidebar open kept results up), fixed; round 2 A. 24-hour result stamp.
- T10 B (stuck highlight; send-scroll keyed wrong since phase 2), fixed; round 2 B (stale thread settle), fixed; T10 A. Thread to thread now fades through (motion.md), for the live check.
