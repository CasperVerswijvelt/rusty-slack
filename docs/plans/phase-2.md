# Phase 2 plan

Branch `phase-2` in worktree `/Users/casper.verswijvelt/rusty-slack-phase2`, cut from main 1182cd6. Lands by the contract: rebase on main, `scripts/gate full`, fast-forward main, push main. No PR (MVP).

Casper is away ("Even after phase 1, just keep going and take defaults for your decisions, we can then go over them when i get back."). Every choice is a default here and in `docs/review-later.md` (`## Phase 2 defaults`).

## Scope

In:
- Image loader with a disk cache (under the data dir, no secrets, size-capped, fetched with the `d` cookie), shared by:
  - avatars in messages, the thread pane and DM sidebar rows;
  - inline image previews and file cards (name, size, download to ~/Downloads);
  - custom emoji from `emoji.list` with aliases, in messages, reactions and the picker; GIFs animate (Rune animates GIF, WebP, APNG natively); paused while the window is not visible (`App::on_visibility` + `Tx::set_animated_images_paused`).
- macOS notifications (DMs and mentions, Slack defaults); click opens the conversation. Never posted under Claude Code or in tests.
- Cmd+K quick switcher: fuzzy over conversations and people with a DM, recents first.
- Drafts per conversation and per thread, in SQLite, surviving a schema bump (carve-out recorded in docs/decisions.md).
- Zoom Cmd = / Cmd - / Cmd 0, remembered (settings file).
- Themes: Slack's presets plus a custom sidebar colour, in a Preferences modal (Cmd ,), stored in the settings file.
- Issue #9 (picker categories and names, plus a custom emoji section) and issue #13 (test seams behind `test-support`).
- Demo mode shows all of it with generated avatars, images and an animated demo emoji. Scroll bench gains an image-heavy channel.
- Small fixes in code the change touches.

Out: uploads, file previews other than images (PDF, video), opening a DM with a person who has none (needs `conversations.open`, a write), per-channel notification prefs, keyword notifications, Slack's full Preferences (only Themes), search.

## Rulings and defaults

Each also gets one line in `docs/review-later.md`, `## Phase 2 defaults` (written in T9).

