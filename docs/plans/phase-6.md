# Phase 6: phase 5 follow-ups without live Slack

Branch `phase-6`, worktree `/Users/casper.verswijvelt/rusty-slack-phase6` (its own `target/`). All tasks run one at a time in this worktree (no parallel worktrees: disk). Lands on `main` by the contract: rebase on main, `scripts/gate full`, fast-forward main, push main. Casper is away: every choice takes a default, logged under "## Phase 6 defaults" in `docs/review-later.md` (choice, alternative, cost of changing later).

Each task: tests first, one commit on `phase-6` whose message ends with `Fixes #<n>` for each issue it fixes (GitHub closes them when main is pushed). The pre-commit hook runs `scripts/gate fast`. While iterating run only the touched test files; heavy runs go through `~/dotfiles/claude/tools/heavy-slot` (exit 75: rerun the same command). Run `df -h /Users` before each wave; stop under 20 GB free.

Read-state model (keep it): Slack's read position is the only truth. Local marks show optimistically; one drain sends each channel's latest wish. A queued Mark all read sends the position from when it was pressed and moves only forward: a newer cursor from Slack raises it, nothing lowers it, server values never cancel it. A bug fix adds a regression test.

## Scope

In: #36, #35, #30, #28, #32, #34, #38, #33, #27, #26 (see T10), #24 (only if a per-platform tolerance recorded in the check is enough).
Out, left open: #8, #12, #29, #31, #37 (need Casper's session or a live Slack). Small fixes in touched code are in scope; anything else becomes an issue.

## Tasks

- [x] T1 #30 and #36: failed sync keeps state and honours sync_again. Model: opus
- [x] T2 #35: stale counts or full sync during a mark. Model: opus
- [x] T3 #28: a channel in two sections. Model: opus
- [x] T4 #32: Activity badge follows live events. Model: opus
- [x] T5 #34: deterministic image eviction tests
- [x] T6 #38: snap waits for the saved set
- [x] T7 #33: Later and Activity rows use a row cache
- [x] T8 #27: split demo.rs and model.rs, core file size rule
- [x] T9 #24: Windows snap check with a recorded per-platform tolerance (Windows measures 54.50 against 53.12 on "message row, with header", run 50530880290; 1.58 px for that check)
- [x] T10 #26: docs and issue update only (no API exists)

### T1 #30 and #36 (crates/core/src/sync/serve.rs, sync/users.rs, read_state.rs)

#36: `sync_inner` calls `keep_last_read` (users.rs:238) at serve.rs:675, which raises Mark all read wishes (`raise_mark_all`, read_state.rs:116) in the model before the store writes at 684-691. A failed write returns early, `m.convs = convs` (702) never runs: the wish holds the newer cursor while the row keeps the old `last_read`, so Undo (`undo_mark_all`, `c.last_read == after` check at read_state.rs:221) can restore past another device's read.
Fix: make `keep_last_read` side-effect free. It returns the adjusted convs plus the list of raises; the raises are applied to the model only together with `m.convs = convs`, after the store writes succeed. A failed sync changes no read state. Interface: `fn keep_last_read(convs: &mut [ConvRecord], m: &Model) -> Vec<(String, String)>` (channel, raised ts) plus `Model::apply_raises(&mut self, raises: &[(String, String)])` (names may differ; keep it this small).
Test needs a store write to fail: add the least intrusive seam (preferred: the test opens the store so a later write fails, for example a second connection holding an exclusive lock, or a test-only fail flag in the test `Shared`; avoid a production `cfg(test)` flag in slack-store if a test-side trick works). Report the seam used.

#30: in `sync` (serve.rs:622-649) the `Err` arm returns before the `sync_again` check, so a Refresh queued during a failing sync is lost. Fix: on error call `ctx.fail(e)`, then if `sync_again` was set during this run, loop once more (keep `refetch_selected` semantics). Never loop on an error without a queued ask, so a permanently failing source does not spin. Needs a fake `user_boot` failure switch in `crates/core/tests/read_state.rs` (or the test file that already has one).

Tests (crates/core/tests/read_state.rs):
- `failed_store_write_keeps_mark_all_row_and_wish_in_step`: queue Mark all read, another device reads further (newer cursor in the full sync), the store write fails: the model row and the wish still agree (no raise applied); Undo restores nothing past the other device's read; the next good sync applies the raise.
- `refresh_during_failed_sync_runs_again`: gate `user_boot`, Refresh during it, fail the first boot: a second sync runs (boots +2) and succeeds.
- `failing_sync_without_refresh_does_not_retry`: one failing boot, no Refresh: boots +1 only.
Acceptance: these and all of `cargo test -p slack-core` green.

