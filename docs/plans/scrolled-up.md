# Scrolled up: new messages and the way back

Base: origin/main 06d403b2. Deleted at close. Rules for helpers: the prompt.

Goal: while you read older messages, you see that new ones came in below, and one press takes you there.

Slack's help pages name End for the most recent message (focus a message first), Cmd+J for the first unread, Escape for mark as read. They are silent on the pill, its words, its count and jumps into history. So the defaults below are ours.

## Task 1. The pill

Scope in: channel pane, thread pane, extra conversation windows, windows jumped into history. Out: other pages (Threads, Activity, search), a new shortcut, read mark changes.

### Rules (all in slack-core, new file `crates/core/src/latest_pill.rs`)
- `seen_to`: the newest message ts that was in view, per pane (channel list and thread list each, by conversation or root). It only rises. At the bottom of the latest page (`!has_newer`) it is the newest message. A freshly opened or freshly loaded list starts at the newest message known then: unread that was there at opening belongs to the New line and the bar, not to the pill.
- New = a row of the shown list with ts above both `seen_to` and, in a channel, its read cursor (`convs[].last_read`, a new field of the view; a thread pane has no cursor, `seen_to` alone counts there), from someone else, that a person or an app wrote (`written` or `bot_message`): no join lines or other system rows, no ephemeral, no pending or failed rows, no tombstone. So a delete, mark as read here, or a read on another device takes messages off the count. Muting does not matter. Thread replies count in the channel only as broadcasts.
- In a window jumped into history (`has_newer`), new messages are not in the list. Core remembers the ts of each countable arrival since the jump for that open window, drops it on delete, on a read cursor past it, and when the latest page is loaded or its row gets loaded. The count is the sum of loaded and remembered, each once.
- State: `None` at the bottom of the latest page. `New(n)` when n > 0 and not at the bottom. `Latest` when n = 0 and the bottom is more than one view height away, or the window has newer pages not loaded. Otherwise `None`. So the pill goes once the newest message is in view, and never lies on that message's text (except one taller than the view).
- Words: "1 new message", "N new messages", "99+ new messages" above 99, "Latest messages". Accessible name: "3 new messages below, go to them", "Go to the latest messages".
- Press: `New` goes to the first new message at the top of the view, clamped to the end, so fewer than a screen of them lands at the bottom. `Latest` goes to the bottom. With `has_newer`: load the latest page and land at the bottom, or on the first new one when they are more than a screen. Focus goes to that pane's message box, as the bar on top does.
- Keyboard: the pill is a tab stop with a visible ring. End on a focused message is the existing way to the newest message; in a jumped window End loads the latest page and focuses the newest message there. No new shortcut.

### With the bar on top
- The bar ("3 new messages since 09:41", Mark as read) shows only when the first unread is above the view, and its press goes up to it. The pill counts only messages below the view and goes down. When both show, the bar's count includes at least one message above the view, so the numbers differ, the bar always says "since", the pill has the down arrow. A test pins that the pill's count is below the bar's when both show and the latest page is loaded (in a jumped window the bar says "3+" and the pill counts what is not loaded).
- Mark as read, on the bar or by Escape, turns "N new messages" into "Latest messages" or nothing. It does not scroll.
- The pill never marks anything read. Arriving at the bottom does, by the present rules.

### Drawing (app)
- Centred, floating just above the message box, over the list: no layout shift. Same look as the day chip, plus an arrow down icon. `New` in the accent, `Latest` neutral.
- Paint order: list (hover toolbar and chips are inside it), pill, toast. The toast floats 12 above the composer, 36 high (`ui/geometry.rs:345`, `ui/messages.rs:59`): same anchor, the pill raised by 48 (zoomed) while a toast shows in that pane. The hover toolbar must stay usable: where its box would meet the pill (narrow pane, a row at the bottom) the toolbar holds off or the pill steps aside, whichever is smaller.
- Fits a narrow pane and 200% (one line, cut with an ellipsis as the last resort). Not under the typing line, not over the box, follows the box when it grows.
- In and out through the switcher with tokens of `ui/motion.rs`; a changed count swaps without replaying the entrance; reduced motion respected. The scroll itself is the one the present jumps use.
- No live region: "Announce new messages" already says new messages, also when scrolled up. Check it also does in a jumped window; if not, leave it and note it.
- Own sent message scrolls down as now, no pill flash. In a jumped window a send loads the latest page if it does not do so already.
- Scrolling: the pane redraws only when the pill's state changes, not per scroll event. No timers.