1. `emoji.list` shape is public and known (`{ok, emoji: {name: url | "alias:<name>"}, cache_ts}`): no probe run. Alt: one probe run. Cost: a parser tweak if the live shape differs.
2. Media requests send only the `d` cookie (as asked), and only to Slack hosts; GET, https only, host allowlist `*.slack.com`, `*.slack-edge.com`, `*.slack-files.com`, plus `secure.gravatar.com` and `i0.wp.com`, `i1.wp.com`, `i2.wp.com` (gravatar's default-avatar redirect) without cookie; redirects followed manually only within the allowlist, max 3. Alt: also send the xoxc token as Bearer for `files.slack.com`. Cost: one header if files return the login page live.
3. Disk cache: `<data dir>/media/`, file name = hex sha256 of the URL, no URL or index stored, cap 300 MB, evicted oldest-access first when a write passes the cap (access time = file mtime, touched on read). Alt: SQLite index. Cost: contained in one module.
4. Image preview box: max 360 x 360 at 100% (aspect kept, never upscaled), radius 8, hairline border; file card 360 wide, 56 tall, radius 8, icon 36, name in bold body, size and type below. Derived, Slack's numbers not measured. Cost: constants.
5. Custom emoji: 22 in text, 16 in reactions, picker cell as standard emoji. Unknown custom emoji still show as `:name:`.
6. Download: click on the card's download button saves `url_private_download` to `~/Downloads/<name>`, adding ` (1)`, ` (2)` before the extension on a clash; card shows "Downloaded" afterwards. No reveal in Finder. Alt: save dialog. Cost: small.
7. Notifications follow the phase 1 mention rule: every DM and group DM message, and in channels `@you`, `@channel`, `@here`, `@everyone`; never own messages, never the conversation that is open while the window is focused. Muted channels are not known yet (no mute flag parsed): follow-up issue. Thread replies notify only when they mention you or are in a DM. Title: DM partner name or `#channel`; body: `Author: text` in plain text (mrkdwn stripped), 150 chars. Sound: system default. Alt: per-channel prefs. Cost: prefs API.
8. Notifications use `rune-notify` (app crate only). A notifier is real only when `CLAUDECODE` is unset, not demo snap, not tests; the first real post is what triggers the macOS permission prompt. Demo mode run by a human posts for demo DMs.
9. Quick switcher: Slack's "Jump to..." modal, top-centre, 560 wide; empty query lists 8 recents; fuzzy: case-insensitive subsequence with bonuses for prefix, word start and consecutive runs; recency breaks ties and boosts; at most 10 results. People = users with an existing DM. Recents persisted in a cache table (disposable); with none, sidebar order. Enter opens, Up/Down move, Esc closes.
10. Drafts live in the cache DB in table `drafts`, which the version bump never drops (its own `CREATE TABLE IF NOT EXISTS`; any change to it needs a real migration). Alt: separate `drafts-<team>.sqlite`. Cost: move one table. Saved by core 400 ms after the last edit, flushed on quit; empty text deletes; a successful send deletes. A channel row with a draft shows Slack's pencil marker (thread drafts get none).
11. Settings file `<data dir>/settings.json` (zoom, theme id, custom sidebar colour), written atomically (temp + rename), unknown fields ignored, a corrupt file falls back to defaults. No secrets.
12. Zoom steps (Chromium steps within Slack's range): 50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200 %; default 100. Applied with `Cx::zoom` on top of the existing `ZOOM_SCALE` constants. Alt: Slack's measured steps. Cost: one array.
13. Themes: Slack's preset list "Aubergine" (default), "Clementine", "Banana", "Jade", "Lagoon", "Barbra", "Gray", "Mood Indigo", plus "Custom" with one sidebar colour from which frame, text, hover and selected colours are derived. Colours other than Aubergine are derived, not measured; stored in `docs/reference/slack-themes.md`. Light/dark still follows the system. Alt: Slack's exact palettes. Cost: data only.
14. Preferences: an in-window modal (as Slack), left nav with one section, "Themes" (preset swatches, a hex field and 12 swatches for the custom colour). Not a second window.
15. Picker (#9): categories from the `emojis` crate groups plus "Custom" first (after frequently used is out: no usage tracking), tab row on top jumps to the section, footer previews the hovered emoji name (`:name:`).
16. Scroll bench gains a `#design` demo channel (avatars on every message, an image every 3 messages, animated emoji). Acceptance: its p95 frame time stays within 10% of #firehose's on the same run and under 8.3 ms in release. The bench prints; T4a adds an assert only on the ratio.

Decide yourself: names of private helpers, test file split, exact demo texts, icon glyph choice from existing icons, log wording (never a URL query, cookie or token).

## Tasks

Strict sequence, one task at a time on `phase-2` in this worktree (the plan review found T1 and T5 not disjoint). Each task: tests first, one commit with its plan tick, fast gate green before review. Full gate only at landing. A task that changes the cache schema bumps store `VERSION` by one.

Cross-cutting answers (plan review):
- Core reaches Slack only through `SlackSource` (`crates/core/src/source.rs`). New methods get trait defaults (error, empty) so fakes compile; implemented for `SessionClient` and `DemoSource`. Core tests use fakes, not wiremock.
- Demo and `--snap` use default settings, save nothing, keep media in memory only (the demo data dir is `PathBuf::new()`). Snaps never read the real settings file.
- `Core::launch`/`start` put media in `<data dir>/media`; `start_with`/`start_in_runtime` take an injected media dir or memory only.
- New core reads are methods: `Core::media(&key)`, `Core::media_generation()`, `Core::take_notifications()` (drained on every wake). Not `ViewState` fields.
- Avatars from `secure.gravatar.com` are fetched without the cookie (cookie only to Slack hosts).
- Names: app file `ui/quick_switcher.rs` (the existing `ui/switcher.rs` is the motion component), core module `jump.rs`.
- Global keys (Cmd K, Cmd =/+, Cmd -, Cmd 0, Cmd ,) go in the existing window `on_key_preview` (`ui/mod.rs`, about line 763).

### T1 slack-api: media GET, emoji.list, file and avatar fields. Model: opus
- [x] done
Files: `crates/slack-api/src/{client.rs,types.rs}`, `tests/client.rs`, `tests/fixtures/`; struct literals in `crates/core/src/demo.rs` and `crates/core/tests/{sync,realtime}.rs` fixed for new fields.
Interfaces:
- `Client::get_media(&self, url: &str, max_bytes: usize) -> Result<Media, MediaError>`, `Media { bytes: Vec<u8>, content_type: Option<String> }` (own error type; `Error` and `user_message` unchanged). Ruling 2. Cookie only to Slack hosts; gravatar and wp.com allowed without cookie. Loopback allowed only when `api_base` is loopback. reqwest errors mapped with `.without_url()`. Content-length checked and body capped.
- `Client::emoji_list(&self) -> Result<EmojiList, Error>`; `EmojiList { emoji: HashMap<String, EmojiValue> }`, `enum EmojiValue { Url(String), Alias(String) }`.
- `RawMessage.files: Vec<RawFile>` and the matching public `Message` field; `RawProfile.image_48`, `image_72` and the public `User` field; same in `client.userBoot` users if present. `RawFile { id, name, title, mimetype, filetype, size, url_private, url_private_download, thumb_360, thumb_480, thumb_720, thumb_360_w, thumb_360_h, thumb_480_w, thumb_480_h, thumb_720_w, thumb_720_h, original_w, original_h }`, all optional but id.
Tests: `get_media_sends_cookie_to_slack_hosts_only`, `get_media_rejects_foreign_host`, `get_media_follows_redirect_within_allowlist_only`, `get_media_caps_size`, `get_media_error_hides_query_and_cookie`, `emoji_list_parses_urls_and_aliases`, `history_parses_files`, `users_info_parses_avatar`.
Acceptance: green, no real network, no secret or URL query in any error text.

### T2 core: media loader, disk cache, downloads, demo media. Model: opus
- [x] done
Files: new `crates/core/src/media.rs` (submodules if large), `crates/core/src/demo_media.rs`, `source.rs`, `sync.rs`, `lib.rs`, `crates/core/Cargo.toml` (sha2, hex, png, gif as normal deps), tests.
Interfaces:
- `SlackSource::get_media(url, max_bytes)` (default error).
- `MediaKey(String)` = URL or `demo:<name>`; `enum MediaState { Loading, Ready(Arc<[u8]>), Failed }`.
- Media service on the core runtime: `request(key)` dedups, max 6 concurrent, disk cache per ruling 3 (cap injectable), memory LRU 64 MB of encoded bytes. On completion bumps `media_generation` and calls the existing wake, without rebuilding message rows. A failed key may be retried after 60 s.
- `Command::LoadMedia(MediaKey)`; `Core::media(&MediaKey) -> Option<MediaState>`; `Core::media_generation() -> u64`.
- `Command::Download { channel, ts, file_id }`: finds the file on the loaded or stored message, cleans the name (no `/`, no `..`, no leading dot), writes to the downloads dir the app passed at start, ruling 6. `ViewState.downloads: HashMap<String, DownloadState { Running, Done, Failed }>`.
- Demo media for `demo:` keys, generated in code: avatars (PNG, coloured rounded square with a pattern per user), images (PNG at 4:3, 16:9, 3:4, 1:1), animated GIF `demo-dance` (8 frames, original drawing), static `demo-ship`.
Tests: `cache_hit_skips_source`, `cache_evicts_oldest_over_cap`, `cache_dir_holds_only_hashed_names`, `concurrent_requests_dedup`, `failed_fetch_retries_after_backoff`, `download_names_avoid_clash`, `download_name_is_sanitised`, `download_writes_to_given_dir`, `demo_gif_has_multiple_frames`.

### T3a core+store: avatars and files in data and rows, demo #design. Model: opus (schema change)
- [x] done
Files: `crates/store/src/{lib.rs,schema.rs,records.rs}` (users avatar url, messages files JSON, VERSION +1), `crates/core/src/{sync.rs,view.rs,rows.rs,model.rs,demo.rs}`, tests.
Interfaces:
- `MessageRow.avatar: Option<MediaKey>`, `MessageRow.files: Vec<FileRow>`; `FileRow { id, name, size_label, kind_label, preview: Option<ImagePreview { key, display_w, display_h }> }`. Thumb: the smallest of 360/480/720 that covers the display box at 2x; box per ruling 4, computed in core.
- Sidebar DM rows `avatar: Option<MediaKey>`.
- Demo: avatars for all demo users (`demo:avatar-<n>`), channel `#design` with 300 messages, an image file every third message, a non-image file card every tenth.
Tests: `row_has_avatar_key`, `image_file_preview_box_fits_360`, `preview_never_upscales`, `non_image_file_has_no_preview`, `size_label_formats` (e.g. "1.2 MB"), `files_survive_store_roundtrip`, `demo_design_channel_has_images`.

### T3b core: custom emoji. Model: sonnet
- [x] done
Files: `crates/store` (`custom_emoji` table, VERSION +1), `crates/core/src/{mrkdwn.rs,emoji_alias.rs,compose.rs,rows.rs,view.rs,sync.rs,source.rs,demo.rs}`, tests.
Interfaces:
- `SlackSource::emoji_list()` (default empty). Fetched at sync start, cached, refreshed once per launch.
- `EmojiRef.custom: Option<MediaKey>`; `NameLookup` gains a custom-emoji lookup (default `None`). Alias chains cycle-safe, max depth 5; an alias to a standard emoji resolves to its unicode.
- `RowKey` gains an emoji-list generation so rows built before `emoji.list` arrives rebuild once.
- `search_emoji(query, limit, custom: &CustomEmoji)`; the custom set exposed in `ViewState`.
- Demo emoji list: `demo-dance`, `demo-ship`, alias `vibing -> demo-dance`; used in `#design` texts and reactions.
Tests: `custom_emoji_alias_chain_resolves`, `custom_alias_to_standard_gives_unicode`, `alias_cycle_stops`, `rows_rebuild_when_emoji_list_arrives`, `search_emoji_includes_custom`.

### T5a core+store: drafts and recents. Model: opus (data carve-out)
- [x] done
Files: `crates/store/src/{lib.rs,schema.rs}`, new `crates/core/src/drafts.rs`, `sync.rs`, `view.rs`, `lib.rs`, `crates/app/src/ui/mod.rs` (only to call the moved key function), `docs/decisions.md`, tests.
Interfaces:
- store: `drafts(key TEXT PRIMARY KEY, text TEXT, updated_at INTEGER)`, skipped by the drop loop in `Store::init`, its `CREATE TABLE IF NOT EXISTS` runs on every open (ruling 10). `recents(channel TEXT PRIMARY KEY, opened_at INTEGER)` normal cache table, VERSION +1. `Store::{save_draft, delete_draft, drafts, touch_recent, recents}`.
- `DraftKey` equals the app's composer key: move `thread_composer_id` (`crates/app/src/ui/mod.rs` about line 699) into core as `composer_key(channel, root_ts: Option<&str>)` and use it from the app.
- `Command::SaveDraft { key, text }`, debounced in core (write 400 ms after the last edit for that key); `Core::flush_drafts()` blocking, for quit. Empty text deletes. A successful send deletes the key's draft. `ViewState.drafts: HashMap<String, String>` loaded at start. Sidebar row `has_draft` for channel drafts only. Opening a conversation calls `touch_recent`; `ViewState.recents: Vec<String>`.
- `docs/decisions.md`: new dated line for the drafts carve-out.
Tests: `drafts_survive_schema_bump`, `draft_empty_text_deletes`, `draft_deleted_after_send`, `drafts_load_on_start`, `draft_save_debounced`, `flush_drafts_writes_pending`, `recents_ordered_by_open`.

### T5b core: settings, jump matcher, notification rules. Model: sonnet
- [x] done
Files: new `crates/core/src/{settings.rs,jump.rs,notify.rs}`, `realtime.rs`, `model.rs`, `sync.rs`, `lib.rs`, `crates/core/Cargo.toml` (serde, serde_json), tests.
Interfaces:
- `Settings { zoom_percent: u16, theme: ThemeId, custom_sidebar: Option<Rgb> }`, `ThemeId` an enum of the ruling 13 names plus `Custom`; `Settings::load(dir: &Path) -> Settings`, `save(&self, dir: &Path) -> io::Result<()>` (ruling 11), `ZOOM_STEPS`, `zoom_in/zoom_out/zoom_reset`.
- `jump.rs`: `fn jump_results(query: &str, items: &[JumpItem], recents: &[String], limit: usize) -> Vec<JumpRow>` (ruling 9; no recents falls back to sidebar order). `ViewState` exposes the items (conversations plus users with a DM).
- `notify.rs`: `fn should_notify(msg, ctx: &NotifyCtx) -> Option<Notification { title, body, channel, thread_ts }>`, ruling 7, reusing `model::mentions`; hooked in `realtime.rs::on_message`; `Command::WindowFocus(bool)`; `Core::take_notifications()`. Demo live events notify only while the window is not focused, at most one per 30 s.
Tests: `settings_roundtrip`, `settings_corrupt_falls_back`, `settings_unknown_fields_ignored`, `zoom_steps_clamp`, `jump_empty_query_lists_recents`, `jump_no_recents_falls_back_to_sidebar_order`, `jump_subsequence_and_word_start_rank`, `jump_recent_breaks_ties`, `notify_dm_yes_own_no`, `notify_channel_mention_only`, `notify_open_focused_conversation_no`, `notify_body_plain_text_truncated`, `notifications_queue_drains_once`.

### T4a app: media handles, avatars, previews, file cards, bench. Model: sonnet
- [x] done
Files: new `crates/app/src/ui/media.rs` (key -> `rune::Image` map, `ImageCache` from the `AppSpec.setup` waker, GPU budget), `crates/app/src/main.rs` (setup, `settle_ready` until visible demo images are ready for `--snap`), `ui/{messages.rs,thread.rs,sidebar.rs,mod.rs}`, `crates/app/tests/{scroll_bench.rs,media.rs}`, `docs/reference/slack-ui.md` (new rows, marked derived).
Behaviour: missing media draws a placeholder of the final size (initial on a tinted square for avatars, an empty rounded box for previews), so nothing shifts; landing is instant (unprompted data). Requests `LoadMedia` once per key. Download button sends `Command::Download`, disabled while running, "Downloaded" when done. The bench loads the `#design` images before measuring (headless tests have no waker: load through `ImageCache` directly); ruling 16 ratio assert; numbers before and after in the report.
Tests: `avatar_requests_media_once`, `image_preview_reserves_final_size`, `download_button_sends_command`.
Acceptance: demo snaps (both themes) show avatars, previews and a file card; `scripts/check-snap` still passes; critique round passes.

### T4b app: custom emoji in text and reactions, animation pause. Model: sonnet
- [x] done
Files: `ui/{messages.rs,reactions.rs,media.rs,mod.rs}`, `main.rs` (`App::on_visibility` -> `Tx::set_animated_images_paused`), tests.
Behaviour: ruling 5. First check whether `El::inline_image` animates a GIF; if not, draw custom emoji in text as image elements in the text flow. Report what Rune lacked, if anything.
Tests: `custom_emoji_renders_image_when_ready`, `unknown_custom_emoji_shows_name`, `window_hidden_pauses_animation`.
Acceptance: snaps show `:demo-dance:` in text and a reaction; critique round passes.

### T6 app: drafts, Cmd+K switcher, zoom. Model: sonnet
- [x] done
Files: `ui/{composer.rs,thread.rs,sidebar.rs,mod.rs}`, new `ui/quick_switcher.rs`, `main.rs` (`App::on_quit_cleanup` calling `Core::flush_drafts`), tests `crates/app/tests/{drafts.rs,quick_switcher.rs,zoom.rs}`.
Behaviour: the app prefills a composer from `ViewState.drafts` only when its `TextEdit` does not exist yet; every edit sends `SaveDraft`. Pencil marker on channel rows with a draft. Cmd+K opens the switcher modal (ruling 9). Cmd = / Cmd + / Cmd - / Cmd 0 step zoom with `Cx::zoom(percent / 100)` and save settings (not in demo or snap).
Tests: `draft_prefills_new_composer_only`, `draft_saved_on_edit`, `switcher_opens_with_cmd_k_in_composer`, `switcher_enter_opens_conversation`, `switcher_esc_closes`, `zoom_steps_and_saves`.
Acceptance: snaps of the switcher and a draft row; critique round passes.

### T7a app: notifications. Model: sonnet
- [x] done
Files: new `crates/app/src/notify.rs`, `crates/app/Cargo.toml` (`rune-notify` git dep at the pinned rev), `ui/mod.rs`, `main.rs`, tests.
Behaviour: rulings 7 and 8. A `Notifier` trait: the real `rune_notify` sink only when `CLAUDECODE` is unset and not snap, test or headless; else a no-op or recording sink. The app drains `Core::take_notifications()` on each wake and sends `Command::WindowFocus` on focus change. Click: `rune_notify::bring_to_front()` and open the conversation (and thread).
Tests: `notifier_is_noop_under_claude_code`, `notification_click_opens_conversation` (recording sink).
Acceptance: no test or agent run posts a notification or raises a prompt.

### T7b core+app: themes and Preferences. Model: sonnet
- [x] done
Files: new `crates/core/src/theme.rs` (presets and custom derivation as hex data), `docs/reference/slack-themes.md`, `crates/app/src/ui/{theme.rs,mod.rs,prefs.rs (new),sidebar.rs,rail.rs}`, tests.
Behaviour: rulings 13 and 14. A preset replaces `frame`, `sidebar_*`, `hover_sidebar`, `rail_selected_tile`, `hover_rail` in light mode; in dark mode only `frame` and the selected-row fill (Slack's dark mode keeps a dark sidebar). Cmd , opens Preferences. Saved to settings (not in demo or snap).
Tests: core `custom_sidebar_derives_readable_text` (contrast >= 4.5), `presets_have_all_tokens`; app `cmd_comma_opens_prefs`, `picking_theme_saves_settings`.
Acceptance: snaps of each preset's sidebar and of Preferences; `check-snap` unchanged at the default theme; critique round passes.

### T8 app+core: emoji picker categories (#9), test-support feature (#13). Model: sonnet
- [x] done
Files: `crates/app/src/ui/emoji_picker.rs`, `crates/core/src/compose.rs` (grouped emoji data), app and core `Cargo.toml` (`test-support` feature, enabled through dev-dependencies: the app on `slack-core/test-support` and on itself), `ui/mod.rs` and `sync.rs` (seams behind `#[cfg(feature = "test-support")]`, phase 2 seams included).
Behaviour: ruling 15, sizes from slack-ui.md "Emoji picker popover". No `required-features` (it would skip the seam tests in `cargo test --workspace`).
Tests: core `emoji_groups_include_custom_first`; app `picker_tab_jumps_to_section`, `picker_footer_shows_hovered_name`.
Acceptance: `cargo test --workspace` still runs the seam tests; plain `cargo build -p rusty-slack` builds without them; critique round passes. Commit closes #9 and #13.

T8 round 1 (4b449a3), grade D, fix wave open: blocker custom emoji drawn as overlapping `:name:` text in picker cells and footer; majors: 10 tabs overflow the row, grid not virtualized (about 1,900 clickable cells rebuilt on each hover), `RecordingNotifier` not behind `test-support`; minors: slack-ui.md Size row and theme.rs footer comment stale, footer re-searches instead of storing the hovered `EmojiRef`. Critique also: no active-tab state, dark hover faint, wide glyph clips.

Review log · T8: round 1 grade D, all fixed in 4c828ea; round 2 verified all fixed, grade A. Critique round 2 pass with minors (tab row left-aligned, 22 px right gap vs 17; tabs dimmed during search; search popover 12 px shorter), first one goes to T8b.

### T8b app: release `--snap` hang. Model: sonnet
- [x] done
Reported by the coordinator (README work on main, ad543ea): a release binary run with `--snap` and `RUSTY_SLACK_DEMO=1` hung, wrote no PNG, and may have opened a window. Diagnose to the cause and fix: a snap finishes headless in release too, never opens a window. Test: a release-mode snap run in the fast gate or a test that pins the cause. Done together with the T8 review fix wave.

Closing review round 1 (1182cd6..bf31352): correctness 1 blocker (release `tooling` lets `--inspect-socket`, `--window-script`, `RUNE_INSPECT_SOCKET` etc. drive a real signed-in session; guard only knew capture flags) + 1 minor (`demo_downloads` treats `--demo` as headless); architecture A- with 5 minors (theme.rs picker doc comments misplaced; `Client::with_media_http` seam not behind a feature; headless detection in four places; group DM tile label decided in two app files; app-side media retry clock duplicates core's). Fix wave open.
- Closing fix default · `tooling` is off in default release builds; an app cargo feature `snap` turns it on for release snaps and the bench; release `--snap` without it fails fast with a clear message. The startup guard refuses every Rune tooling flag and `RUNE_INSPECT_*` env without demo, in all builds · alt: tooling always on in release with a full guard · cost: one feature flag.
- Closing fix default · App media retry clock left as is, filed as a follow-up issue (a refactor of `ui/media.rs`, which needed three fix rounds in T4a).
- Closing fix · The guard refuses every flag in Rune's tooling table (listed in `startup.rs`, a test checks it against `rune::tooling::flags()`), so `--theme`, `--help` and the like also need `--demo`; any such flag makes the run headless (no notifications, no downloads folder). `State::launch` no longer checks `--snap`: a headless run is demo only and never reaches it. The scroll bench runs without the `snap` feature (it uses the headless Runtime, not the flags).

### T9 docs and close
- [ ] done
`docs/review-later.md`: `## Phase 2 defaults` (one line per ruling plus implementer defaults) and phase 2 live-check steps; follow-up issues (mute flag, any others) via `gh issue create`; delete this plan file. Done by the last fix wave's implementer together with landing.

## Checks

- Visual tasks (T4a, T4b, T6, T7b, T8): after the task, a fresh `my-reviewer` critiques demo snaps (both themes, `scripts/run --demo --snap`, scenes test) against `/Users/casper.verswijvelt/rusty-slack/reference-shots/` and `docs/reference/slack-ui.md`; fixes go to a fresh implementer.
- Review: one reviewer per task (Opus), then a closing review over the branch (correctness, architecture) since this touches data and security.
- Look checks need only headless snaps on this Mac. Animation and notifications are Casper's live check.

## Rulings log (added during the run)

- T1 · Media uses a second HTTP client with no default cookie; the `d` cookie is added per request, Slack hosts only, rechecked per redirect hop. Only subdomains of the Slack domains match, URLs with userinfo are refused.
- T1 · Public type `slack_api::File`; `User.avatar_url` = `image_72`, else `image_48`. `client.userBoot` has only the self user.
- T1 review · Gravatar default avatars redirect to `i0/i1/i2.wp.com`: allowed without cookie. `get_media` returns `Media { bytes, content_type }` so T2 can reject Slack's HTML login page. Media timeout is connect + idle read, not total.
- T1 review followup · cookie goes to any `*.slack.com` host incl. other workspaces' subdomains (ruling 2 as written) · alt: restrict to the team's own host plus files/edge hosts · cost: small.
- Review log · T1: round 1 one major (tombstones) + 5 minors, fixed in 348c55b; round 2 all fixed, grade A.
- T2 · `start`/`launch` take `downloads: Option<PathBuf>` (app passes None until T4a); tests use `MediaOptions { cache_dir, cache_cap_bytes, downloads_dir }`. Images max 16 MB, downloads max 512 MB held in memory while saving. Name rules: `/ \ :` and control chars become `_`, number before the last dot, 200 bytes max. `Model` keeps a stopgap file index by (channel, ts) until T3a stores files (replaced in T3a by the stored files). App must re-request media whenever `Core::media` returns None (evicted or sent before launch).
- T2 review · Downloads get the macOS quarantine flag (`0081;<hex time>;Rusty Slack;`, set with libc `setxattr` on the part file before it is hard linked under the final name). Memory LRU cap in `MediaOptions.memory_cap_bytes` (default 64 MB). Minor closed unfixed: downloads are held in memory up to 512 MB, since streaming to disk needs a new slack-api call.
- Review log · T2: round 1 two majors (quarantine flag, untested memory LRU) + 5 minors, fixed in df8817f; round 2 all fixed, grade A. Open minor for review-later: a Downloads folder on exFAT or a share without hard links or xattrs makes downloads fail cleanly (alt: renamex_np fallback, about 5 lines).
- T3a · Store `FileRecord { .., thumbs: Vec<ThumbRecord { size, url, w, h }> }` as JSON in `messages.files`, `users.avatar_url`; VERSION 4. `Store::message(channel, ts)`; `Command::Download` looks on the loaded copy, then the cache. `NameLookup::avatar` (default `None`). Preview from the original size, else the largest thumbnail's; no size known: card. No thumbnail: the original only for png, jpeg, gif, webp. Card name: title, else name. `size_label` 1024-based, one decimal below 10 ("1.2 MB", "340 KB"). `kind_label`: table by `filetype` (PDF, PNG, JPEG, Zip, Word Document, ...), else the mimetype family (Image, Video, Audio, Text), else "File". Message edits (`message_changed`) replace the files. Group DM rows get no avatar. Demo: #design images download their PNG; the PDF and zip cards fail (no bytes).
- T3a review · Core drops a `t` query parameter (file token) from every file and avatar URL before it reaches SQLite or a `MediaKey`; fetching uses the `d` cookie. A changed message without files (`message_replied` sends a partial parent) keeps the known files.
- Review log · T3a: round 1 one major (message_replied wiped files) + 5 minors, fixed in e3b1583; round 2 found a new major in the fix (deleted only file kept), fixed in 6d60e12 (`Message.files` is `Option`), verified fixed. Grade A.
- T5a · `composer_key` (core, `drafts.rs`): channel id, or `<channel>:<root ts>`. `Command::FlushDrafts(ticket)` (hidden) carries `Core::flush_drafts` through the command queue, so it follows every `SaveDraft` sent before it; waits at most 1 s. A send deletes its draft only when the composer had no edit after the send (edit generation). Store write errors on drafts show the cache error status; recents write errors are dropped. Recents keep the newest 50 (store prunes on touch), ordered by open time, later touch wins a tie. A failed draft write stays pending (retried on the next debounce tick and at flush). An in-memory cache fallback shows "Cache unavailable: drafts will not be kept." once, after the first sync. Demo draft on #general.
- T5a review default · A send keeps the stored draft until the post succeeds (deleted then, using the generation recorded at Send time); the app clears the composer on Send without sending SaveDraft(""). A quit during a send shows that text as a draft on next launch · alt: drop the draft at Send · cost: small.
- Review log · T3b: round 1 two majors (emoji fetch cancel, custom-first ranking) + 4 minors, fixed in e32bd26; round 2 all fixed, grade A. Open: `emoji_list_retries_after_failure` can flake if the refused connect returns late (fix in T5b: make the fake fail deterministically).
- Review log · T5a: round 1 one blocker (retry deleted newer draft) + one major (failed draft write lost) + 6 minors, fixed in 53e352f; round 2 all fixed, grade A.
- T5b defaults · `Rgb(u8,u8,u8)` as an array in settings.json; zoom clamped 50 to 200 on load; jump items via `ViewState::jump_items()` from sidebar rows; core assumes focused until `WindowFocus(false)`; unknown author "Someone"; unknown channel title `#<id>` until synced.
- Review log · T5b: round 1 two majors (first DM never notified, copied naming) + 3 minors, fixed in 721b92d; round 2 all fixed, grade A. Carry to T7a: a message delivered twice (same ts, e.g. after reconnect) notifies twice; skip notify when the ts is already known.
- T4a defaults · No hover download on image previews (card only); failed download shows "Retry"; `scripts/run` appends `--settle` to `--snap`; Rune's `Image::is_ready()` stays false headless, readiness = size known or error.
- T4a review default · Demo run by a human downloads to ~/Downloads (generated bytes); under Claude Code, snaps and tests there is no downloads folder and the button renders disabled.
- T4a fix round · Demo Download: a human run (no arguments, no `CLAUDECODE`) passes `~/Downloads`; `--snap`, agents and tests pass none, and core's `ViewState.can_download` renders the button disabled. Demo PDF and zip serve generated bytes. Preview max is 288 design units (360 px at 100%); file card is 288 wide, 36 tile inset 12 (60 tall, was 56: the critique's inset wins over ruling 4's derived height). Group DM tile counts the people including you. Message header offsets (name cap 3 under avatar top, 22.5 baseline pitch, 24 to ascender) left as is: they contradict the measured 19.5 and 23 in slack-ui.md and would move the 42.5 row pitch `check-snap` pins.
- T4a fix defaults · File card 288 wide x 60 tall (inset 12 wins over ruling 4's 56); message header spacing left as is (critique's 22.5/24 contradict slack-ui.md's measured values and check-snap's 42.5 pitch); decoded image budget 64 MB, LRU, visible handles never evicted.
- T7a defaults · Real notifier built only in `main.rs` (`notifier_for`: `CLAUDECODE` unset, no `--snap`, `RUNE_NOTIFY` not `memory`, window handle); `State::new` always starts with the no-op. Click id carries `channel` and `thread_ts` as user info; click opens the channel, then the thread. Sound on. Unbundled macOS runs drop posts silently (`rune_notify::available` is false without a .app). Redelivery guard: last 256 notified (channel, ts) in the model. `Command::WindowFocus` is sent on every focus change.
- Agent note · Agent shells start in the main checkout: pass `--manifest-path /Users/casper.verswijvelt/rusty-slack-phase2/Cargo.toml` and absolute script paths.
- Review log · T4a: round 1 five majors + 5 minors + critique minors, fixed in 79924e6; round 2 two new majors in the eviction fix, fixed in eb06e33 and verified; critique round 2 and 3 pass. Grade A.
- T4b · Custom emoji in text are `:name:` text overdrawn by Rune's `El::inline_image` (animates, copy and search keep `:name:`); 22 px in text (`z(17.6)`), 16 px in pills; a failed emoji shows `:name:`. Rune lacked nothing.
- Review log · T4b: round 1 two majors (retry flicker, copy lost emoji) + 3 minors, fixed in 537d8dd; round 2 found copy still open (Rune does support it), fixed in c7b4ad5 and verified. Critique pass. Grade A.
- T6 defaults · Switcher 560 wide plain px, selected row accent blue with white text, Up/Down wrap, Cmd+K while open does nothing; emoji picker insert also saves a draft; a failed settings write is dropped silently; quit flush waits up to 3 s.
- T6 fix defaults · A channel row with a draft and a mention badge shows the badge, not the pencil. Rune has `El::shadow`, so the switcher gets the soft drop shadow (no Rune gap). Switcher rows no longer bold unread labels: only the matched characters are bold.
- T7b defaults · Preset swatches show the frame and sidebar colour (dark: the dark sidebar); `Custom` with no colour is Aubergine; the hex field takes six digits only (3-digit and 8-digit are errors), applies live on a valid value, empty shows no error; presets are listed 4 per row; Preferences sizes derived (`slack-ui.md`); Cmd , while Preferences is open does nothing; custom selected row is a lightness shift of the sidebar colour, presets keep Slack's active blue; scenes test takes `RUSTY_SLACK_ONLY=<substring>`. Rune: `row().wrap()` did not wrap the tiles, so rows are chunked by 4 in code; nothing else lacked.
- Review log · T7b: round 1 one major (duplicated modal guard) + 8 minors, all fixed in 380225d (`State::begin_modal`, `slack_core::effective_theme`, redelivery guard records every message seen); round 2 verified all fixed, grade A.
- T7b fix defaults · Hairline `border_strong` outline on all 12 custom swatches, not only the near-black one · alt: near-black only · cost: one condition.
- Disk guard · All builds use `CARGO_TARGET_DIR=/Users/casper.verswijvelt/rusty-slack/target` (shared with the main checkout). Both checkouts' path crates share artifact names: after building in the other checkout, run `cargo clean -p slack-api -p slack-store -p slack-core -p slack-auth` first.
- T8 defaults · Footer always present (empty until a hover), picker 48 taller · alt: show it only while previewing, which makes the popover jump · cost: none. Tabs stay but render disabled while searching · alt: hide them · cost: none. Tab jump is an instant `scroll_to_y` on offsets computed from the fixed row heights (Rune has no top-aligned scroll-to-key; `scroll_into_view` only reveals) · alt: sticky headers or measured offsets · cost: offsets must match the layout constants, the test pins it. "Custom" tab shown only when the workspace has custom emoji. Tab icons are one representative emoji per group. Each standard emoji appears once under its first shortcode. Search results unchanged (replace the sections).
- T8 fix defaults · Section header row is as tall as a cell row (26.4, was 22.4) so the virtualized grid has uniform rows and tab offsets stay exact. Search results (max 288) stay unvirtualized. Groups fixed at picker open. Failed custom emoji image shows the placeholder box, not `:name:`. Active tab uses the hover fill, set from the grid's scroll offset. Wide-glyph 2 px overdraw not done: cells do not clip, so nothing clips there. `:` alone is no search. Scenes: the composer picker scene now decodes images and hovers a custom emoji.
- T8b · Cause: a release Rune build without its `tooling` feature parses no Rune flags, so `--snap` went to the app args and a window opened (debug has tooling by default). Fix: `rune` with `features = ["tooling"]` in crates/app (cost: about 3.5 MB binary), `startup::demo_selected` accepts `--demo` as an alias of `RUSTY_SLACK_DEMO=1` and refuses any headless flag without demo (exit 2, before the Keychain). Settle was already bounded by Rune (`SNAP_SETTLE` 10 s, logs the timeout); no per-media log added (alt: log unsettled keys, small). Emoji tab row centred; dimmed tabs already go through `clickable` with `None`.
