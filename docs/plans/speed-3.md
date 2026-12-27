# Speed and memory, third pass

Deleted before the last landing. Casper is away: defaults go in docs/review-later.md.

In: the three leftovers, settling the cost of accessibility part 2, what a user feels, memory after a session, idle.
Out: multi-window, a Rune bump, real accounts, the build profile and ci.yml.

Rules for every change: a before and after number in docs/measurements.md, a count pin in a test, no visible change. No measurable win: dropped.

## Leftovers (first landing)

- [x] A1 Toast text of a refused Activity action says what happened. "Try again." only where a retry can help (no connection, timeout, rate limit, server error). Sentence choice in slack-core with tests per error class.
- [x] A2 The focus moves to the Join button when a join bar takes the message box's place and F6 or Shift+Tab from a message asks for the box. Test: both keys land on Join.
- [x] A3 The cause of the Tab walk tests failing once under load, reproduced or shown from the code, then fixed. No retry, no longer limit. The failure was seen under plain `cargo test` (one process, threads side by side; log `ux-pass-t6-green.log`), which fits the shared flag as the cause.

## Measure

- [x] M1 Accessibility part 2: `9077e611` (before), `8c1b4fb6` (after) and now, interleaved, 10 or more rounds, UI CPU. Median and spread.
- [x] M2 Felt actions: start, switch, thread, typing, scroll with pictures, search, emoji picker, Preferences.
- [x] M3 Memory of a session: start, channels, media, and back down after closing.
- [x] M4 Idle: open, hidden, background. Frames, wakeups, timers.

## Fix (second landing)

- [x] F1 Open a thread (worst frame 14 to 23 ms, instructions +8% since before accessibility part 2) and the first emoji picker open (22 to 35 ms): profile with symbols, fix what is cheap.
- [x] F2 Scrollback of a channel that was left seemed to stay in memory (live heap 36 to 93 MB, still 81 after leaving #firehose). What stayed was Rune's element pool in headless runs, which the app trims: no fix needed.
- [x] F3 docs/measurements.md: the settled accessibility numbers, the felt table, memory, idle.

## Rulings

- Accessibility part 2: step 1 costs 2 to 4% instructions per action, step 2 nothing. No UI time change that repeats. No own fix unless F1 finds one.
- Idle: 0 frames still, hidden and in the tray. An animation in view of an unfocused window keeps moving (1.6% of a core): pausing it is a visible change, so not done.
- Raw results and scripts: scratchpad `speed-3-m/`, bench binaries `speed-3-bin/`.