### 1a. Core (implementer, commits)
Files: `core/src/latest_pill.rs` (new), `core/src/model/*`, `core/src/realtime_messages.rs`, `core/src/window.rs`, `core/src/sync/{command,serve}.rs`, a test group file in `crates/core/tests/realtime/`.
Interfaces (names may follow the code): `LatestPill::{New(u32), Latest}` with `text()`, `name()`; `SeenTo::shown(newest_visible_ts)`; `pill(rows, seen_to, cursor, me, Place { at_bottom, from_end, view_h }, has_newer, arrived) -> Option<LatestPill>`; `first_new(..) -> Option<Ts>`; `Command::JumpToLatest` (per open window) that resets a jumped window to the latest page, focus target included.
Tests: counts only what others wrote; join lines, own, pending, ephemeral do not count; muted counts; delete lowers it; mark as read clears it; seen_to only rises, scrolling down lowers the count; Latest only beyond a view height; none at the bottom; jumped window counts arrivals once and drops deleted ones; loading later pages by scrolling does not count twice; JumpToLatest loads the latest page and clears has_newer; two windows on one conversation have their own state; pill count below the bar count when both show; words.
First: the scroll bench on the untouched base (instructions), numbers in this file.

### 1b. App (implementer, commits, after 1a)
Files: new `app/src/ui/latest_pill.rs`, `messages.rs`, `thread.rs`, `conv_ui.rs`, `read_report.rs`, `jump.rs`, `keys.rs`, `toast.rs` or `messages.rs` for the place, demo scene or env for a scrolled up snap, docs (accessibility, motion if it lists pieces, windows if it lists pane state), README feature line, `docs/review-later.md`, `docs/measurements.md`.
Tests (crates/app/tests/reading/latest_pill.rs): messages arriving while scrolled up show the count and the rows do not move; press lands at the bottom and the pill goes; many new land on the first new one; none new beyond a screen says Latest messages; own send scrolls down without a pill; thread pane and channel have their own; an extra window has its own; after a jump the press loads the latest page; Tab reaches it, Enter presses, focus is in the box after; End in a jumped window; Mark as read turns the count off; the pill does not overlap the box, the toast or the last message.
Acceptance: tests green, snaps light, dark, narrow, 200%, thread, bench after within noise of before.

Then: review, fix wave, landing on its own.

## Task 2. Leftovers (branch `scrolled-up-b`, from this one)
Each is dropped with a reason in `docs/review-later.md` when it turns out large. Facts in brackets.
1. Opening a thread at 1200x800 shifts the channel by 25 px and eases back: hold the place. [cause unknown, split in `ui/window.rs:415`, `core/pane_width.rs:36`]
2. Drafts, Scheduled and People keep their place on Back and Forward. [`ui/places.rs:42` keep_view, `views/drafts.rs:103`, `views/people.rs:309`]
3. Emoji picker at 640x420 uses the room there is. [`ui/emoji_picker.rs:337`, `ui/geometry.rs:502`, `ui/bounds.rs:14`]
4. `chrome-card` may cut fades: check, fix if real. [`ui/window.rs:460`]
5. The grip's focus ring follows custom themes. [`ui/window.rs:374`, `sidebar_ring` `ui/theme.rs:486`]
6. The toolbar two one-line rows from an edit box stays off its padding. [`core/toolbar_place.rs:38`, `ui/message_actions.rs:59`]
7. A read mark waiting at quit is written at quit, without holding up the quit. [`core/sync/writes.rs:443`, `on_quit` `ui/background.rs:37`, `serve.rs:333`; `docs/review-later.md:1003`] The mark is one that was due by the present rules (in view, waiting out the 1 s delay) or owed. Bounded wait (at most about 1 s inside the present 3 s limit); offline: kept on disk if owed marks are kept today, else lost as now. Model: opus

