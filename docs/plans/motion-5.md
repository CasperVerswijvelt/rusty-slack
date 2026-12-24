# motion-5 (never lands: deleted at close)

Each fix needs a failing test or measurement first. Cause in Rune or a large rewrite needed: stop, write the cause below.

- [x] 1 Switching back to a channel: rows glide about 10 px over 14 frames; must be instant
- [x] 2 Shift+Enter while the Aa strip folds jumps the line about 19 px in one frame (time-boxed)
- [x] 3 Built-in sidebar section folds away when its last conversation leaves the list
- [x] 4 Thread edge double-click reset sticks when the window is too narrow for the saved width
- [x] 5 Rune "growth stack" debug warning from the message list (known in #127: `list_end` is on purpose)
- [ ] 6 README #129 to #128, stale docs/images retaken
- [ ] 7 beta.5 release notes draft (scratchpad only)
- [ ] Review, land

## Causes, defaults, open questions

- 5, not fixed, no code change. The warning is Rune's `growth-sibling` rule
  (`rune-runtime/src/runtime/commit/layout_diagnostics.rs`, `collapsed_scrolls`, debug builds, once
  per scroll call site): a direct child of a scroll viewport with `.growth(..)` must have no sibling
  after it. `messages::list_end` puts the composer's room after the stack on purpose, because Rune
  then takes a pinned list's new extent at once. Tried: the room as the stack's bottom margin (not
  in the scroll extent: `edit_motion` and `bookmarks_late` fail), and the stack inside a wrapper
  (Rune's `scroll_stack` in `runtime/scroll/bottom.rs` looks at direct children only, so it no
  longer sees the stack: `edit_motion` fails). Padding instead is what `edit_motion` rules out. The
  room as a last row of the stack was not tried. A fix needs Rune to offer that extent behaviour
  without the trailing sibling.
- 3, default: only a conversation that leaves or enters the list folds its section. A section that
  empties because a conversation moves (unstar the last starred one) still goes at once, as every
  move between sections does.
- 4, cause: Rune reports a reset only when the width changes, so it was silent where the window cut
  the saved width to exactly the default; drawn one point under it there. The sidebar always has
  more room than its default, so it never got there.
- 4, seen, not fixed (Rune): in a window too narrow for sidebar, default thread and Rune's message
  minimum, double-clicking the thread edge also closes the sidebar (`apply_main_min_resize`).
