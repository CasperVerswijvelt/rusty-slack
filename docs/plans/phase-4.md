# Phase 4: clear the follow-up backlog

Branch `phase-4`, cut from main fa8030e. Casper is away: every open choice takes a default, written by the task that takes it under its own heading in `docs/review-later.md` "## Phase 4 defaults" (the choice, the alternative, the cost of changing it later). Nothing waits on him.

## Scope

In: #19, #2, #22, #15, #16, #18, #6 (test only), #10, #20, #21, #17, #3.
Closed on GitHub as already fixed on main in phase 3 (verified, tests pass; done): #1 (3b3c04f, 8d398ea; `mention_of_other_user_is_not_self`), #5 (035680c; `stale_history_response_dropped`), #11 (25b4e13, 8f7c6a1; `im_created_mpim_joined_im_close_parsed` and the `im_*` tests in `crates/core/tests/realtime.rs`), #14 (8f7c6a1, 738819e; `muted_channel_never_notifies`, `muted_dm_never_notifies`).
#6 was fixed by c563db6 but nothing pins it: T5 adds the test, the issue closes with that commit.
Out: #8 and #12 stay open (need Casper's session or a live Slack). No new features.

## Hard rules for every task

- Secrets only in the platform store and memory. Never in logs, errors, panics, fixtures, SQLite.
- Tests never hit the network (wiremock or fakes). Agents never write to Casper's workspace and never run the Keychain probe, `slack-probe` or the sign-in helper.
- Headless only: no windows, no real notifications. `scripts/run` only with `--demo --snap`.
- Logic in `slack-core`, Rune only in `crates/app`, motion tokens only in `ui/motion.rs`. A control without a working action renders disabled.
- A bug fix first adds a regression test that fails on the unfixed code, then fixes it.
- Each lane worktree has its own target dir: `export CARGO_TARGET_DIR=<lane worktree>/target` in every cargo command. Heavy runs (test suites, full builds, `scripts/gate`) go through `~/dotfiles/claude/tools/heavy-slot` (exit 75: rerun the exact same command). Never `--no-verify`. Warm the build with `heavy-slot scripts/gate fast` before `git commit`, so the pre-commit hook returns fast; a long command never shares a call with a commit.
- `df -h /Users` before a task; stop and report below 20 GB free.
- Defaults: a worker meeting an unsettled detail takes the smallest reversible choice, writes one line under its task heading in `docs/review-later.md` "## Phase 4 defaults" (`- Phase 4 · <choice> · alt: <alternative> · cost: <cost of changing later>`) and lists it in its report.

## Lanes and landing

Two lanes, each one worktree reused for its tasks, each task on its own branch `p4/<task>` cut from the current `phase-4`:
- Core lane, `/Users/casper.verswijvelt/rusty-slack-wt/core`: T1, T2, T3, T4, T7a. Only these touch `crates/core/src/sync.rs`.
- App lane, `/Users/casper.verswijvelt/rusty-slack-wt/app`: T5, T6a, T6b, T7b, T8, then T9 (after T4 and T7a landed), then T10 (last).

Before any task: `docs/plans/phase-4.md` and the empty `## Phase 4 defaults` headings in `docs/review-later.md` are committed on `phase-4` (step 0), then the core worktree switches to its task branch, so `phase-4` is checked out nowhere.

Land a task (the implementer that did it or its last fix wave): tick its box in this file inside its last commit, `git rebase phase-4`, `heavy-slot scripts/gate fast` green, then fast-forward `phase-4` with `git push . HEAD:phase-4` from the lane worktree (`phase-4` is checked out nowhere). If that is not a fast-forward, rebase again. Review fixes land the same way on a fresh `p4/<task>-fix` branch. The full gate runs once, at phase close.

Each task gets one review (one Opus reviewer covering every area, then the judge) over its landed range on `phase-4`. Results go in the task's `Review:` line.

## Tasks

### T1 · Drafts survive quit during a slow first sync (#19) · Core lane · Model: opus

- [x] T1 landed. Review: B round 1, round 2 one major, fixed and verified (A).