## Rulings and defaults
From the plan review:
- Core publishes the countable ts of a view (same filter as `core/src/announce.rs:25`), the app does not filter rows.
- A partly visible row counts as seen (decision 73), but not one that shows only under the 40 pt the composer covers (`ui/messages.rs:267`).
- State is per window (`OpenConv`, `model/open.rs:23`). The read cursor is one per channel, so a second window at the bottom clears the count in the scrolled up one: intended.
- When a bar press or day jump replaces the loaded rows (`core/src/window.rs:298`), counted new rows newer than the window move to the remembered arrivals.
- Arrivals missed during a reconnect while jumped, and in a conversation the sidebar lacks, are not counted: known limits, `docs/review-later.md`.
- `JumpToLatest` keeps the thread pane, the divider and `bar_done`, applies no left-off place, bumps the history number so older jump answers drop. Do not reuse the reopen path whole (`sync/history.rs:26`). It must be in `acts_in` (`sync/windows.rs:171`), `sync/link_open.rs:30`, `draft_intent.rs:67`, `new_message.rs:132`.
- End in a jumped window: one pending "focus newest", applied when the latest page is there. Only End.
- No pill while another view covers the list (Files tab). The thread pill anchors to the thread's box; the thread list needs a scroll offset state.
- Scroll: `scroll_key_to` clamps at the end. Do not call `release_stick_bottom` on a pill press; when it lands at the end use `scroll_to_bottom_instant`. Test: press, one more arrives, the list follows.
- Sending to the channel from a jumped window strands the user today (`model/messages.rs:146`): `after_send` sends `JumpToLatest` when the channel pane has newer pages. Not for a thread reply.
- Channel messages are not announced in a jumped window (`realtime_messages.rs:215`): left as is, noted.
- Mockup: Casper is away, the look is a default, noted in `docs/review-later.md` with snaps from the demo.
- Task 2.7: leaving a window or conversation already pays what was in view (`on_view.rs:169`), so quit counts as leaving: the pending mark is sent through `auto_mark_allowed`, plus owed marks. Inside the existing flush wait (`core_handle.rs:433`), alongside its network call, with a quit flag as `FlushDrafts` also runs on window close. Offline stays lost. Reword the comment in `sync/quit.rs:1`.

From 1b, first half:
- The pill lies 8 (zoomed) above the box on the toast's anchor, and by 48 more while a toast shows.
- Return presses it, as Space does.
- A send from a jumped channel pane does not scroll the old window first; a slash command there does not jump.
- What is seen comes from the rows the list reports with the composer's cover left out, and the newest row at the bottom.
- The demo scrolls up for a snap with `--script` and a `wheel` event; no env variable was added.

From 1b, second half:
- The hover toolbar holds off the pill (`slack_core::clear_of_pill`): it sits just above it, with a strip to its row (`bridge_above`). The pill never steps aside.
- So in a narrow pane scrolled up, no toolbar meets the composer: `day_chip::the_toolbar_never_covers_the_composer` now checks within a view height of the end.
- End in a jumped channel pane sends `JumpToLatest { focus: true }`; nothing else changed for Home and End.
- The snaps with a count came from a temporary test rig (a script cannot make messages arrive). Custom themes were not snapped: they do not change the pill's accent, and `settings contrast::` checks both variants on every preset and custom theme.

## Interfaces for 1b
All from `slack_core`.