### T2 #35 (crates/core/src/read_state.rs, model.rs `apply_counts`, sync/users.rs `keep_last_read`, sync/serve.rs `sync_inner`, realtime.rs `catch_up`, sync/read_marks.rs `send_wish`)

Counts (realtime.rs:167-171) and a full sync (serve.rs:661-702) fetch without a lock and apply later. Protection exists only while the conv has a wish at apply time; a mark that settles between fetch and apply lets the stale fetched read state show (row flashes unread).
Fix: a read generation. `reads.gen: u64` bumps on every wish change (new wish, raise, settle in `send_wish`, Undo); `reads.touched: HashMap<channel, u64>` records the gen of each channel's last change. Each fetch site records `reads.gen` before fetching and passes it to `apply_counts` / `keep_last_read`; a conv touched after that gen keeps its local read state (unread, mentions, last_read) from this fetch; the next server value (counts, realtime `*_marked`, next sync) corrects it. `raise_mark_all` still applies only for a live wish. `touched` entries older than every in-flight fetch can be pruned; keep it simple (prune when no fetch is in flight, or cap it).
Tests (crates/core/tests/read_state.rs; add a gate on the fake `counts()` like `boot_gate`):
- `counts_fetched_before_a_mark_settles_do_not_unread_the_row`: hold counts mid-fetch, mark a channel read, let the mark land, release counts with the old unread state: the row stays read.
- `full_sync_fetched_before_a_mark_settles_does_not_unread_the_row`: same with `boot_gate`.
- `counts_fetched_after_a_mark_still_apply`: a counts fetch started after the mark settled with a newer cursor from another device does apply (Slack stays truth).
Acceptance: new and existing read_state tests green, including `queued_mark_all_does_not_move_back_past_other_device_read` and `stale_sync_does_not_cancel_mark_all`.

### T3 #28 (crates/core/src/sync/sections.rs `move_with` 343-376, `send_move` 378-402)

`place()` removes the channel locally from every section listing it, but `send_move` builds the `channels.bulkUpdate` remove list from `from` (the shown section) only, so Slack keeps the channel in the other section and the next refetch or event puts it back.
Fix: the remove list is every section in `before` (the sections that listed the channel) except `to`; when `before` is empty keep today's behaviour (remove from the shown built-in `from`). Star and unstar go through the same path.
Tests (crates/core/tests/section_writes.rs):
- `move_removes_channel_from_every_listing_section`: C2 in two custom sections, move to a third: the Move call removes it from both, the sidebar shows it once.
- `star_removes_channel_from_every_listing_section`: same through star.
Existing `move_to_section_sends_insert_and_remove` and `star_moves_into_stars_section` stay green unchanged.

### T4 #32 (crates/core/src/sync/activity.rs, realtime.rs, activity.rs)

No activity realtime event exists (checked: crates/slack-api gateway events, public datamine). Default: refresh the badge by reloading page 1 of the All feed (the existing `load(.., All, ..)`) after live events that create or clear activity: a live message that counts as a mention for you (the same rule the sidebar mention count uses), a reaction added to your own message, a reply in a thread you follow when that is known locally, and `thread_marked`. Coalesce: at most one reload in flight, and at most one per 10 s (`ACTIVITY_REFRESH` constant in core); a trigger during the wait schedules one more at the end. A reload must not reset the open Activity view's scroll or focus differently from today's load-more path; if the view is open, reload only the badge count source (the All page) and merge as `after_sync` does. Keep the call count bounded: no reload on every message.
Tests (crates/core/tests/activity.rs, start_paused tokio):
- `mention_event_refreshes_activity_badge`: live mention event, fake feed now has one more unread: badge goes up after the coalesce window.
- `activity_badge_refresh_is_coalesced`: five mention events within the window: one feed call.
- `plain_message_does_not_refresh_activity`: a non-mention message in a channel: no feed call.
Acceptance: badge follows; existing activity tests green.

### T5 #34 (crates/app/tests/media.rs, crates/app/src/ui/media.rs, ui/intake.rs)

`image_handles_are_evicted` (media.rs 238-250) and `evicted_image_reloads_without_extra_wake` (273-306) wait for `images_settled() && image_counts().0 > 2`, then age twice and assert 0 handles. Likely cause: the 4 frames in `wait` request more avatars that core serves on its thread later; a late `Ready` lands during an `age()` refresh with the current epoch and survives. Confirm the cause first (stress run: many iterations in parallel, for example `cargo test` with the two tests looped under load, through heavy-slot). Fix: wait for a deterministic state (every visible avatar key has a decoded handle and nothing is pending or requested) before aging, through a test-support predicate on the app state, not a sleep. Never a retry, a longer timeout or a looser assert.
Acceptance: the two tests pass 200 runs in a row under parallel load (report the command and count); scroll bench untouched.

