# Pictures, and the small-rest leftovers

Deleted before landing. Out: test timing (`steady-tests`), decoding and message rendering of payloads, failures, writes, large workspaces (`robust`).

## A. Pictures (branch `pictures`)
- [ ] **Bench.** A long generated channel of pictures, GIFs, link previews with images, video posters and avatars (generated images, no network). Headless numbers: peak and settled live heap and footprint, decoded bytes kept, pictures decoded outside the view, instructions and allocations per scrolled screen, idle work with GIFs in view, out of view, window hidden, Reduce Motion.
- [ ] **Checks, by reading and by number.** Decode off the UI thread; decoded near the drawn size; the memory has a bound and comes back after leaving; quick scrolling queues nothing for rows long gone; no row changes height when a picture arrives.
- [ ] **Fixes** only for what the numbers show is really bad, smallest change, before and after with noise. A bound that must hold gets a test. Nothing bad: change nothing.
- [ ] Numbers in `docs/measurements.md`.

## B. Leftovers (branch `pictures-rest`, merged into `pictures`)
- [ ] 1. A date deleted in the edit box, then its words typed: Save works.
- [ ] 2. Drafts and restored messages keep a date, or treat a lost one as the edit box does.
- [ ] 6. A search tab opened after a rename finds the person whose old name matched nobody. Only if small, else closed with a reason in review-later.
- [ ] 3. Compact layout: the day chip no longer covers the top of the toolbar on a row nearly scrolled out.
- [ ] 4. Add channels, VIP row and bookmark folder menus snapped open at zoom200 and narrow, cut parts fixed.
- [ ] 5. A test for keeping the ticked row in view in a scrolling menu.

## Defaults taken
Into docs/review-later.md with each task, lines that no longer hold replaced.