- View: `ConvView.pill` and `ThreadView.pill: PillList` (`Clone + PartialEq`, opaque). `MessageRow.countable` is internal to the count.
- `SeenTo` (`Copy + Default`), one per pane: `shown(&mut self, &PillList, newest_visible_ts) -> bool` (rose). Call it on scroll and on every new view, also for the newest row when at the bottom. A new list resets it by itself, so the app keys nothing. A partly visible row counts, one only under the composer's 40 pt does not.
- `PillPlace { at_bottom: bool, from_end: f32, view_h: f32 }`; `at_bottom` is the end of the loaded rows.
- `pill(rows, &PillList, SeenTo, PillPlace) -> Option<LatestPill>`; `LatestPill::{New(u32), Latest}` is `Copy + Eq`, with `text()` and `name()`. No allocation; reads only rows newer than what was seen. Redraw only when the result changes.
- `first_new(rows, &PillList, SeenTo) -> Option<&str>`. It may not be a row (jumped window).
- Press without `has_newer`: `New` scrolls `first_new` to the top (`scroll_key_to` clamps), `Latest` to the bottom.
- Press with `has_newer`: `Command::JumpToLatest(LatestJump { channel, first_new, focus: false })`. End in a jumped window: `first_new: None, focus: true`. A send from a jumped channel pane: both empty.
- The answer comes as `ConvView.day_scroll`: `DayScroll { to, row, focus }`. `focus`: focus the newest (last) row. `to: None` is the bottom.
- `send_in` routes `JumpToLatest` to its window. It is already in `draft_intent.rs` and `new_message.rs` match lists.
- The thread pane's `PillList` never has `has_newer`.
- Known limits for `docs/review-later.md`: arrivals missed during a reconnect while jumped or in a conversation the sidebar lacks are not counted; a reply sent to the channel after its post is not counted in a jumped window; a failed `JumpToLatest` of a jump still loading leaves the list empty until pressed again.

## Bench
Untouched base 06d403b2, `scroll_bench`, release, M series Mac under load (average 20). Built first, then the binary alone, twice:

```sh
cargo test --release -p rusty-slack --test bench --no-run
/usr/bin/time -l target/release/deps/bench-b76070a38ea1c48e scroll_bench::scroll_bench --exact --ignored --nocapture --test-threads=1
```

| run | instructions retired | messages p50 / p95 | sidebar p50 / p95 |
|---|---|---|---|
| 1 | 10,019,693,327 | 1.09 / 3.59 ms | 0.02 / 0.04 ms |
| 2 | 9,176,064,880 | 0.98 / 3.12 ms | 0.01 / 0.01 ms |

After 1b, same command, load about 21, alternating with the base binary kept from above:

| run | instructions retired | messages p50 / p95 | sidebar p50 / p95 |
|---|---|---|---|
| base 3 | 13,609,522,013 | 1.10 / 3.84 ms | 0.01 / 0.02 ms |
| base 4 | 13,390,197,845 | 1.55 / 7.20 ms | 0.02 / 0.02 ms |
| base 5 | 11,628,999,192 | 1.17 / 5.34 ms | |
| base 6 | 13,336,231,055 | 1.49 / 4.30 ms | |
| after 1 | 10,802,580,505 | 1.70 / 5.85 ms | 0.01 / 0.04 ms |
| after 2 | 12,977,890,981 | 1.61 / 6.62 ms | 0.02 / 0.02 ms |
| after 3 | 13,076,936,936 | 1.69 / 5.09 ms | 0.01 / 0.01 ms |
| after 4 | 13,023,385,847 | 1.93 / 8.67 ms | |
| after 5 | 11,086,094,805 | 1.38 / 3.93 ms | |
| after 6 | 12,704,513,977 | 1.51 / 4.61 ms | |

Instructions after (10.8 to 13.1 billion) lie inside the base's own range (9.2 to 13.6). Frame times overlap under this load. The scrolled list has 5 more layout nodes: the pill.

## State
- [x] 1a  - [x] 1b (bench in the table above)  - [ ] review 1  - [ ] land 1  - [ ] task 2  - [ ] review 2  - [ ] land 2
