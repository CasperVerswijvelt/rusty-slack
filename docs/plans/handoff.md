# Handoff, 2026-12-22

State of the work when it moved to a new machine. Delete this file when the list is done; it never
reaches main. Every branch below is on origin. Sections are in landing order: land each piece as
soon as it passes, no big batches.

A landing: merge `origin/main` into the branch, fast gate, `scripts/gate full` once, fast-forward
main, push. A merge commit does not run the pre-commit hook, so run `cargo fmt --all --check` and
`scripts/gate fast` yourself. `theme.rs` and test files stay under 800 lines.

## 1. Done: main is at e5863af

Small window, edit box, PRs #83, #88, #90 and #91, and the sticky date chip are on main. The full gate
passed there. No outside PR is open.

## 2. land-d (f3dfe87): saved-message animation

`saved-motion` (4b21770, reviewed and accepted) merged on top of fa5f479, a little behind main. All conflicts are
resolved, `cargo check` and the fast gate are clean, **no test has run on the merge**.

- Merge main in, then run: saved_motion, thread_layout, edit_motion, edit_layout, day_chip, day_menu,
  jump, thread, small_window, min_window, ui_boundary, motion_rules. Take a light and a dark demo snap
  of a channel scrolled up, with the date chip and a saved message.
- `messages.rs` and `thread.rs`: date-chip's virtual rows now sit inside saved-motion's wrapping
  column. Check that the date chip still sticks in both panes, and that a shrinking row in a list at
  its bottom does not make the rows above jump. If the chip does not stick, fix the wrapper, not
  `day_chip.rs`.
- `row_in` sets `fold_glide` once, for the saved row and the edit box rows. `edit_motion` proves it.

## 3. gif-preview (0a8ac25): GIFs and pictures

Casper approved the look (title with a caret above GIFs and uploaded pictures). Built on saved-motion
9d75386, so it lands after land-d. Round 1 was C, the fixes are in, round 2 was cut short. Open:

- **Major.** `crates/app/src/ui/state.rs`, `toggle_fold`: a leftover `true ||` before
  `self.thread_at_bottom != Some(false)` makes a thread always count as at its bottom, so folding in a
  scrolled-up thread moves the title from under the pointer. Remove it. If the thread test in
  `tests/fold_motion.rs` then fails, fix the cause.
- Minor. `picture.rs:32`: the caret's accessibility label says only "Collapse image". Include the title:
  "Collapse rolling ball", "Collapse 2 images".
- Not checked yet: images still uploading or failed in `crates/core/src/image_fold.rs`, and that
  `fold_motion` passes.
- When merging main, expect the same wrapping column in `messages.rs` and `thread.rs`, with nothing
  after the growth stack's column, and one place that sets `fold_glide`.

Rules decided: folding keeps the title in place, except in a list at its bottom, where the bottom stays.
The sender's own image-only link preview is a picture too, with the remove X on hover. A click in the
viewer zooms from fit to the larger of 100% and twice the fit.

## 4. feat/daily-use

The plan, its state and the rulings are in `docs/plans/daily-use.md` on `feat/daily-use` (872aeef,
"Progress" and "Also open"). **Continue on `daily/unify` (eae812d)**: it holds all the work except
`daily/nav-fix`, is merged with main at 931acf6, has the app buttons unified with PR #91 and schema 17.
Fast gate and the tests of the four main crates were green there. `feat/daily-use` alone must not land.

1. Merge `daily/nav-fix` (5237d72, clean) and main. Main conflicts only in `theme.rs`.
2. Take the plan file from `feat/daily-use`.
3. Review: `daily/unify` (the merges and the unification) and `daily/nav-fix` were never reviewed. nav-fix
   answers the last open finding: closing a search over DMs, Activity or Later left a Back step that did
   nothing. Everything else is A- or better.
4. File the follow-ups the plan lists, among them that the draft may stay after `/giphy`. Close step, full
   gate, land, delete the plan file.

`daily/mock-3a` and `daily/mock-3b` are approved mockups: never merge them.

What the review of the unification checks:

