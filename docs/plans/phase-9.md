# Phase 9: CI confirm, snap check toolbar, follow-ups, packaging

Branch `phase-9` (worktree `/Users/casper.verswijvelt/rusty-slack-wt/phase-9`), off main 0a50a9b.
Casper is away: "Even after phase 1, just keep going and take defaults for your decisions, we can then go over them when i get back."
Defaults go to `docs/review-later.md` under `## Phase 9 defaults`.

## Rules for every task

- Commit on `phase-9` (or the task's own worktree branch when the task says so), one commit per task, plan tick in the same commit. Hooks run; never `--no-verify`.
- Each worktree uses its own `CARGO_TARGET_DIR` (`<worktree>/target`). Heavy runs through `~/dotfiles/claude/tools/heavy-slot` (exit 75: rerun the same command).
- Tasks touching `crates/app` run in sequence.
- No network in tests, no Keychain probe, no real notifications, headless only, never open the app or a DMG.
- GitHub: check `gh api rate_limit` first; CI runs checked at most once per 3 minutes, by one agent only.
- Run `df -h /Users` before each wave; stop under 20 GB free.

## Status

- CI run 50609964236 on 0a50a9b: macOS green; Linux and Windows FAILED in check-snap: dark snap "message row, continuation" measured 34.00 against 30.38 (light passes at 30.50). Tests all passed. T2 fixes the cause (first in W after T3a).
- CI run 50616408505 on phase-9 e72234f (after T2): green on macOS, Linux and Windows. Snaps kept as artifacts `snaps-<os>` (3 days).
- #54 waits for Casper (web-only `files.share`). #59 filed for auto-update.
- T1 result: #51 fixed (uncommitted in WC, test `late_set_snooze_after_resume_stays_resumed` in `crates/core/tests/dnd.rs`). #47: no race as described (no await between read and prune, current-thread runtime); real risk is Slack's list lagging after a schedule and pruning the new thread: T1b adds a grace window. #54: `files.completeUploadExternal` has no broadcast; only the web-only `files.share` does: a lasting choice, so #54 waits for Casper (left open).

## Issue triage

- Data loss or wrong answer (core): #47 scheduled-thread prune outside the lock, #54 Also send to channel dropped with files, #51 late setSnooze answer after Resume, #52 unaccepted @ trigger live 40 chars (extra edge calls), #42 bookmark events refetch without debounce, #43 http:// image URLs on Slack hosts.
- Flaky: #49 media.rs avatar_requests_media_once.
- UI: #55 bell glyph per level, #56 Dismiss link spacing, #57 list border lost after edit, #40 bookmarks More menu, #41 scheduled edit text and keyboard row actions.
- Refactor: #50 shared modal scrim, #58 split test files over 800 lines.
- Needs live Slack, left open with label `needs-live-slack`: #53, plus #8, #12, #29, #31, #37. #26 (section collapse sync) is out of this phase's range: left open.
- #39 folds into T2 (check-snap).

## Worktrees and order

Base wt `W` = `/Users/casper.verswijvelt/rusty-slack-wt/phase-9` (branch `phase-9`, app tasks in sequence here).
Side worktree off `phase-9` with its own target dir, merged into `phase-9` by M1 once done:
- `WC` = `/Users/casper.verswijvelt/rusty-slack-wt/p9-core`, branch `p9-core`: T1 then T5 (core only, no `crates/app`, no test file splits).

Disk: the main checkout's target is 33 GB and 53 GB were free at start, so only two worktrees build at once (W and WC) and every build sets `CARGO_INCREMENTAL=0`. T3 (packaging) runs in W in sequence.

Wave 1 in parallel: T1 (WC), T4 (W). Then W runs T3a, T3b, T2, T6, T7, T9a, T9b; WC runs T5, T8a. M1 merges `p9-core` into `phase-9`. Then W runs T8b, T10a, T10b. Then review, fix waves, landing (L), CI on main, release workflow dispatch on main (R).

## Tasks

- [x] T0 CI run 50609964236 on 0a50a9b green on all three OSes (orchestrator checks; on failure a fix task goes first in W).

- [ ] T1 (WC) Core sync data fixes. Model: opus.
  - #47 `crates/core/src/sync/scheduled.rs`: the scheduled-thread prune (around lines 115-120 vs 164-167) runs under the same model lock as the read it depends on, so a schedule landing between them keeps its thread. Test `scheduled_thread_survives_prune_race` (core tests): a schedule recorded between the list read and the prune keeps its `thread_ts` and posts as a reply.
  - #54 `crates/core/src/sync/uploads.rs`: "Also send to channel" (reply_broadcast) is honoured when files are attached in a thread. Test `thread_files_send_to_channel_broadcasts`: the mock server sees the broadcast flag on the files completion call (or the call Slack uses to share files into a thread; check the reference in `docs/reference/slack-web-api.md`).
  - #51 `crates/core/src/sync/dnd.rs`: a `setSnooze` answer arriving after a Resume (`endSnooze`) does not show paused again. Use a request generation: an answer older than the newest snooze command is dropped. Test `late_set_snooze_after_resume_stays_resumed`.
  - Acceptance: three tests fail before, pass after; `scripts/gate fast` green; core tests for touched files green.

- [ ] T5 (WC, after T1) Core calls and media. Model: opus.
  - #52 `crates/core/src/autocomplete/mod.rs` (`SCAN = 40` at line 28, loop at 82): an unaccepted `@` trigger stops being live after the first whitespace once the query has no local or remote match, with a hard cap of 24 chars (new constant), `@` only (`#` shares the loop, unchanged), so typing does not send an edge `users/search` per keystroke. Test `unaccepted_at_trigger_stops_searching`: N keystrokes past the cap send no search.
  - #42 `crates/core/src/sync/bookmarks.rs`: bookmark gateway events for one channel coalesce into one `bookmarks.list` call (per-channel pending flag in `bookmarks::on_event`, 500 ms trailing task; the delay is a constant the test can shorten, or the test uses `tokio::time::pause` if core tests already do). Test `bookmark_event_burst_fetches_once`: five events in 100 ms make one call.
  - #43 the r7 rule in `crates/core/src/rows/content.rs:121-132`: an `http://` image URL on a Slack host (`*.slack.com`, `*.slack-edge.com`, `*.slack-files.com`) has its scheme upgraded to `https://`, then r7 applies unchanged (so `files.slack.com` goes direct, other Slack hosts through the proxy). Update the r7 line in `docs/review-later.md` Phase 7. Test `http_slack_image_url_upgrades_to_https`.
  - Acceptance as T1.

- [x] T3a (W) Packaging, local: plist template, `scripts/run`, release profile, `packaging/linux/rusty-slack.desktop`, Linux PNG, `scripts/package`, local run. Model: sonnet.
- [x] T3b (W) Packaging, CI and docs: `release.yml`, `docs/release.md`, decisions line, auto-update issue (one `gh issue create`, rate limit checked first). Model: sonnet.
  Both T3 parts, details:
  - `packaging/macos/Info.plist.in`: the plist now in the `scripts/run` heredoc, with `@VERSION@` placeholders (filled from the workspace `Cargo.toml` version, in `scripts/run` and `scripts/package`), plus `LSMinimumSystemVersion` (11.0) and `NSHumanReadableCopyright`. `scripts/run` uses this template (one source of truth).
  - `packaging/macos/entitlements.plist`: hardened runtime entitlements for signing (only what wry's WKWebView needs; none if none needed, then no file).
  - Root `Cargo.toml`: `[profile.release]` with `lto = "thin"`, `codegen-units = 1`, `strip = true`, `panic` unchanged.
  - `scripts/package`: builds release `rusty-slack` and `rusty-slack-signin` (`-p slack-auth --features signin --bin rusty-slack-signin`), assembles `target/package/Rusty Slack.app` (both binaries in `Contents/MacOS`, `AppIcon.icns` in `Resources`), ad-hoc signs it (`codesign --force --deep -s -`) unless `MACOS_SIGNING_IDENTITY` is set (then signs with hardened runtime and the entitlements), builds `target/package/RustySlack-<version>-macos-<arch>.dmg` with `hdiutil create -format UDZO` (app plus an `/Applications` symlink), and when `APPLE_ID`, `APPLE_TEAM_ID`, `APPLE_APP_PASSWORD` are set, notarizes with `xcrun notarytool submit --wait` and staples. On Linux it writes `RustySlack-<version>-linux-x86_64.tar.gz` (both binaries, a `.desktop` file, a 512 px PNG icon); on Windows `RustySlack-<version>-windows-x86_64.zip` (both `.exe`). Never opens the app or DMG. Runs under heavy-slot.
  - The Linux PNG icon: commit `crates/app/assets/icon-512.png` made by `tools/make-icon` (`scripts/make-icon` drives `tools/make-icon`; extend it to also write the PNG).
  - `.github/workflows/release.yml`: on `push: tags: ['v*']` and `workflow_dispatch`. Matrix macos-latest, ubuntu-latest, windows-latest; same toolchain, apt packages and cache as `ci.yml`; runs `scripts/package`; uploads the artifact. macOS signing and notarization steps run only when the secrets are set (`MACOS_CERTIFICATE_P12` base64, `MACOS_CERTIFICATE_PASSWORD`, `MACOS_SIGNING_IDENTITY`, `APPLE_ID`, `APPLE_TEAM_ID`, `APPLE_APP_PASSWORD`; import into a temporary keychain). A final job, only on a tag, creates a draft GitHub release with the three files (`contents: write` on that job only). Pin third-party actions by sha as `ci.yml` does.
  - `docs/release.md`: how to cut a release (tag `vX.Y.Z`, the draft release), how Casper sets up the Developer ID certificate, app-specific password and the six secrets, how unsigned builds open (Gatekeeper: right-click Open, or on macOS 15 and later System Settings, Privacy & Security, Open Anyway; or `xattr -dr com.apple.quarantine`), and what the Windows and Linux artifacts are.
  - `docs/decisions.md`: one line for the packaging choice (lasting choice).
  - File a GitHub issue "Auto-update" (no auto-update yet; options: Sparkle, a GitHub releases check) and link it in `docs/release.md`.
  - Run `scripts/package` once on macOS; record the DMG size and the .app size in `docs/release.md` and in the task report. Do not run it in the gate.
  - Test (shell, no network): `scripts/package --check` or a gate-run check is not required; acceptance is the local run plus `plutil -lint` on the generated plist and `codesign --verify --deep --strict` on the app, `hdiutil verify` on the DMG.

- [x] T4 (W) Flaky #49 `crates/app/tests/media.rs avatar_requests_media_once`. Model: sonnet. Find the cause (suspected: `crates/app/src/ui/media.rs` refresh drops a pending ask when the generation moved), fix it in code, not by retry or longer waits. Acceptance: a deterministic test that reproduces the drop (forces the generation move) fails before and passes after; the original test passes 50 runs in a row under load (`cargo test -p rusty-slack --test media -- --test-threads=1` loop is fine, through heavy-slot).

- [x] T2 (W) Snap check covers the toolbar. Model: sonnet. `scripts/check-snap`, `docs/reference/slack-ui.md`, `docs/platforms.md`.
  - Replace the hardcoded `toolbar_h = 40` skip: locate the composer box (its border or fill colour per theme), take `list_bottom` from the detected composer top, and measure the format strip: strip height (31 x zoom) and icon pitch (25 x zoom, between ink centres, skipping the separator and chevron gaps) within tolerance, both themes.
  - Write any value the check needs and the doc lacks into `docs/reference/slack-ui.md` with units and axis.
  - Tolerance: the existing 1.0 px and `PLATFORM_TOLERANCE`.
  - #39: `core/src/demo/saved.rs` seeds saved rows and check-snap line 130 says they show. First check whether the snap shows a Saved for later label in the scanned column; if so skip it by the red bookmark colour and close #39 when the measurement changes; else comment on #39 why and leave it open.
  - Fix the stale `docs/platforms.md` table row that says Windows snaps are skipped (CI runs them with `PLATFORM_TOLERANCE`).
  - Acceptance: `scripts/gate full` snap part passes on the light and dark snaps; a deliberately shifted toolbar (a temporary theme constant change, reverted) makes the check fail, reported in the summary. If the toolbar cannot be measured reliably, record why in `docs/platforms.md` CI section and keep the skip with that reason.

- [x] T6 (W) Small UI fixes. Model: sonnet.
  - #55 header bell glyph per level: All messages bell, Just mentions bell with an `@` or the closest icon the app's set has, Muted bell-slash. Default if Slack's glyphs are unknown: those three.
  - #56 ephemeral Dismiss link: gap above the composer from a theme constant (8 x zoom default).
  - #57 list border lost after editing a message with a list in the rich editor: reproduce with a test, start in `crates/app/tests/composer_rich.rs` (or core, if the cause is in the Doc conversion), fix.
  - Acceptance: #57 test fails before, passes after; demo snaps unchanged elsewhere.

- [x] T7 (W) #40 Bookmarks bar More menu. Model: sonnet. `crates/app/src/ui/bookmarks.rs`; which chips hide is decided by a pure `split_visible(widths: &[f32], avail: f32, more_w: f32) -> usize` in `crates/core/src/bookmarks.rs` with a core test; the app measures widths and draws. Chips that do not fit go into a "More" chip opening a menu (`menu.rs`) listing the rest; each item opens its bookmark as the chip does. Test: a scene with 20 bookmarks in a narrow pane shows the More chip and the menu lists exactly the hidden ones.

- [x] T8a (WC) and - [x] T8b (W) #41 Scheduled messages: edit text and keyboard row actions. Model: opus.
  - Core: `Command::EditScheduled { id, doc }`, on the API path the existing scheduled code uses. Drafts path (`drafts.update` with new blocks, `client_last_updated_ts`): one call, a failure keeps the old text and shows an error. Documented trio path: schedule the new message at the same time first, then delete the old; if the delete fails both stay and an error shows (a duplicate, never a loss). Tests `edit_scheduled_replaces_message`, `edit_scheduled_failure_keeps_old_and_errors`.
  - Split: T8a (WC, after T5) the core command, demo source handling in `core/src/demo/scheduled.rs`, tests. T8b (W, after M1) the app part.
  - Edit keeps the same `post_at`; the editor follows the `schedule_modal` pattern. Reschedule keeps its current order.
  - App `crates/app/src/ui/views/scheduled.rs`: an Edit action opens the composer-style editor; Up/Down move a focused row, Enter opens a row action menu (Send now, Edit, Reschedule, Delete), all reachable without hover. Test: keyboard reaches each action in a scene test.
  - UI task check: user goal "fix a typo in a scheduled message or act on it without a mouse"; states: empty list, edit saving, edit failed (error toast), long text.

- [x] T9a (W) #50 Shared modal scrim, part 1. Model: sonnet. Add `modal::scrim` (scrim, surface, Esc, focus) to `crates/app/src/ui/modal.rs` and move `confirm`, `form_modal`, `link_dialog`, `schedule_modal`, `status_modal` to it. `confirm` already lives in `modal.rs` (line 209): only `scrim` is new. Behaviour unchanged: existing scene tests pass. Check the file list against every scrim copy (grep), covering any extra file in T9b.
- [x] T9b (W) #50 part 2: `forward`, `channel_browser`, `add_people`, `details/mod`, `prefs`. Close #50.

- [ ] M1 (W) Merge `p9-core` into `phase-9` (no fast-forward needed; resolve conflicts, fast gate). Model: sonnet.

- [x] T10a (W, after M1) #58 split `crates/core/tests/sync.rs` (4877 lines) into topic files under 800 lines, shared helpers in a `common` module. No test changed or lost (count before and after). Model: sonnet.
- [x] T10b (W) #58 split `crates/core/tests/realtime.rs` and `crates/app/tests/scenes.rs` the same way; add a rule test failing on a test file over 800 lines with an explicit allowlist of the other eight (`core.rs`, `views.rs`, `read_state.rs`, `section_writes.rs`, `activity.rs`, `uploads.rs`, `later.rs`, `content.rs`), file one issue for those, close #58. Model: sonnet.

- [ ] Review (my-review over `main..phase-9`), fix waves.
  - Round 1 at 1454abf (areas: correctness, security, architecture, UI; all findings sent straight to fix wave F1, no verify or judge):
    - Major: `crates/core/src/autocomplete/mod.rs:502` a dropped stale search answer runs `stop_if_dead`, closing an `@` list whose current query was never searched.
    - Major: `crates/core/src/sync/scheduled.rs:389` `edit` copies the create-then-delete tail of `reschedule`.
    - Minors: scheduled Save re-enabled after a partial success (duplicate risk); `scripts/package` dead entitlements branch; `modal::layer` unification partial (add_people, forward); module doc line in sync/scheduled.rs; `actions/checkout@v4` unpinned in release.yml (and ci.yml).
    - Follow-ups: thread unknown on edit or reschedule when the store row is gone (file issue); release job uses rust-cache with signing secrets (drop it); no checksums on release assets (add SHA256SUMS).
- [ ] L Landing (last implementer): rebase on main, `scripts/gate full`, README update (packaging: install from the DMG, Gatekeeper note, Phases 0 to 9), delete this plan, label the live-only issues, fast-forward main, push main.
- [ ] CI on main green on three OSes; R: `gh workflow run release.yml --ref main` once, artifacts build on three OSes (no tag, no release).
- [ ] Close: remove worktrees `W`, `WC`, `WP` and their branches and target dirs, scratchpad shots.

## Decide yourself

Names of private helpers, test file split boundaries, exact icon glyph choice from the existing icon set, copy for error toasts (plain sentence), debounce constants within the ranges above.

## Defaults (copy to docs/review-later.md "## Phase 9 defaults" at landing)

- D1 Packaging is our own `scripts/package` (plist template, `hdiutil`), no cargo-bundle or create-dmg dependency · alt: cargo-bundle or cargo-packager · cost: a script to swap.
- D2 macOS DMG is for the build machine's arch (arm64 on `macos-latest`) · alt: universal with `lipo` · cost: double build time in CI.
- D3 Windows ships a zip and Linux a tar.gz with a .desktop file; no MSI, AppImage or Flatpak, no embedded Windows exe icon · alt: installers · cost: per-format packaging work.
- D4 The release workflow makes a draft release on a `v*` tag; `workflow_dispatch` builds artifacts only · alt: publish directly · cost: one flag.
- D5 Bundle id stays `be.verswijvelt.rusty-slack` (from `scripts/run`) · alt: another id · cost: notification permission and Keychain access prompts reset.
- D6 Layout of new UI (More chip, scheduled row menu) follows Slack's pattern with no mockup round; Casper judges it at the phase live check · alt: mockup first · cost: a rework if he disagrees.

## Open questions

None yet.
