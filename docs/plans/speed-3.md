# Speed and memory, third pass

Deleted before the last landing. Casper is away: defaults go in docs/review-later.md.

In: the three leftovers, settling the cost of accessibility part 2, what a user feels, memory after a session, idle.
Out: multi-window, a Rune bump, real accounts, the build profile and ci.yml.

Rules for every change: a before and after number in docs/measurements.md, a count pin in a test, no visible change. No measurable win: dropped.

## Leftovers (first landing)

- [x] A1 Toast text of a refused Activity action says what happened. "Try again." only where a retry can help (no connection, timeout, rate limit, server error). Sentence choice in slack-core with tests per error class.
- [x] A2 The focus moves to the Join button when a join bar takes the message box's place and F6 or Shift+Tab from a message asks for the box. Test: both keys land on Join.
- [x] A3 The cause of the Tab walk tests failing once under load, reproduced or shown from the code, then fixed. No retry, no longer limit.

## Measure

- [ ] M1 Accessibility part 2: `9077e611` (before), `8c1b4fb6` (after) and now, interleaved, 10 or more rounds, UI CPU. Median and spread.
- [ ] M2 Felt actions: start, switch, thread, typing, scroll with pictures, search, emoji picker, Preferences.
- [ ] M3 Memory of a session: start, channels, media, and back down after closing.
- [ ] M4 Idle: open, hidden, background. Frames, wakeups, timers.

## Fix (second landing)

Filled in from the numbers, biggest win for a daily user first. Stop when the win is small against the code.

## Rulings

None yet.