### T6 #38 (crates/core saved view data, crates/app/src/main.rs settle, ui/intake.rs, scripts/check-snap)

`--snap` settles on `images_settled()` (main.rs:54-56; intake.rs:369-372), which ignores the saved set loaded by `sync/later.rs` after the first sync, so saved-for-later rows appear only on slow frames. Fix: core publishes whether the saved set has loaded (a bool or the `ViewStatus` on the view data); the snap settle predicate also waits for it (ready or failed). Then simplify `scripts/check-snap` (127-153) so it no longer has to accept rows with and without the saved tint (state which code goes, for example the gutter-background scans), and the continuation-pitch scan no longer counts "Saved for later" label tops if that was the cause of the narrow margin. The demo layout after the fix is the one with the saved rows present.
Tests: a core test `saved_set_loaded_flag_follows_the_load` (crates/core/tests/later.rs): false before the list returns, true after, true also after a failed list. Acceptance: `scripts/gate full` snap check green locally in light and dark; report the measured values against expected.

### T7 #33 (crates/core/src/saved.rs `later_rows` 213-237, activity.rs `activity_item` 273-331, views.rs 565-569, rows.rs)

Later and Activity rows call `build_row` for every entry on every publish. Fix: cache each entry's `Arc<MessageRow>` keyed by the entry's message identity and the `RowKey` (rows.rs), rebuild only entries that changed or when the `RowKey` changes, the same way `Messages::rows` does. Prefer reusing `rows.rs` pieces over a second cache design.
Tests (crates/core/src/rows/tests.rs or crates/core/tests/later.rs, activity.rs):
- `later_rows_are_shared_between_views`: two publishes with no change return the same `Arc` (ptr_eq).
- `later_row_rebuilds_when_its_message_changes` and `activity_rows_rebuild_when_row_key_changes`.
- `cached_view_rows_match_full_rebuild` for both lists.

### T8 #27 (crates/core/src/demo.rs 1707 lines, model.rs 1161)

Pure move, no behaviour change: `demo/` folder (for example mod, data, decorate, source, sim) and `model/` folder (for example mod, view, fetch, messages, names), each file under 800 lines, visibility as narrow as compiles. Add a repo rule test `crates/core/tests/file_size.rs` (copy of crates/app/tests/file_size.rs) for `crates/core/src`; split any other core file over 800 at that point (serve.rs is at 793 before T1 and T2).
Acceptance: `cargo test -p slack-core` green, test count unchanged, no file in crates/core/src over 800.

### T9 #24 (scripts/check-snap, .github/workflows/ci.yml)

Only if clean: a per-platform, per-check tolerance table in `scripts/check-snap` (for example `PLATFORM_TOLERANCE = {"win32": {"message row, with header": 1.5}}`) with a comment recording the measured Windows value and the reason (runner fonts); all other checks keep 1.0 on every platform. Remove `skip_snap` for windows-latest. Verify on CI: push the branch as `phase-6-ci` and run `gh workflow run ci --ref phase-6-ci`, watch with foreground `gh run view` calls (each under 3 minutes). If Windows misses more than that one check, or by more than 2 px, revert the task, leave #24 open with a comment listing the measured values. Delete `phase-6-ci` on the remote after.

### T10 #26 (docs only)

Research (public sources: gammons/slk sections spec, oscarbc96/parla web-client notes, 3kh0/slack-datamine event list) found no collapse field, param, pref or event; the web client keeps collapse local. Default: no guessed API write. Add the findings with sources to `docs/reference/slack-web-api.md` (collapse line), add a "section collapse" item to probe issue #37, comment on #26 and leave it open for the probe. Goes in the plan-close commit.

## Defaults (each goes to docs/review-later.md "## Phase 6 defaults" in the task's commit)