Goal: a draft sent with `Command::SaveDraft` before `Core::flush_drafts` is on disk when `flush_drafts` returns, even when the core thread is busy (slow Keychain read before `run()`, slow first sync) or has not started serving.
Files: `crates/core/src/sync.rs` (`Core::send`, `Core::flush_drafts` near :746, `Shared` near :316, `FLUSH_WAIT` :43, `cache_path` :838), `crates/core/src/drafts.rs`, `crates/store/src/lib.rs` (`Store::open`, `save_draft` :267).
Approach (default): mirror unsaved drafts in `Shared` on the caller side (`Core::send` records `SaveDraft { key, text }` before it queues the command; `Command::SaveDraft` keeps its shape, so no app change). The worker clears a mirror entry when the text it wrote (or deleted, for empty text) for that key equals the mirrored text, and `drafts::sent` clears the entry too. `flush_drafts` first asks the worker as today; if the worker has not answered within `FLUSH_WAIT`, it writes the mirrored entries itself through its own `Store::open(cache_path)` connection (busy timeout covers a worker mid-write), never touching a store whose team is signed out (the signed-out flag moves from `Ctx` into `Shared`). `Shared` holds `Option<PathBuf>` for the cache file, set in `launch_team` and `start(Source::Session)`, `None` for `launch`, demo, `start_with` and in-memory stores. `wait_without_session` (`sync.rs:772-785`) today drops `SaveDraft` and acks `FlushDrafts` at once: there it writes the mirror into the store it holds before acking. Demo and in-memory cores have no file: nothing to write. Keep total quit wait bounded (one second per core plus the direct write).
Tests (`crates/core/tests/sync.rs`, reuse `Fake` gates, `SlowSessions`/`ScriptedSessions`, `file_store`, `stored_drafts`):
- `flush_before_session_loaded_writes_draft`: `launch_team` with its Keychain read held (`SlowSessions`); `SaveDraft` then `flush_drafts`; after it returns, the draft row is in the cache file. Fails before the fix.
- `flush_while_core_thread_blocked_writes_draft`: a fake whose boot call blocks the core thread synchronously (`std::thread::sleep` inside the source call, not an async gate, which would not block `serve`); same assertion. Fails before the fix.
- `draft_saved_while_keychain_unreadable`: the `wait_without_session` state writes the draft.
- `flush_does_not_resurrect_sent_draft`: a draft cleared by a later `SaveDraft` with empty text (or a send) is not written back by the direct path.
- Existing draft tests stay green, including `keychain_read_failure_is_an_error_not_sign_in` (`tests/sync.rs:1253-1258`, flush under 500 ms).
Acceptance: the four tests pass, `cargo test -p slack-core` green.

### T2 · Refresh cached user names (#2) · Core lane · Model: opus

- [x] T2 landed. Review: B round 1, all fixed; round 2 passed (A).

Goal: a changed display name, real name or avatar shows without clearing the cache.
Default: (a) parse the gateway `user_change` event (documented RTM shape: `{"type":"user_change","user":{...same object as users.info}}`, lenient) and apply it to the store and the in-memory users, then publish; (b) a cached user is refetched with `users.info` once per app run, in the background, the first time it is shown, while the cached name shows meanwhile: a per-run `refreshed` set in `Ctx` covers every user shown, including those `load_cache` (`sync.rs:870-873`) already put in `model.users`; one background queue, at most `USER_FETCHES` at once. No schema change, no `users.list`. Exact `user_calls` counts in existing tests (`tests/sync.rs:651`, `:762` and any other) may be updated for the background refetch; list each in the report.
Files: `crates/slack-api/src/gateway/events.rs` (new `Event::UserChange(User)` and its `parse` arm), `crates/core/src/realtime.rs` (`handle_event`), `crates/core/src/sync.rs` (`Ctx::known_users` :1064, `add_users` :1104, `fetch_users` :2093, `USER_FETCHES`).
Tests:
- `user_change_parsed` (`crates/slack-api/tests/gateway.rs`, hand-written fixture with `U1` placeholders).
- `user_change_updates_name` (`crates/core/tests/realtime.rs`): a row's author name changes after the event, store row updated.
- `cached_user_refetched_once_per_run` (`crates/core/tests/sync.rs`): a user in the store is shown from cache at once, then `users.info` is called once and the new name shows; a second need in the same run makes no call.
Acceptance: tests pass, no blocking wait on the refetch, `users.list` never called.

### T3 · Sign-out deletes the workspace's media (#22) · Core lane · Model: opus

