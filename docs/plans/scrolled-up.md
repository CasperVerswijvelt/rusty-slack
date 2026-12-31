# Leftovers of the last UX pass

Task 1 (the pill) landed as fbf2ff6a. Deleted at close.

## Task 2. Leftovers
Each is dropped with a reason in `docs/review-later.md` when it turns out large. Facts in brackets.
1. Opening a thread at 1200x800 shifts the channel by 25 px and eases back: hold the place. [cause unknown, split in `ui/window.rs:415`, `core/pane_width.rs:36`]
2. Drafts, Scheduled and People keep their place on Back and Forward. [`ui/places.rs:42` keep_view, `views/drafts.rs:103`, `views/people.rs:309`]
3. Emoji picker at 640x420 uses the room there is. [`ui/emoji_picker.rs:337`, `ui/geometry.rs:502`, `ui/bounds.rs:14`]
4. `chrome-card` may cut fades: check, fix if real. [`ui/window.rs:460`]
5. The grip's focus ring follows custom themes. [`ui/window.rs:374`, `sidebar_ring` `ui/theme.rs:486`]
6. The toolbar two one-line rows from an edit box stays off its padding. [`core/toolbar_place.rs:38`, `ui/message_actions.rs:59`]
7. A read mark waiting at quit is written at quit, without holding up the quit. [`core/sync/writes.rs:443`, `on_quit` `ui/background.rs:37`, `serve.rs:333`; `docs/review-later.md:1003`] The mark is one that was due by the present rules (in view, waiting out the 1 s delay) or owed. Bounded wait (at most about 1 s inside the present 3 s limit); offline: kept on disk if owed marks are kept today, else lost as now. Model: opus


## Rulings and defaults
- Task 2.7: leaving a window or conversation already pays what was in view (`on_view.rs:169`), so quit counts as leaving: the pending mark is sent through `auto_mark_allowed`, plus owed marks. Inside the existing flush wait (`core_handle.rs:433`), alongside its network call, with a quit flag as `FlushDrafts` also runs on window close. Offline stays lost. Reword the comment in `sync/quit.rs:1`.

## State
- [x] 2a: items 1, 3, 4, 5, 6  - [ ] 2b: item 2  - [ ] 2c: item 7 (Model: opus)  - [ ] review  - [ ] land
