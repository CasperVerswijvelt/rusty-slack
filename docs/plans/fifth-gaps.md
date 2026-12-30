# Fifth gaps

Goal: the remaining gaps with Slack that need no real account. The last commit deletes this file.
Out: huddles, canvases, lists, Slack AI, workflow builder, auto-update, slack:// links, linked video players, people outside the workspace, anything that needs a probe. Not ours: items of `a11y-second` and `ux-pass-2`.

## Tasks
- [x] 1 `markdown` blocks: all documented syntax drawn with the existing message pieces, unknown syntax as text, never an empty row. Parser in slack-core. Tests: one per construct that can go wrong (nesting, tables, code with markers inside, unclosed markers, links), an unknown construct keeps its text, a block alone in a message gives a row. Demo message.
- [ ] 2 Clean up channels: what Slack offers per its help pages, from read marks we have. Picks, a confirm, then leave or mute, with the private channel warning. Tests: which channels are listed (never one whose last view is unknown without saying so), nothing sent before the confirm, a failed leave keeps the channel and says so.
- [ ] 3 Fifth comparison (scout), then up to about 8 small or medium items, listed here once known.

## Rulings and defaults