- #36: a failed full sync applies no read-state change at all (raises wait for the next good sync) · alt: apply raises to the row at once · cost: one function.
- #30: a failed sync runs again only when a Refresh was queued during it, once · alt: retry with backoff · cost: a timer.
- #35: a fetch that started before a channel's read state last changed leaves that channel's read state alone; the next server value corrects it · alt: forward-only apply of stale values · cost: breaks Mark unread.
- #28: a move or star removes the channel from every section that lists it · alt: only the shown one (old) · cost: none.
- #32: Activity badge reloads page 1 of the All feed after mention, own-reaction, followed-thread and thread_marked events, at most once per 10 s · alt: local count math per event · cost: extra `activity.feed` calls (web-only) up to 6 a minute.
- #26: collapse stays local, no guessed API · alt: guess `is_collapsed` on `users.channelSections.set` · cost: a probe, then one field.
- #24: a recorded per-platform tolerance for one check on Windows · alt: skip the snap on Windows · cost: the Windows row height is checked at 1.5 px.

## Plan review answers (binding, override the task text above)

General: T1 creates `## Phase 6 defaults` in docs/review-later.md (after the Phase 5 defaults block); later tasks append. A task that does not close its issue says `Refs #<n>` (T10 always, T9 on revert). The core file size rule test arrives in T8, so T1 and T2 may leave serve.rs over 800 until then.

T1:
- Real signature is `keep_last_read(convs: &mut [ConversationRecord], model: &mut Model)` (users.rs:238). Split `raise_mark_all` into a non-mutating `would_raise(channel, ts) -> bool` used by `keep_last_read`, and the mutating apply, called from the new apply step under the same lock as `m.convs = convs`. `Model::marked` and `apply_counts` keep calling `raise_mark_all` directly (they apply under one lock already).
- Test assertion: after the failed write, wish and row agree (both at the press-time position, nothing raised), and Undo sends the pre-press cursor, as with no sync at all. The next good sync then applies the raise.
- Store seam: a temp-file `Store::open(path)` plus a raw rusqlite connection that adds `CREATE TRIGGER ... BEFORE INSERT ON conversations BEGIN SELECT RAISE(ABORT,'x'); END` (instant failure, no busy wait). Drop the trigger to let the next sync pass.
- #30: keep looping while `sync_again` was set during the run (each loop needs a fresh ask, no spin); never loop when `*ctx.stop.borrow()` is true (InvalidAuth); on error `refetch_selected` stays set for the retry run. Fake: a `boot_fail` switch applied after the gate; the test sends Refresh while the gate is held.

T2:
- One helper `touch(channel)` bumps `reads.gen` and records it in `touched`; every wish change goes through it: `wish()`, settle and failure and InvalidAuth paths in read_marks.rs (113, 127, 129), Undo (read_state.rs:229), a refused mark, and the auto-read path `Model::mark` (writes.rs:253, serve.rs:514-517). A raise does not touch, and the raise branch is checked before the touched check, so a live Mark all read wish still takes a newer server cursor. Realtime `*_marked` events do not touch (server value is truth). Mark unread touches through `wish`.
- `apply_counts(&Counts, since: u64)` and `keep_last_read(.., since)`; `catch_up` records `reads.gen` before `counts().await` (realtime.rs:167), `sync_inner` before its fetch. Pruning: clear `touched` when it passes 1024 entries (no in-flight counter).
- The counts fake holds a `Mutex<Counts>` per-call payload plus a gate.

T3: the remove list is `before` minus `to` minus `PENDING`-prefixed ids. Also fix the `from == to` early return (sections.rs:359-363): moving to the shown section B while A also lists the channel still sends the remove for A. Add a failure-path assertion (rollback restores both listings). Extra test `move_to_shown_section_removes_other_listing`.

T4:
- New `refresh_badge` path: fetch page 1 of All and merge by key with `Feed::add`, keeping older entries, the cursor, `seq` and `loading_more` (own `badge_seq`); failure is ignored quietly. Items that fell off page 1 keep their loaded state.
- Triggers: a live message for which the model's mention rule (model.rs:668-690) counted; a reaction added to your own message when that message is in the model (else skip); `thread_marked`. No followed-thread trigger (no data source). Own thread opens reload too, bounded by the 10 s throttle: accepted.
- Coalescing state lives on `Activity` in the model, timing with `tokio::time` (start_paused tests). `after_sync` and `badge_started` unchanged; a failed first load recovers at the first live trigger.
- Tests push gateway events the way crates/core/tests/realtime.rs does; reuse its pattern.

T5: include `visible_images_are_never_evicted` (same `wait`). The loop runner lives in the scratchpad, not committed; it reruns one heavy-slot command until it reports 200 passes (exit 75: rerun same command). `evicted_image_reloads_without_extra_wake` keeps its own 10 s decode wait.

