# Window polish

Leftovers of conversation windows. Out: remembering window place and size, search or profile in an extra window, a Rune bump, anything on a real account. A task that turns large or changes a stored format stops with cause and cost written down.

Defaults go in docs/review-later.md, numbers in docs/measurements.md.

- [x] 1. Read mark skipped when scrolling up or switching within a second of a message (core). Accept: a mark for what was seen is always sent, never one covering an unseen message. Tests in core.
- [x] 2. History page: a failed newer request keeps the older good answer, as for threads (core). Test in core.
- [x] 3. Reopen last closed window: Cmd+Shift+W on macOS, Ctrl+Shift+W elsewhere (Slack's own list says so). Session only, disabled when nothing to reopen. Menu entry, shortcut row, tests.
- [x] 4. Scrolling +5.4%, events +1.3% since f239fdfd (06158ad2, f4391cf5, b3fde9f1): find by instruction counts, fix if simple, else note. Cause not found so far.
- [x] 5. Events, reactions and edits rebuild only windows that show something they change (now +25 to 37% with a second window).
- [ ] 6. About 5 MB heap kept after extra windows close: release ours, else note.
- [ ] 7. Blank first frame of an extra window: timeboxed look for a race.
- [ ] 8. `--snap --flag` exits 2 naming the problem, with a test.
- [x] 9. Reply on a card right after its thread's window closed: the box stays open with its text and focus. App test.

4 and 5 run on branch window-polish-perf, merged here.
