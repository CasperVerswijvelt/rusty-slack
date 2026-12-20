# Phase 10: hardening before live testing

Branch `feat/phase-10` (worktree `/Users/casper.verswijvelt/rusty-slack-wt/phase-10`), cut from main at 002b066. Lands on main by the contract's Landing line. Casper is away: defaults go under "Phase 10 defaults" and are reviewed when he is back.

## Scope

In: #54 (files.share for broadcast replies with files), a narrow update notice (#59 part), accessibility (VoiceOver labels and roles, F6 sections, focus rings, tab order, Increase Contrast), follow-ups #60, #62, #63, #64, #65, #66, memory and startup measurements with fixes, README at close.

Out: auto-install (needs signing, #59 stays open for it), anything labelled `needs-live-slack`, #26 (see defaults), new feature surface.

Small fixes in code a task already touches are in scope. Unrelated or large finds become issues.

## Rules for every task

- Tests never hit the network (wiremock or fakes). No secrets in logs, errors, fixtures or SQLite.
- Never run `scripts/run` with a window, never slack-live, never read `~/Library/Application Support/rusty-slack`. Headless demo only.
- Only `crates/app` uses Rune. No logic in `app`: decisions live in `slack-core` with tests.
- Tasks that touch `crates/app` run one at a time.
- Each worktree has its own target dir. `df -h /Users` before each wave; stop below 20 GB.
- Implementers run only the touched files' tests while iterating; the full gate runs once, at landing on main.
- Decide yourself: names, file split, copy wording within Slack's tone, test structure.

## Tasks

### T1 Split long test files (#60). Sonnet, three parts in sequence in the phase-10 worktree. Touches `crates/app/tests/ui_boundary.rs` (allowlist only)
- Goal: every test file under 800 lines; each part removes its files from `LONG_TEST_FILES` in `crates/app/tests/ui_boundary.rs`.
- Layout: one binary per suite, as `ui_boundary.rs:91-92` and `crates/core/tests/sync/` require: `tests/<suite>/main.rs` plus topic modules. Move tests verbatim, no behaviour change.
- Acceptance per part: same test count per crate before and after (`cargo test -p <crate> -- --list 2>/dev/null | grep -c ': test$'`), all pass, `ui_boundary` passes.
- T1a: `crates/slack-api/tests/{client,gateway}.rs`, `crates/store/tests/store.rs`. [x] done
- T1b: `crates/core/tests/{read_state,core,views,section_writes}.rs`. [x] done
- T1c: `crates/core/tests/{activity,uploads,content,later}.rs`; empty allowlist; closes #60. [x] done

### T2 slack-live pacing (#65, #66). Model: opus. `tools/slack-live` only
- #65: a stored stamp in the future is clamped to `now`, so a backward wall-clock step never stalls a call for longer than one gap.
- #66: `admit()` in `tools/slack-live/src/pace.rs` returns a guard holding the pace lock; the runner (`tools/slack-live/src/runner.rs`, around `attempt`) keeps it through send and response and drops it before `pacer.limited()`, which re-locks the same file (flock on a second handle in one process would deadlock).
- Tests (in `tools/slack-live/tests/`, no network; plant a future stamp by writing `pace.json`): `future_stamp_is_clamped_to_one_gap` (a stamp an hour ahead waits at most one gap), `lock_is_held_until_send` (a second process cannot admit while the first holds the guard; sends are at least one gap apart). Existing `calls_are_paced_across_processes` stays green.
- Closes #65, #66.
- [x] done

### T3 Update check logic (#59 narrow). Sonnet. `crates/slack-api`, `crates/core`
- Goal: know when a newer published release exists.
- `crates/slack-api/src/releases.rs`: `pub struct Releases` owning its own small reqwest client, `Releases::new(base: Url)`, `pub async fn latest(&self) -> Result<Option<Release>>` calling `GET {base}/repos/CasperVerswijvelt/rusty-slack/releases/latest` (GitHub only returns published, non-draft, non-prerelease releases there); `Release { tag: String, html_url: String }`; 404 means `None`. Own small reqwest client (https only, loopback allowed under `test-support`), a `User-Agent` header, 10 s timeout, no Slack token or cookie ever.
- `crates/core/src/update.rs`: `pub fn newer(current: &str, tag: &str) -> bool` (strips a leading `v`, numeric semver compare, a malformed tag is never newer). `pub struct UpdateChecker` with its own thread and tokio runtime (no app-global view exists; the app reads per-workspace `Core::view()` only), built from an injected fetch (`Box<dyn Fn() -> BoxFuture<Result<Option<Release>>>>` or similar) so core tests need no network; `UpdateChecker::start(current: &str, fetch)` checks at launch and then every 24 h; `notice(&self) -> Option<UpdateNotice>`; `dismiss(&self, version: &str)` hides that version for this run (memory only). `UpdateNotice { version: String, url: String }`; `url` must start with `https://github.com/` or the notice is dropped. Current version is `env!("CARGO_PKG_VERSION")`.
- Started only from `crates/app/src/main.rs` (`app.init`) with a real account, never from `State::launch`, so app tests stay offline. Off in demo and when `RUSTY_SLACK_NO_UPDATE_CHECK` is set. T3 adds the start call in `main.rs` and an `Option<UpdateChecker>` on `ui::State`, nothing else in app (T6 draws it).
- Decisions log: one line for the daily anonymous GitHub check (D2).
- Tests: `slack-api/tests/releases.rs` with wiremock: `latest_release_parses_tag_and_url`, `latest_release_404_is_none`, `latest_release_bad_json_is_error`. `core/tests/update.rs`: `newer_compares_numeric_semver` (0.1.10 > 0.1.9, v-prefix, equal is not newer, malformed is not newer), `checker_publishes_notice_for_newer_release`, `checker_rechecks_after_a_day` (paused tokio time), `checker_drops_non_github_url`, `dismiss_hides_that_version_only`.
- [x] done

### T4 Core fixes #62, #63, #64. Model: opus. `crates/core` only. After T1
- #62: `remember` (`crates/core/src/sync/scheduled.rs:252`) also stores top-level scheduled messages, with `""` as `thread_ts` (no schema change). `find` maps `""` to top level and a missing row to unknown. Edit, reschedule and send-now of an unknown one refuse with a toast ("Edit this scheduled message in Slack") and never post top level; edit refuses before `edit_reached(Saving)` (or sets `EditOutcome::Failed`) so the editor never sticks on Saving.
- #63: a read-mark wish waits the full `Retry-After` when it is over `MAX_RETRY_WAIT`; a newer wish replaces the stale one but still waits until the limit ends. Never an early retry.
- #64: a rate-limited `catch_up` (`realtime.rs`) keeps the connected status and retries the whole catch-up once after `Retry-After`; a second rate limit stays connected and gives up quietly; a reconnect cancels the pending retry. Other errors behave as today.
- Tests: `scheduled_edit_without_thread_info_refuses`, `scheduled_reschedule_without_thread_info_refuses`, `scheduled_edit_known_top_level_still_works`, `rate_limited_mark_waits_full_retry_after` (paused time, no call before the wait), `rate_limited_catch_up_stays_connected_and_retries`.
- Closes #62, #63, #64.
- [x] done

### T5 Thread broadcast with files via files.share (#54). Model: opus. `crates/slack-api`, `crates/core`. After T1
- When a thread reply carries files and "Also send to channel" is checked: `getUploadURLExternal`, upload, `files.completeUploadExternal` without `channel` (files stay private), then `files.share` with `files` (csv ids), `channel`, `thread_ts`, `broadcast=true`, `comment` = the same wire text as today, `blocks` empty, `resharing_aware=true`, `client_msg_id`. Share is called right away (the web client waits for `file_created`; accepted under D1). Without broadcast the current single `completeUploadExternal` call stays.
- Interfaces: `complete_upload` in `crates/slack-api/src/methods/files.rs:72` takes `channel: Option<&str>` (and `CompletedUpload::from_json` copes with no channel), carried through the `SlackSource` trait and every impl. New `files_share(&self, args: FilesShare) -> Result<String /* file_msg_ts */>` next to it. `SlackSource::share_files` in `crates/core/src/source.rs` with impls in `source/client.rs`, `source/session.rs` (`SessionClient`, the signed-in path, must not fall to the `Unsupported` default), the demo source and test fakes. A `broadcast` field on `SendJob` (`crates/core/src/uploads.rs:135`) and `Post` (`crates/core/src/sync/uploads.rs`); `serve.rs:610` passes it.
- Share fails after completion succeeded: keep the completed ids; a retry goes straight to share, never completes twice. Local echo uses the completed files and marks the message as broadcast.
- Shape from `docs/reference/slack-web-api.md` (files.share entry). Lenient response parsing.
- Tests: `slack-api`: `files_share_sends_ids_channel_thread_and_broadcast` (wiremock asserts the form). `core`: `broadcast_reply_with_files_completes_without_channel_then_shares`, `reply_with_files_without_broadcast_completes_once`, `failed_share_restores_text_and_keeps_files`.
- Docs: a decisions.md line "Default while away" for `files.share` next to the other web-only methods (unprobed, a wrong shape shows an error).
- Closes #54.
- [x] done

### T6 Update available UI. Sonnet. `crates/app`. After T3
- Slack-style notice: a banner in the existing banner slot (`crates/app/src/ui/messages.rs` banner helper, which today takes one `fn(&mut State)` button; extend it to a link action plus a dismiss), lowest priority after offline, error and connecting, existing colour token (decide yourself): "A new version of Rusty Slack is available (vX.Y.Z)" with a "View release" link that opens the release page through `tx.open_url`, and a dismiss X (labelled for VoiceOver). Data comes only from the core notice.
- Demo snap check: `RUSTY_SLACK_DEMO_UPDATE=0.2.0` (read in `main.rs` next to `RUSTY_SLACK_DEMO_OPEN`, demo only, builds a fixed notice without network) with `scripts/run --demo --snap <scratchpad>/update.png` shows it, light and dark.
- No app logic tests (layout); core owns the tests.
- [x] done

### T7 Accessibility: sections, focus and tab order. Sonnet. `crates/app`. After T6
- Landmark roles so Rune's built-in F6 and Shift+F6 cycle (F6 follows tree order; inside a modal it does nothing): search in the top bar (`search`), rail (`navigation`, labelled "Workspaces"), sidebar (`navigation`, labelled "Channels and direct messages"), message pane (`main`), composer (`form`, "Message composer"), right sidebar or thread (`complementary`). Order matches Slack desktop's F6: top bar, rail, sidebar, messages, composer, right pane; if the tree order differs, use `landmark_entry` or note the order reached.
- Visible focus rings on every focusable control (Rune `focus_ring` / `focus_visible_within_ring`), no `no_focus_ring` on a control a keyboard user can reach unless an outer ring shows instead.
- Tab order follows the visual order inside each section; dialogs trap focus (`.modal`, which also returns focus on close); menus and popovers use `return_focus`.
- Rule test `crates/app/tests/a11y.rs`, headless on demo data via `rt.elements()` (`ElementInfo` role, accessible_name, focusable, focus_visible): `f6_cycles_landmarks_in_order` (F6 reaches each landmark in order and wraps; Shift+F6 goes back), `every_focusable_node_has_a_name` (no unnamed focusable node; starts with an allowlist of currently unnamed node ids that T8 empties), `dialog_traps_and_returns_focus` (open Cmd+K, Tab stays inside, Esc returns focus to where it was).
- [x] done

### T8a Accessibility: rows. Sonnet. `crates/core`, `crates/app`. After T7
- VoiceOver names and roles for rail tiles (workspace name, unread state), sidebar rows (channel name plus "unread", "N mentions", "muted", presence for DMs), section headers (`button`, `expanded`), message rows (author, time, text, reactions, "N replies").
- The text a row reads is built in `slack-core` view data (an `a11y_label` field or similar) with tests there: `sidebar_row_a11y_label_reads_unread_and_mentions`, `message_row_a11y_label_reads_author_time_and_replies`, `rail_tile_a11y_label_reads_unread`.
- Shrinks the T7 unnamed-node allowlist for these nodes.
- [x] done

### T8b Accessibility: controls, menus, dialogs, live regions. Sonnet. `crates/app`. After T8a
- Composer and its toolbar buttons, every icon-only button (`label` or `help`), menus (`menu`, `menuitem`), modals (`dialog` with a title label), toasts and banners (`status` live region, errors `alert`).
- Empties the T7 allowlist. Extend `crates/app/tests/a11y.rs`: `dialogs_have_dialog_role_and_title`, `toasts_are_live_regions`.
- If any role or property is missing in Rune, file an issue with the exact gap and leave that piece out.
- [x] done

### T9 Increase Contrast. Sonnet. `crates/app`. After T8
- Read `cx.system_increased_contrast()` next to `cx.system_dark()` in `crates/app/src/ui/window.rs` and pass it to the theme. A contrast pass in `crates/app/src/ui/theme.rs` raises, in light and dark: borders and dividers, secondary and tertiary text, to at least 4.5:1 text contrast and 3:1 for borders against their background (translucent tokens composited over their background first). Add a `Cx::focus_ring` call in `window.rs` for a wider ring when contrast is on. Disabled opacity (WCAG exempt) and custom sidebar palettes stay as they are.
- A rule test in `crates/app/tests/` computes the WCAG ratios of those tokens from the theme with contrast on (`increased_contrast_meets_ratios`, light and dark). Snap check with the flag forced through an env (`RUSTY_SLACK_FORCE_CONTRAST=1`, demo only).
- [x] done

### T10 Memory and startup budget. Sonnet. `crates/app`, `crates/core`. After T9
- Measure on a release build, headless demo:
  1. Peak RSS after start (one frame), `/usr/bin/time -l`.
  2. Peak RSS after opening 20 demo channels including the image-heavy ones (`#design`), with a Rune `--script` or a headless test harness; every image decoded.
  3. Time to first frame: demo start (demo has no cache), plus, if a headless run can load a generated cache file without an account, from that cache. Never read the app's data dir.
  Release headless runs need `--features snap` (`crates/app/src/startup.rs:131`).
  Run each 3 times, report the median.
- Look for leaks and waste: caches with no cap (core user map, presence, typing, `saved.rs` bodies, the app image map keeping bad entries), per-channel message vectors after leaving a channel, decoded textures. Fix what is clearly waste, with a test for any eviction logic in core.
- Bench: if the 20-channel RSS is stable within 10% over 3 runs, add an `#[ignore]` bench next to `scroll_bench.rs` that prints it (same style). No gate assertion.
- Scroll bench (`cargo test --release -p rusty-slack --test scroll_bench -- --ignored --nocapture`) stays within its recorded targets.
- Report the numbers; the README update is in plan close.
- [x] done

## Plan close
- README: features (accessibility, update notice), tech stack memory and startup rows with the T10 numbers labelled honestly, status "Phases 0 to 10 are done".
- docs/release.md "Not yet": auto-update keeps #59 (notice shipped, install needs signing).
- Comment on #59: notice shipped, auto-install still open. #26: comment and label `needs-live-slack`.
- Delete this plan, land on main, remove worktrees, branches, worktree targets and scratchpad shots.

## Phase 10 defaults
- D1 #54: use the web-only `files.share` for thread broadcasts with files, after a channel-less `completeUploadExternal`. Unprobed; a wrong shape shows the send error and keeps the text and files. Cost if wrong: the broadcast-with-files path fails until fixed.
- D2 Update check: GitHub `releases/latest` at launch and every 24 h, on by default, no opt-out setting yet (env only). Dismiss lasts for the run. Off in demo. Cost: one anonymous GitHub request a day; reversible.
- D3 Update notice placement: the message pane banner slot, below offline and connecting in priority.
- D4 #62: refuse with a toast when the thread is unknown rather than read the thread from Slack (no new web-only read). Top level is now recorded with `""`. Cost: every top-level message scheduled before this version (and any after a cache drop) must be edited in Slack; the scheduled-message feature is new and has no users besides Casper.
- D5 #63: wait the full Retry-After for a read mark, replaced by any newer wish.
- D6 #64: rate-limited catch-up stays connected and retries once after Retry-After.
- D7 #26 not built: it needs a live probe first; labelled `needs-live-slack`.
- D8 Increase Contrast raises borders, secondary text and focus rings only (WCAG 4.5:1 text, 3:1 borders).
- D9 Scheduled messages whose thread is unknown show Edit, Reschedule and Send now disabled, with the refusal toast as a backstop.
- D10 Sidebar and thread are Rune SplitView `region` landmarks (Rune fixes the pane role), not navigation and complementary; F6 order is unchanged.

## Open questions
None blocking.

## Rulings
- Plan review (clean reviewer) answered: T1 split in three, one binary per suite; T3 core checker with its own runtime, started from main.rs only; T4 uses `""` for top level; T5 covers SessionClient and the channel-less complete; T8 split in two.
- T3 review round 1: A (fed4645). Minors to fix in T6: update.rs:106 the 24 h wait uses a monotonic sleep that stops while the Mac sleeps (use wall-clock due time); update.rs:101 a failed check waits a full interval (retry within the hour).
- T2 review round 1: A- (0bb7749), 4 minors; fix wave e8c9faa; cross-process forward clock step left: processes share no monotonic clock.
- T1 review round 1: A, no findings (055d429, c3d0572, 4953834).
- T5 review round 1: D (134aae0), blocker: app gates dropped broadcast with files; fixed with the minor (orphan files) and the demo follow-up.
- T4 review round 1: D (80e6223), blocker: only counts() was covered in catch-up; fixed with both minors. Default: unknown-thread scheduled rows render Edit, Reschedule and Send now disabled (project rule), toast kept as backstop.
- T6 review round 1: A (8f486b6), 2 minors go to T7.
- T7 review round 1: A- (329bf88), 4 minors fixed in T8b.
- T5 review round 2: B (784c477), blocker fixed; new major: removal after a lost share reply deleted a posted file; fixed by deleting only after a definite refusal.
- T4 review round 2: A (5c544b2).
- T5 review round 3 verify: A (1b6aed2). Tidy wave fixed the two notes (scheduled known race, reshare refusal after a lost reply).
- T8a review round 1: A (d588aff), minor and label gaps fixed in T9.
- T8b review round 1: A- (84d0213), minors fixed in T10.
- T9 review round 1: A (0e54ace), 2 minors fixed.
- T10 review round 1: A (0d27b4a), minors fixed in the closing wave.
- Closing review round 1: correctness A, architecture A- (57b3cd3); all minors fixed in the closing wave except the review-later defaults section, done at plan close.

## Measurements
Machine: Apple M3, 24 GB RAM. Date 2026-12-20. Release build, `--features snap`, demo data (`RUSTY_SLACK_DEMO_LIVE=0`), headless, no window, no account. Peak RSS from `/usr/bin/time -l` (bytes in MB = /1e6).
- Start, one frame: `rusty-slack --demo --snap out.png`: 177.5, 177.6, 177.3 MB; median 177.5, spread 0.3. With `--settle` (README method): 180.3, 179.6, 179.7; median 179.7.
- 20 channels, real renderer: `rusty-slack --demo --script open20.json --start 13 --frames 1 --out dir --settle`. The script clicks sidebar row keys 0.6 s apart: the 12 sidebar conversations the demo draws with a key (CDEMOGEN, CDEMOFIRE, DDEMO1, CDEMOENG, CDEMODSN, CDEMORND, CDEMOANN, CDEMOHLP, CDEMOREL, DDEMO2, GDEMO1, CDEMOLNK), then 8 repeats. Runs: 181.0, 181.0, 181.6 MB; median 181.0, spread 0.6 (0.3%). With 40 opens: 183.0, 183.3, 183.0; median 183.0 (+2 MB for 20 more opens).
- Time to first frame: `rusty-slack --demo --first-pixels` `headless_ms`: 112.6, 111.5, 107.7 ms; median 111.5, spread 4.9. Of it `state_ms` about 70 (demo build and core start), GPU init 8, first frame cpu 21 to 22, readback 8 to 12. From a cache: not measured. A headless run takes demo data only and the cache needs an account's data dir, which is never read.
- Harness `crates/app/tests/memory_bench.rs` (Runtime without GPU, no painting, ps RSS): after 20 opens 117.8, 117.7, 117.5 MB (19 images decoded, 0 failed), second round +1.8, +1.4, +1.5; five rounds (same harness, release, then run with a `BENCH_ROUNDS=5` override since removed) +4.5 to +4.8 over the first (about 1 MB per round of 20 opens, from the nav history filling to its 50 cap for the first rounds, the rest not traced).
- Leak review: core model holds the open conversation's messages only; image map is budget-evicted (handles stay 19 over rounds); `typing_sent` is pruned on each send; presence, user map, `history_gen`, `downloads`, `saved.bodies` are bounded by workspace size and saved items. No clear waste found, no eviction added.
- Scroll bench (release): messages p95 0.89 ms, sidebar 0.01 ms, #design 0.34 ms against #firehose 0.89 ms.
- Growth trace (harness, release, 20 opens per round, live heap counted with a counting allocator): RSS 118.2, 120.2, 121.5, 122.5, 123.4 ... 137.6 MB over rounds 1 to 20, about +0.95 MB per round with no plateau; heap +0.9 MB per round, so it is live Rust heap, not allocator retention. Not per open: 60 invalidated frames with no clicks grow the same (+0.8 MB heap per round), refresh without frames does not grow RSS. A 200-node view with no app code (an investigation test, since removed) grows 2.3 MB per 60 frames, flat at 40.8 MB after about 1100 frames, so the retention is in Rune's runtime per committed frame (about 13 KB per frame with our view), not in a core or app map (nav history is capped at 50; the maps are bounded by workspace size). With our view it had not plateaued by 2400 frames (heap 42 to 72 MB). Nothing in this repo grows per open, so nothing was changed; the real renderer showed +2 MB per 20 more opens.
- Per-frame growth traced (dhat, an investigation test since removed, 600 vs 1200 invalidated demo frames, no clicks): live heap 39.9 to 48.2 MB, +8.3 MB per 600 frames (about 0.83 MB per 60 frames). Every growing site is Rune's thread-local `ElPool` (`rune-el/src/el/pool.rs`): parked `Vec<El>` child buffers (`push_child` pool.rs:503, bucket vecs at 4 sites, about 1.5 MB each per 600 frames, one more live block per frame) and the `exact_str_bufs` outer vecs (`park_exact_str_buf_no_sync` pool.rs:410). Not our keys or strings: no growing site is in app or core, and the retained blocks are empty recycled buffers. The pool is bounded (children 40 MiB, large children 16 MiB, exact strings 6 MiB, text specs 131072 entries) and fills toward those caps, which is why the trivial view plateaus (40.8 MB) and ours had not by 2400 frames. Rune trims it at rest (`trim_pool` from `Runtime::trim_unused`), the headless loop never rests. An investigation test (since removed): +0.7 MB per 60 frames over 1200 frames, then `rune::el::pool::trim_pool()` drops 46.0 to 29.4 MB. Not patched, no app change: not a leak, a bounded recycling pool; real-window behaviour at rest not measured.