T6: add explicit `loaded: bool` on the saved state, set on success and failure in `later::begin` (also quiet), published in the view data; the snap predicate waits for it on every workspace. Confirm the demo path reaches `later::after_sync`. check-snap: the gutter-background scan is at 124-135, the pitch scan about 147-165; remove the saved-tint comment and the bg-aware variant only if the tint is now always present; no pitch-scan promise.

T7: the cache lives inside `views.saved` and the activity `Feed`, built under `&mut` in the view build step. Key: (channel, ts) plus a body revision (bump on any change to the entry's message) plus `RowKey`; drop entries no longer listed. Rebuild on a saved-set change through `RowKey.saved` is intended.

T8: the `demo_*.rs` siblings move into `demo/` as submodules (pure move). Private helpers `pub(super)`; `#[cfg(test)]` modules move with their code. Test count unchanged except the new file-size test.

T9: remove the windows `skip_snap` matrix row value and its comment (keep the env plumbing in `scripts/gate` for local use). Platform from `sys.platform` (`win32` under Git Bash). Tolerance for that one check: the measured miss plus 0.2, at most 2 px, else revert. Pushing `phase-6-ci` for a workflow_dispatch run is allowed before the review grade (not a PR, not main); delete it after.

T10: one commit with the plan close. The `slack-web-api.md:31` edit adds the sources to the existing line, no second copy.

## Ruling after T1 (orchestrator)

T1's #36 fix left a gap: after a failed store write the wish is not raised, so a queued Mark all read can send its press-time position after another device read further, moving Slack backward. That breaks "moving only forward". Ruling: Slack's newer cursor is truth whether or not the cache write succeeds. On a failed store write, the raises are still applied to the model, to the wish and to the row together (last_read, unread, mentions from the fetched value), under one lock, while the rest of the fetched convs are not applied. T2 does this (it reworks the same code), with a regression test `failed_store_write_still_raises_mark_all_wish_and_row`, and updates the #36 default line in docs/review-later.md.

## Review round 1 (grade B: 2 majors, both docs; minors below). Every finding goes to the fix.

Round 2: B, one docs major (#33 line) fixed in this commit.

Fix wave 1a (core, Model: opus):
- [x] activity reload overwrites a read mark made while it was in flight (sync/activity.rs ~122, activity.rs ~211): keep the local read state of items toggled after the reload started.
- [x] a reload whose `messages_list` fails wipes loaded bodies: keep the old `msg` when the new entry has none.
- [x] `badge_seq` guard is dead: remove it.
- [x] tests for the reaction trigger, the `thread_marked` trigger, and refresh on a not-Ready feed; drop the `shown_count == 1` asserts in section_writes.rs that cannot fail.
- [x] sections.rs ~301 `move_to` doc comment says "out of the one it shows in".
- [x] rows.rs ~200 clones every MessageRecord per publish: move the stored copy on a hit. rows.rs ~196: key Activity cache entries by the entry key, not (channel, ts) (two entries can share a message).
- [x] read_state tests: merge the duplicate half of `failed_store_write_keeps_mark_all_row_and_wish_in_step` into the other test; comment in `apply_raises` that the row write matters only on the failure path; test that the retry after a failed sync keeps `refetch_selected`.
- [x] small pre-existing in touched code: full.rs ~99 writes first-pass convs to the cache, overwriting a mark that settled during the write (cache only); FailingStore leaves its temp folder.
Fix wave 1b (docs and snap, Sonnet):
- [x] major: docs/platforms.md ~27 still says Windows skips the snap.
- [x] major: docs/reference/slack-behaviour.md ~126 lacks the #35 exception (a channel whose read state changed here after the fetch began keeps it) and the failed-write raise.
- [x] main.rs ~53 settle comment: also waits for the saved set.
- [x] later.rs ~126 test: a stale answer that asks again does not set `loaded`.
- [x] review-later.md: #24 line gets its tag; #33, #34, #38 lines move under "## Phase 6 defaults"; a default line for "a refused mark touches the channel, so an in-flight fetch leaves it locally read until the next server value".
- [x] #38 second point: the continuation-pitch scan counts "Saved for later" label tops; skip them if clean, else a follow-up issue (not clean: the demo snap shows no saved label, filed as #39).

## Open questions

None. Casper's standing answer: take defaults.

## Review and land

After T10: fast gate, then `my-review` over `main..phase-6`, up to two fix rounds (fresh implementer per wave). The last implementer lands: rebase on main, `scripts/gate full` (through heavy-slot), fast-forward main, push main, then confirms CI on all three platforms. Plan close: delete this file, remove the worktree, branch, `phase-6-ci`, build folders and scratchpad shots.