- [x] T3 landed. Review: A round 1 (2 minors), fixed.

Default: media cache per team, `<data dir>/media/<team id>/` (team id kept to letters and digits, as `cache_path`), 300 MB cap per team; sign-out removes that folder (errors ignored) with the cache file; flat files left directly in `<data dir>/media/` by earlier builds are deleted once at launch (the cache is disposable). Demo keeps no media on disk, as today; `Core::launch` (tests only) gets no disk media; the legacy cleanup runs once in `launch_all`. `MediaCache` gets a closed flag, set by sign-out before the folder is deleted, after which disk writes are dropped, so an in-flight fetch cannot recreate the folder (`disk.rs:39` `create_dir_all`).
Files: `crates/core/src/sync.rs` (`media_options` :829, `forget_team` :794, the launch paths that know the team), `crates/core/src/media/disk.rs`.
Tests:
- `sign_out_deletes_team_media_only` (`crates/core/tests/sync.rs`, two teams; extend the `sign_out_deletes_session_and_cache_file` setup): the signed-out team's media folder is gone, the other team's files stay. Fails before the fix.
- `legacy_flat_media_removed_at_launch`.
- `media_write_after_sign_out_dropped`: a fetch held by a gate finishes after sign-out; the folder stays gone.
- `cache_dir_holds_only_hashed_names` (`crates/core/tests/media.rs`) updated for the team folder.
Acceptance: tests pass; `sign_out_in_demo_touches_nothing_on_disk` still green.

### T4 · Streamed downloads with a no-hard-link fallback (#15, #16) · Core lane

- [x] T4 landed. Review: B round 1 (2 majors, 3 minors), all fixed; round 2 pending.

Goal: a download streams to its part file (no whole file in memory) and succeeds on a folder without hard links or xattrs.
Default: `slack_api::Client::download_media(&self, url, max_bytes, dest: &Path) -> Result<Option<String> /* content type */, MediaError>` (name free) reusing the redirect and allowlist loop of `get_media` (`crates/slack-api/src/client.rs:132`) and `response.chunk()`, writing to the part file; an HTML content type is rejected before any body is written unless the file itself is HTML (pass the file's mimetype or an `allow_html` flag, as `download.rs:69` decides today); cap 1 GB (Slack's upload limit), over it the part file is removed and the download fails. On `SlackSource` (`crates/core/src/source.rs` :81, :201, :314) a default method buffers through `get_media` and writes the file, so the demo and test fakes stay unchanged; `Client` and `SessionClient` override it with the streaming call. Writing must not block the core's current-thread runtime (tokio fs or `spawn_blocking`). In `crates/core/src/media/download.rs`, `claim` falls back, on a hard-link error other than `AlreadyExists`, to creating the final name with `create_new` and copying the part into it, then removing the part, and sets quarantine again on the final file; a quarantine `setxattr` failing with `ENOTSUP` is ignored.
Tests:
- `download_media_streams_to_file`, `download_media_rejects_login_page`, `download_media_over_cap_fails` (`crates/slack-api/tests/client.rs`, wiremock).
- `claim_falls_back_without_hard_links` (unit in `download.rs`, a seam that makes the link fail) and `download_numbering_kept_in_fallback`.
- Existing `crates/core/tests/media.rs` download tests stay green.
Acceptance: tests pass; `get_media` and the image path (`MEDIA_MAX` 16 MB in `crates/core/src/media.rs`) untouched.

### T5 · Emoji picker glitches (#18) and the sign-in text pin (#6) · App lane