- Main's schema `VERSION` is 16. Daily-use lands with **17**.
- Kept from daily-use: `Element`, `ElementValue`, `Confirm`, stored
  records and `ControlRow`. Kept from main: `press_button`, `ButtonPress`, `bot_info`, the ephemeral hold,
  change and remove, `PressEphemeral` with revision and busy, and the demo `/giphy`. Gone:
  `Button`, `Block::Actions(Vec<Button>)`, `EphemeralButton` and the button row in `ephemeral.rs`. Watch
  for two `Block::Actions` arms in `sync/content_records.rs` and for double buttons.
- With PR #88: `bot_profile` is declared twice. Keep main's `parse_plain` and `Header(Vec<Span>)`.
  `scheduled_threads` must survive a schema bump.

## 5. search-menu (030ef59)

The new search menu, also on Cmd+K. Casper approved the look. Contains daily/t4a, so it lands after
daily-use, with schema **18**: a clean merge keeps 17 without a warning, set it by hand.

- Round 2 was C with four majors. All seven items are fixed in 030ef59 and need one verification of that
  commit.
- Run once: workspaces, rail, motion_rules, ui_boundary.
- Merge: in `search.rs` keep daily-use's `search_field_follows` and drop the old dropdown.
  `quick_switcher.rs` is deleted here and changed on both other branches: port its host-modifiers test to
  the menu. Land-c's shrinking title field goes into `search.rs`, its name fitting into
  `search_results.rs`, its `theme.rs` token edits into `geometry.rs`.
- Rule: after Cmd+K, Enter jumps to the selected conversation. Once the text has a complete filter such
  as `from:@Ann`, Enter searches.
- #102 belongs to this branch.

## 6. background (89fd379): tray icon, Dock badge, close to background

Not reviewed. Casper wants all three, with the tray on everywhere. Main now has PR #83, which built part
of it for Linux. When merging:

- Keep ours: the shared tray, its menu, the setting, single instance, the `dock_badge` rule, and closing
  the window for real (it frees graphics memory) instead of hiding it. Verify that on Linux.
- Keep theirs: `set_app_id("rusty-slack")`, `set_app_icon`, the title through `AppSpec.poll`, the focus
  handler and the notification activation token.
- Icons: our template glyph on macOS, Lander's coloured ones on Windows and Linux.
- Setting off on Linux means no tray, and closing quits.
- Show Casper the icon before landing. He then checks on his Mac: red button and Cmd+W, reopening, the
  Dock badge, quit keeps a draft, closing the sign-in window quits, memory while closed.

## 7. README

More beautiful, but not AI sloppy: no slogans, no punchlines, no emoji headings, no marketing talk.
App icon, one plain sentence, a large light and dark demo screenshot, features in short blocks with small
pictures, install steps per platform near the top, at most a latest release badge. After the UI work, so
the pictures show the final look. Casper sees it before it lands.

## 8. Beta 3

Tag `v0.2.0-beta.3` once the above is on main and CI is green (the AppImage is part of the release). A
cancelled macOS job means that GitHub had no runner: rerun it. Tell Casper what to judge live:

- saving a message, the bookmark icon fading, the date chip and its calendar
- a thread taking over a narrow window, and coming back
- the edit box opening and closing
- the search menu: opening, rows that arrive late, rows that change order
- folding a GIF, one click zoom in the viewer, how the window grows with zoom
- closing to the tray
- `/giphy`: Shuffle, then Cancel

Then sample the app's memory on his other Mac every 5 seconds from a fresh start (it levelled at about 286 MB
before the last memory work).

## 9. The live session with Casper

`docs/live-testing.md` on daily/live-hardened, "The sitting with Casper". It happens on the new machine:
build and approve `slack-live` there. Extra checks beside its list:

- `conversations.history` on his self-DM with `oldest` 0.000001, and with an `oldest` halfway.
- The raw shape of a GIF he sends himself with Slack's GIF picker.
- If `drafts.list` shows `other_drafts_hidden` above 0 or `has_more`, or `drafts.create` answers
  `internal_error` or `fatal_error`: he looks in Drafts & sent, and the delete block is run.
- Everything that landed without having been tried on a real account.

## Not planned

Auto-update waits (#59). Huddles, canvases, lists, Slack AI and the workflow builder are out unless
Casper asks.