- [x] T5 landed. Review: D round 1 (2 majors: #18 not reproducible); fix reverted the picker code, #18 to close as not reproducible.

#18 in `crates/app/src/ui/emoji_picker.rs`: (1) the footer drops `hovered` when its row leaves the virtual window (scroll handler :243 or the row range); (2) a tab click sets the active tab to the clicked one and keeps it until the user scrolls: a pinned `(tab, target offset)` makes the scroll events of the jump itself, including the clamped maximum offset, keep the clicked tab; a scroll to any other offset clears the pin. The tab jump also fires `on_scroll_offset_state` (:243). Keep the decision as small pure functions in the same file, unit-tested.
#6: a test that `end_signin(&HelperFailed("<detail>"))` leaves exactly `signin::FAILED_TEXT` on screen and never the detail (the `data_dir()` error path cannot be forced safely; not tested).
Tests: `picker_footer_clears_when_row_scrolls_away`, `picker_last_tab_stays_active_after_jump` (`crates/app/tests/reactions.rs`), `signin_failure_shows_plain_text` (`crates/app/src/ui/signin.rs` tests or `crates/app/tests/startup.rs`).
Acceptance: tests fail before, pass after; scroll bench not affected (picker only).

### T6a · Keyboard route to message actions, channel pane (#10) · App lane

- [x] T6a landed. Review: D round 1, all fixed; round 2 passed (A).

User goal: act on messages without the mouse, as in Slack.
Behaviour (defaults; Casper asked for "Up from an empty composer focuses messages"): Up in an empty composer focuses the newest message of that pane; Cmd+Up in an empty composer edits your last message (the phase 1 shortcut, moved). In the focused message: Up and Down move to the previous and next message (Down past the newest returns to the composer), E edits it (own only), Delete or Backspace asks to delete it (own only, the existing confirm), R opens the emoji picker for it, T opens its thread, Esc returns to the composer. Keys that do not apply do nothing. The focused message shows its hover look and toolbar while focused. Moving focus scrolls the message into view instantly (`docs/motion.md`: no scroll animations; the user asked for the move).
Logic: the next and previous message ids come from a `slack-core` function over the view rows (skipping dividers and day lines), unit-tested in core; the app keeps only the focused ts per pane and calls the existing actions (`start_edit` :1201, `ask_delete` :1282, `open_picker` in `emoji_picker.rs:106`, `open_thread` :1182).
States: no messages (Up does nothing); editing open (keys go to the editor).
Files: `crates/core/src/rows.rs` or `view.rs`, `crates/app/src/ui/composer.rs` (:98-108), `ui/messages.rs`, `ui/message_actions.rs`, `ui/mod.rs`.
Tests: core `message_neighbours_skip_non_messages`; app (`crates/app/tests/editing.rs`, use `support`) `up_in_empty_composer_focuses_newest_message`, `focused_message_keys_run_actions` (E, R, T, Delete), `down_past_newest_returns_to_composer`, `cmd_up_in_empty_composer_edits_last_own_message` (replaces `up_in_empty_composer_edits_last_own_message`).
Acceptance: tests pass; demo snaps unchanged with no focus.

### T6b · Keyboard message actions in the thread pane and live states (#10) · App lane, after T6a

- [x] T6b landed. Review: D round 1, all fixed; round 2 verified the blocker, test minors fixed (the two focus resets in take_view were dead code: the focused composer clears the message focus, so they are removed).

The same keys in the thread pane (T does nothing there; Cmd+Up edits your last reply, replacing Up in `crates/app/tests/thread.rs` `up_in_empty_reply_composer_edits_last_own_reply`). Focus returns to the composer when the focused message is deleted live; a pane switch or a conversation change drops focus.
Files: `crates/app/src/ui/thread.rs`, `ui/composer.rs`, `ui/mod.rs`.
Tests: `thread_up_focuses_newest_reply`, `focus_cleared_when_message_deleted`, `focus_dropped_on_conversation_change`, the thread Cmd+Up test.
Acceptance: tests pass; scroll bench p95 within 10% of #firehose and under 8.3 ms (`cargo test --release -p rusty-slack --test scroll_bench -- --ignored --nocapture` through heavy-slot).

### T7a · Split sync.rs (#20, core half) · Core lane, after T1 to T4

- [x] T7a landed. Review: A- (3 minors, fixed).

Move only, no behaviour change: `crates/core/src/sync.rs` becomes `crates/core/src/sync/` with `mod.rs` (public types `Command`, `Status`, `ViewState`, `Shared`, consts, `Core` handle), `launch.rs` (launch variants, session and store plumbing, `forget_team`, `cache_path`, `media_options`), `serve.rs` (`run`, `serve`, `Ctx`), `writes.rs` (post, edit, delete, reactions, mark), `history.rs` (open, history, older pages, threads), `users.rs` (records, users, merge). Public paths (`slack_core::...`) unchanged, and `crate::sync::{Ctx, SyncError, fetch_users, ...}` kept through re-exports in `sync/mod.rs`, so `realtime.rs`, `window.rs`, `search_state.rs`, `drafts.rs` and `media` do not change; `pub(crate)` where needed, no new `pub`. No file over about 800 lines. Split by line ranges with a script.
Acceptance: `cargo test --workspace` green with no test changed; a script comparing the sorted non-`use`, non-blank lines of the old file against the new files shows only `mod`/`pub use`/visibility lines differ (report its output).

### T7b · Split ui/mod.rs (#20, app half) · App lane, after T6b

- [x] T7b landed. Review: A round 1 (2 minors), fixed.

Move only: `crates/app/src/ui/mod.rs` keeps `State`, its fields and the glue; workspace and rail management goes to `ui/workspaces.rs`, the edit, delete and modal flow to `ui/edit_flow.rs`, `global_keys` and `on_key` to `ui/keys.rs`. No behaviour change, `motion_rules` and `ui_boundary` green.
Same scripted line check as T7a.
Acceptance: app tests green with no test changed.

### T8 · Shared app test helpers (#21) · App lane, after T7b

- [x] T8 landed. Review: A- (5 minors: 4 fixed, 1 note).

Move the local helpers of `crates/app/tests/{composer,drafts,editing,reactions,prefs,quick_switcher,reading,thread}.rs` into `crates/app/tests/support/mod.rs`: one wait timeout (20 s), `press` for `key`, `wait`/`wait_state` for the local polls, and every helper defined in three or more files (`info`, `has_text`, `hover`, `channel`, `count`, `demo_runtime`/`runtime` where they are the same, and the copies of `has_key`, `focused_key`, `type_text` already in `support`) once. Test bodies and assertions unchanged.
Acceptance: app tests green, no local `wait`/`settle`/`key` helper left in those files.

### T9 · Core owns media retry (#17) · App lane, after T4, T7a and T8

- [x] T9 landed. Review: A (1 minor, fixed).

Remove the app's retry clock (`failed: RefCell<HashMap<MediaKey, Instant>>` and its users in `crates/app/src/ui/media.rs`); core decides when failed media may be asked again (`crates/core/src/media.rs`, `Slot::Failed { at }`, `RETRY_AFTER`), and the app reports a decode failure to core (one `Core` method) instead of timing it. The app only draws `MediaState`.
Tests: core `failed_media_retried_after_backoff` and `decode_failure_reported_counts_as_failed` (`crates/core/tests/media.rs`, with an injectable clock or a short retry in `MediaOptions`); app `crates/app/tests/media.rs` and `custom_emoji.rs` stay green unchanged: `State::expire_image_failures` stays as a thin pass-through to a `test-support` Core hook. Drop `Motion::RETRY_MARGIN` if it becomes unused.
Acceptance: tests pass; scroll bench as in T6b.

### T10 · Snap check in CI (#3) · App lane, last

- [x] T10 landed. Review: pending; probe run 50459572405: macOS pass, Linux pass, Windows renders but geometry check misses (message row with header).

Probe on GitHub-hosted runners: push a throwaway branch `phase-4-ci` (phase-4 plus one commit setting `RUSTY_SLACK_SKIP_SNAP: "0"`) and start it with `gh workflow run ci.yml --ref phase-4-ci`; wait with `perl -e 'alarm 170; exec @ARGV' gh run watch <id>` and rerun until done (each call returns within about 3 minutes). The probe run is the acceptance evidence, since the merged `ci.yml` only runs once main is pushed. Then keep the snap on every OS where it passed (per-OS `RUSTY_SLACK_SKIP_SNAP` in the matrix), macOS at least if it passes there. Update `docs/platforms.md` (Snaps row, CI section). Delete the remote branch afterwards. If no runner can snap, keep the skip, record why in `docs/platforms.md` and leave #3 open with a comment.
Acceptance: the merged `ci.yml` runs the snap where it passed; CI green on all three.

## Close

Closing review (sync and data touched): correctness and architecture over `fa8030e..phase-4`. Then landing in the app lane: rebase `phase-4` on main, `scripts/gate full`, fast-forward main, push main, CI green on all three. Close each fixed issue with its commit. Delete this plan file in the last commit, remove worktrees, branches, worktree target dirs and scratchpad screenshots.

## Decide yourself

Names of new functions, test helpers and module files; log wording (no secrets); where a pure helper lives inside its crate; anything a test or reviewer would not notice.
